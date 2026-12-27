//! The shared CPU/RAM sampler: one owner of the backend, the previous CPU counters and the
//! published [`Reading`].
//!
//! The thread that drives it on the two intervals lives here too, but the arithmetic and the
//! failure rules are plain methods so the tests can replay a scripted backend without sleeping.

use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use rune::OverlayHandle;

use crate::Bar;
use crate::modules::usage::backend::{Backend, Proc};
use crate::modules::usage::{CpuTimes, Reading, cpu_percent, memory_percent};

/// How often the CPU counters are read: one sample per three seconds.
pub const CPU_INTERVAL: Duration = Duration::from_millis(3_000);
/// How often the memory summary is read: one sample per ten seconds.
pub const RAM_INTERVAL: Duration = Duration::from_millis(10_000);
/// Consecutive failed reads that turn a meter into `--`.
pub const MAX_FAILURES: u32 = 5;

/// One sampler over any backend: the last published values and the counters the next CPU share
/// needs. Both meters fail on their own, so a missing `/proc/stat` does not blank the memory.
pub struct Sampler<B: Backend> {
    backend: B,
    previous: Option<CpuTimes>,
    reading: Reading,
    cpu_failures: u32,
    ram_failures: u32,
}

impl<B: Backend> Sampler<B> {
    pub fn new(backend: B) -> Sampler<B> {
        Sampler {
            backend,
            previous: None,
            reading: Reading::default(),
            cpu_failures: 0,
            ram_failures: 0,
        }
    }

    pub fn reading(&self) -> Reading {
        self.reading
    }

    /// One CPU read: the first only takes the baseline, a later good one publishes the share of
    /// the elapsed time that was busy. Returns whether the published reading changed.
    pub fn sample_cpu(&mut self) -> bool {
        match self.backend.cpu_times() {
            Ok(current) => {
                let recovering = self.cpu_failures > 0;
                self.cpu_failures = 0;
                let previous = self.previous.replace(current);
                // After a run of failures the old counters are too far away to compare: this
                // read only re-establishes the baseline, so a suspend or a reboot is not counted.
                if recovering {
                    if self.reading.cpu.is_none() {
                        eprintln!("omn-bar: reading the CPU again");
                    }
                    return false;
                }
                let Some(previous) = previous else {
                    return false;
                };
                match cpu_percent(previous, current) {
                    Some(value) => self.set_cpu(Some(value)),
                    None => false,
                }
            }
            Err(error) => {
                self.cpu_failures += 1;
                if self.cpu_failures == MAX_FAILURES {
                    eprintln!(
                        "omn-bar: could not read the CPU after {MAX_FAILURES} attempts: {error}"
                    );
                    self.set_cpu(None)
                } else {
                    false
                }
            }
        }
    }

    /// One memory read; no baseline is needed, so the first good one publishes at once.
    pub fn sample_ram(&mut self) -> bool {
        match self.backend.memory() {
            Ok(memory) => {
                let recovering = self.ram_failures > 0;
                self.ram_failures = 0;
                if recovering && self.reading.ram.is_none() {
                    eprintln!("omn-bar: reading the memory again");
                }
                self.set_ram(Some(memory_percent(memory)))
            }
            Err(error) => {
                self.ram_failures += 1;
                if self.ram_failures == MAX_FAILURES {
                    eprintln!(
                        "omn-bar: could not read the memory after {MAX_FAILURES} attempts: {error}"
                    );
                    self.set_ram(None)
                } else {
                    false
                }
            }
        }
    }

    /// Hiding the bar stops the reads; forgetting the baseline keeps the elapsed time across the
    /// pause out of the next share.
    pub fn pause(&mut self) {
        self.previous = None;
        self.cpu_failures = 0;
        self.ram_failures = 0;
    }

    fn set_cpu(&mut self, value: Option<i32>) -> bool {
        if self.reading.cpu == value {
            return false;
        }
        self.reading.cpu = value;
        true
    }

    fn set_ram(&mut self, value: Option<i32>) -> bool {
        if self.reading.ram == value {
            return false;
        }
        self.reading.ram = value;
        true
    }
}

/// What the control socket tells the sampler: the bar is visible and the reads resume, it is
/// hidden and they stop, or the process is quitting.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    Shown,
    Hidden,
    Stop,
}

/// The provider's inbox, cloned into the control socket's closure.
#[derive(Clone)]
pub struct Commands(Sender<Command>);

impl Commands {
    pub fn command(&self, command: Command) {
        if self.0.send(command).is_err() {
            // The provider thread has already stopped; there is no one left to tell.
        }
    }

    /// A handle whose receiver is already gone, for tests and previews that only need the API.
    pub fn detached() -> Self {
        let (commands, rx) = mpsc::channel();
        drop(rx);
        Commands(commands)
    }
}

pub fn channel() -> (Commands, Receiver<Command>) {
    let (commands, rx) = mpsc::channel();
    (Commands(commands), rx)
}

/// The process-wide sampler demand: the bar is manually shown and at least one selected display
/// has an expanded usage wheel. Edges are sent to the sampler exactly once.
#[derive(Clone)]
pub struct Demand {
    state: Arc<Mutex<DemandState>>,
    commands: Commands,
}

impl Demand {
    pub fn new(commands: Commands) -> Self {
        Demand {
            state: Arc::new(Mutex::new(DemandState::default())),
            commands,
        }
    }

    pub fn detached() -> Self {
        Demand::new(Commands::detached())
    }

    pub fn display(&self, index: usize) -> DisplayDemand {
        self.state
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .ensure(index);
        DisplayDemand {
            state: Arc::clone(&self.state),
            commands: self.commands.clone(),
            index,
        }
    }

    pub fn set_manual_shown(&self, shown: bool) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.manual_shown = shown;
        state.update(&self.commands);
    }

    /// Single-display selection setter kept for the demand-gate unit tests; runtime paths use
    /// [`Demand::set_selected_all`] so a selection swap never emits a transient edge.
    #[cfg(test)]
    pub fn set_selected(&self, index: usize, selected: bool) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.ensure(index);
        state.displays[index].selected = selected;
        state.update(&self.commands);
    }

    /// Replaces every display's selected flag under one lock, so a selection swap
    /// (`[true, false]` to `[false, true]`) emits no transient `Hidden`/`Shown` edge.
    pub(crate) fn set_selected_all(&self, selected: &[bool]) {
        if selected.is_empty() {
            return;
        }
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.ensure(selected.len() - 1);
        for (index, &selected) in selected.iter().enumerate() {
            state.displays[index].selected = selected;
        }
        state.update(&self.commands);
    }
}

/// One display's handle to the shared demand gate.
#[derive(Clone)]
pub struct DisplayDemand {
    state: Arc<Mutex<DemandState>>,
    commands: Commands,
    index: usize,
}

impl DisplayDemand {
    pub fn detached() -> DisplayDemand {
        Demand::detached().display(0)
    }

    pub fn set_expanded(&self, expanded: bool) {
        let mut state = self.state.lock().unwrap_or_else(|p| p.into_inner());
        state.ensure(self.index);
        state.displays[self.index].expanded = expanded;
        state.update(&self.commands);
    }
}

#[derive(Clone, Copy)]
struct DisplayState {
    selected: bool,
    expanded: bool,
}

impl Default for DisplayState {
    fn default() -> Self {
        DisplayState {
            selected: true,
            expanded: true,
        }
    }
}

struct DemandState {
    manual_shown: bool,
    displays: Vec<DisplayState>,
    effective: bool,
}

impl Default for DemandState {
    fn default() -> Self {
        DemandState {
            manual_shown: true,
            displays: Vec::new(),
            effective: true,
        }
    }
}

impl DemandState {
    fn ensure(&mut self, index: usize) {
        if index >= self.displays.len() {
            self.displays.resize(index + 1, DisplayState::default());
        }
    }

    fn measure(&self) -> bool {
        self.manual_shown && self.displays.iter().any(|d| d.selected && d.expanded)
    }

    fn update(&mut self, commands: &Commands) {
        let next = self.measure();
        if next != self.effective {
            self.effective = next;
            commands.command(if next {
                Command::Shown
            } else {
                Command::Hidden
            });
        }
    }
}

/// Keeps the thread joinable so the process can stop it before exiting.
pub struct Handle {
    commands: Sender<Command>,
    thread: Option<JoinHandle<()>>,
}

impl Handle {
    pub fn stop(mut self) {
        if self.commands.send(Command::Stop).is_err() {
            // The receiver is gone, so the thread is already on its way out; still join it.
        }
        if let Some(thread) = self.thread.take() {
            drop(thread.join());
        }
    }
}

/// Spawns the one sampler for the whole process. It reads immediately, so the memory meter has a
/// value at once and the CPU meter has its baseline for the first share three seconds later.
pub fn spawn(bars: Vec<OverlayHandle<Bar>>, commands: Commands, rx: Receiver<Command>) -> Handle {
    let thread = thread::spawn(move || run(Proc::open(), bars, rx));
    Handle {
        commands: commands.0,
        thread: Some(thread),
    }
}

// This is a native thread, so a monotonic `Instant` is the right clock: the rune clock is for
// the headless frame loop, where the wall clock can jump.
#[allow(clippy::disallowed_methods)]
fn run<B: Backend>(backend: B, bars: Vec<OverlayHandle<Bar>>, rx: Receiver<Command>) {
    let mut sampler = Sampler::new(backend);
    let mut visible = true;
    let mut cpu_due = Instant::now();
    let mut ram_due = Instant::now();
    loop {
        // Hidden, the thread waits for the socket; the long wait is only the timeout, never a
        // read, since the counters would otherwise include the whole pause.
        let wait = if visible {
            cpu_due
                .min(ram_due)
                .saturating_duration_since(Instant::now())
        } else {
            Duration::from_secs(3600)
        };
        match rx.recv_timeout(wait) {
            Ok(Command::Shown) => {
                if !visible {
                    visible = true;
                    sampler.pause();
                    cpu_due = Instant::now();
                    ram_due = Instant::now();
                }
            }
            Ok(Command::Hidden) => {
                if visible {
                    visible = false;
                    sampler.pause();
                }
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {}
        }
        if !visible {
            continue;
        }
        let now = Instant::now();
        let mut changed = false;
        if now >= cpu_due {
            changed |= sampler.sample_cpu();
            cpu_due = now + CPU_INTERVAL;
        }
        if now >= ram_due {
            changed |= sampler.sample_ram();
            ram_due = now + RAM_INTERVAL;
        }
        if changed {
            publish(&bars, sampler.reading());
        }
    }
}

/// Applies one published reading to a bar: a changed reading is always stored so a collapsed
/// bar has the latest value when it expands, but a collapsed bar asks for no redraw or wake.
pub(crate) fn apply_reading(state: &mut Bar, reading: Reading) -> bool {
    if state.usage == reading {
        return false;
    }
    state.usage = reading;
    !state.wheels.collapsed()
}

/// Hands one reading to every bar, redrawing only the displays whose value changed.
fn publish(bars: &[OverlayHandle<Bar>], reading: Reading) {
    for bar in bars {
        bar.update_if(move |state: &mut Bar, _| apply_reading(state, reading));
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;
    use crate::modules::usage::Memory;
    use crate::modules::usage::backend::Error as BackendError;

    fn times(user: u64, idle: u64) -> CpuTimes {
        CpuTimes {
            user,
            idle,
            ..CpuTimes::default()
        }
    }

    fn failed() -> BackendError {
        BackendError("scripted failure".to_owned())
    }

    /// A backend that replays the scripted reads in order.
    struct Fake {
        cpu: VecDeque<Result<CpuTimes, BackendError>>,
        memory: VecDeque<Result<Memory, BackendError>>,
    }

    impl Fake {
        fn new(
            cpu: impl IntoIterator<Item = Result<CpuTimes, BackendError>>,
            memory: impl IntoIterator<Item = Result<Memory, BackendError>>,
        ) -> Fake {
            Fake {
                cpu: cpu.into_iter().collect(),
                memory: memory.into_iter().collect(),
            }
        }
    }

    impl Backend for Fake {
        fn cpu_times(&mut self) -> Result<CpuTimes, BackendError> {
            self.cpu.pop_front().unwrap_or_else(|| Err(failed()))
        }

        fn memory(&mut self) -> Result<Memory, BackendError> {
            self.memory.pop_front().unwrap_or_else(|| Err(failed()))
        }
    }

    fn sampler(
        cpu: impl IntoIterator<Item = Result<CpuTimes, BackendError>>,
        memory: impl IntoIterator<Item = Result<Memory, BackendError>>,
    ) -> Sampler<Fake> {
        Sampler::new(Fake::new(cpu, memory))
    }

    fn good_memory() -> Result<Memory, BackendError> {
        Ok(Memory {
            total_kib: 1000,
            available_kib: 750,
        })
    }

    #[test]
    fn the_first_cpu_read_only_takes_the_baseline() {
        let mut sampler = sampler([Ok(times(1000, 1000)), Ok(times(1250, 1750))], []);
        assert!(!sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, None);
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(25));
    }

    #[test]
    fn five_failed_cpu_reads_blank_the_meter() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [],
        );
        assert!(!sampler.sample_cpu());
        assert!(sampler.sample_cpu());
        for _ in 0..4 {
            assert!(!sampler.sample_cpu());
        }
        assert_eq!(sampler.reading().cpu, Some(25));
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, None);
    }

    #[test]
    fn a_transient_failure_keeps_the_last_cpu_value() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        for _ in 0..4 {
            sampler.sample_cpu();
        }
        assert_eq!(sampler.reading().cpu, Some(25));
    }

    #[test]
    fn a_recovery_after_failures_starts_a_new_baseline() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Ok(times(9000, 9000)),
                Ok(times(9500, 9500)),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        sampler.sample_cpu();
        // The stale interval may hide a suspend or a reboot, so this read is only a baseline.
        assert!(!sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(25));
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(50));
    }

    #[test]
    fn the_first_memory_read_is_published_at_once() {
        let mut sampler = sampler([], [good_memory()]);
        assert!(sampler.sample_ram());
        assert_eq!(sampler.reading().ram, Some(25));
    }

    #[test]
    fn five_failed_memory_reads_blank_the_ram() {
        let mut sampler = sampler(
            [],
            [
                good_memory(),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
        );
        assert!(sampler.sample_ram());
        for _ in 0..4 {
            assert!(!sampler.sample_ram());
        }
        assert_eq!(sampler.reading().ram, Some(25));
        assert!(sampler.sample_ram());
        assert_eq!(sampler.reading().ram, None);
    }

    #[test]
    fn the_two_meters_fail_independently() {
        let mut sampler = sampler(
            [
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [good_memory()],
        );
        for _ in 0..5 {
            sampler.sample_cpu();
        }
        assert!(sampler.sample_ram());
        assert_eq!(sampler.reading().cpu, None);
        assert_eq!(sampler.reading().ram, Some(25));
    }

    #[test]
    fn a_good_read_resets_the_consecutive_failure_count() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Ok(times(3000, 3000)),
                Err(failed()),
                Err(failed()),
                Err(failed()),
                Err(failed()),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        for _ in 0..4 {
            sampler.sample_cpu();
        }
        assert_eq!(sampler.reading().cpu, Some(25));
        sampler.sample_cpu();
        for _ in 0..4 {
            sampler.sample_cpu();
        }
        // The good read reset the count, so four more failures never reach five.
        assert_eq!(sampler.reading().cpu, Some(25));
    }

    #[test]
    fn pausing_forgets_the_cpu_baseline() {
        let mut sampler = sampler(
            [
                Ok(times(1000, 1000)),
                Ok(times(1250, 1750)),
                Ok(times(1250, 1750)),
                Ok(times(1750, 2250)),
            ],
            [],
        );
        sampler.sample_cpu();
        sampler.sample_cpu();
        sampler.pause();
        // First read after the pause is the new baseline, so the hidden interval is not counted.
        assert!(!sampler.sample_cpu());
        assert!(sampler.sample_cpu());
        assert_eq!(sampler.reading().cpu, Some(50));
    }

    fn no_command(rx: &Receiver<Command>) {
        assert_eq!(rx.try_recv(), Err(mpsc::TryRecvError::Empty));
    }

    #[test]
    fn collapsing_displays_emits_only_edge_changes() {
        let (commands, rx) = channel();
        let demand = Demand::new(commands);
        let first = demand.display(0);
        let second = demand.display(1);
        no_command(&rx);

        // One display still expanded keeps demand on.
        first.set_expanded(false);
        no_command(&rx);

        second.set_expanded(false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);

        // Repeating the same states is not an edge.
        second.set_expanded(false);
        no_command(&rx);
        first.set_expanded(true);
        assert_eq!(rx.try_recv(), Ok(Command::Shown));
        no_command(&rx);
        first.set_expanded(true);
        no_command(&rx);
    }

    #[test]
    fn manual_visibility_gates_display_demand() {
        let (commands, rx) = channel();
        let demand = Demand::new(commands);
        let first = demand.display(0);
        let second = demand.display(1);

        demand.set_manual_shown(false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);

        // Collapse and expand while hidden stay silent.
        first.set_expanded(false);
        second.set_expanded(false);
        first.set_expanded(true);
        no_command(&rx);

        demand.set_manual_shown(true);
        assert_eq!(rx.try_recv(), Ok(Command::Shown));
        no_command(&rx);

        // Showing with everything collapsed stays silent.
        demand.set_manual_shown(false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        first.set_expanded(false);
        demand.set_manual_shown(true);
        no_command(&rx);

        first.set_expanded(true);
        assert_eq!(rx.try_recv(), Ok(Command::Shown));
        no_command(&rx);
        first.set_expanded(false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);
    }

    #[test]
    fn selecting_a_display_contributes_to_demand() {
        let (commands, rx) = channel();
        let demand = Demand::new(commands);
        demand.display(0);
        let second = demand.display(1);

        // Deselecting the only expanded display turns demand off.
        second.set_expanded(false);
        no_command(&rx);
        demand.set_selected(0, false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);

        demand.set_selected(0, true);
        assert_eq!(rx.try_recv(), Ok(Command::Shown));
        no_command(&rx);

        // Deselecting an already collapsed display changes nothing.
        demand.set_selected(1, false);
        no_command(&rx);

        // Reselecting while manually hidden stays silent.
        second.set_expanded(true);
        demand.set_selected(1, true);
        no_command(&rx);
        demand.set_manual_shown(false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);
        demand.set_selected(1, false);
        demand.set_selected(1, true);
        no_command(&rx);
    }

    #[test]
    fn swapping_the_selected_display_emits_no_transient_edges() {
        let (commands, rx) = channel();
        let demand = Demand::new(commands);
        demand.display(0);
        demand.display(1);
        no_command(&rx);

        demand.set_selected_all(&[true, false]);
        no_command(&rx);

        // Swapping the selection in one batch keeps demand on: no Hidden then Shown.
        demand.set_selected_all(&[false, true]);
        no_command(&rx);

        demand.set_selected_all(&[false, false]);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);
        demand.set_selected_all(&[true, false]);
        assert_eq!(rx.try_recv(), Ok(Command::Shown));
        no_command(&rx);
    }

    #[test]
    fn registering_a_display_does_not_re_emit_an_active_edge() {
        let (commands, rx) = channel();
        let demand = Demand::new(commands);
        let first = demand.display(0);
        no_command(&rx);

        // Effective demand is already on, so the new default-expanded display is silent.
        let second = demand.display(1);
        no_command(&rx);

        // The registered display still counts as expanded demand.
        first.set_expanded(false);
        no_command(&rx);
        second.set_expanded(false);
        assert_eq!(rx.try_recv(), Ok(Command::Hidden));
        no_command(&rx);
    }

    #[test]
    fn detached_handles_accept_setters_silently() {
        let demand = Demand::detached();
        let display = demand.display(0);
        display.set_expanded(false);
        demand.set_selected(0, false);
        demand.set_manual_shown(false);
        demand.set_manual_shown(true);

        let detached = DisplayDemand::detached();
        detached.set_expanded(false);
        detached.set_expanded(true);

        let commands = Commands::detached();
        commands.command(Command::Stop);
    }
}
