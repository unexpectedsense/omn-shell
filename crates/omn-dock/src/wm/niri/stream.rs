//! The stream loop and the process seam it reads through.
//!
//! `Io` is the only part that touches the compositor: the tests script it, and `Cli` runs
//! `niri msg`. `run` is pure otherwise, so the stop, backoff and warning rules are testable
//! without a session.

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::{Cache, Change, lock, parse};
use crate::wm::WmEvent;

/// The scripted holes in [`run`]: one snapshot request and one event-stream connection.
pub(super) trait Io {
    /// Both snapshots, or `None` when a command failed.
    fn snapshot(&mut self) -> Option<(String, String)>;

    /// The event stream's lines, or `None` when the connection could not be spawned.
    fn open(&mut self) -> Option<Box<dyn BufRead + Send>>;
}

/// Read, apply and emit until `stop` is set. Every failure warns once per identical message and
/// backs off; a decoded event resets both the warning and the wait.
pub(super) fn run(
    cache: &Mutex<Cache>,
    stop: &AtomicBool,
    io: &mut dyn Io,
    wait: &mut dyn FnMut(u32),
    emit: &mut dyn FnMut(WmEvent),
    warn: &mut dyn FnMut(String),
) {
    let mut attempt = 0u32;
    let mut last_warning: Option<String> = None;

    while !stop.load(Ordering::Relaxed) {
        let snapshot = io.snapshot();
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let Some((windows, workspaces)) = snapshot {
            let windows = parse::windows_json(&windows);
            let workspaces = parse::workspaces_json(&workspaces);
            let mut unreadable = false;
            let applied = {
                let mut cache = lock(cache);
                let mut applied = false;
                match windows {
                    Some(windows) => applied |= cache.apply(Change::Windows(windows)).is_some(),
                    None => unreadable = true,
                }
                match workspaces {
                    Some(workspaces) => {
                        applied |= cache.apply(Change::Workspaces(workspaces)).is_some();
                    }
                    None => unreadable = true,
                }
                applied
            };
            if applied {
                emit(WmEvent::Snapshot);
            }
            // Either half can fail on its own: a windows list that parses keeps the set alive
            // while the workspace map that names its outputs does not, and vice versa.
            if unreadable {
                warn_once(
                    warn,
                    &mut last_warning,
                    "niri sent a window snapshot this dock could not read".to_owned(),
                );
            }
        }

        let stream = io.open();
        if stop.load(Ordering::Relaxed) {
            break;
        }
        if let Some(lines) = stream {
            for line in lines.lines() {
                let Ok(line) = line else { break };
                if line.trim().is_empty() {
                    continue;
                }
                match parse::event_json(&line) {
                    Some(change) => {
                        last_warning = None;
                        attempt = 0;
                        let event = lock(cache).apply(change);
                        if let Some(event) = event {
                            emit(event);
                        }
                    }
                    None => warn_once(
                        warn,
                        &mut last_warning,
                        "niri sent an event this dock could not read".to_owned(),
                    ),
                }
            }
            if stop.load(Ordering::Relaxed) {
                break;
            }
            lock(cache).clear();
            emit(WmEvent::Snapshot);
        } else {
            warn_once(
                warn,
                &mut last_warning,
                "niri's event stream is unavailable; retrying".to_owned(),
            );
        }

        wait(attempt);
        attempt = attempt.saturating_add(1);
    }
}

/// Print `message` unless it is the one already printed.
fn warn_once(warn: &mut dyn FnMut(String), last: &mut Option<String>, message: String) {
    if last.as_deref() != Some(message.as_str()) {
        *last = Some(message.clone());
        warn(message);
    }
}

/// The waiting schedule, indexed by the attempt that just failed: 1, 2, 4, 8, then 10 seconds.
fn wait_secs(attempt: u32) -> u64 {
    const WAITS: [u64; 5] = [1, 2, 4, 8, 10];
    WAITS.get(attempt as usize).copied().unwrap_or(10)
}

/// Sleep the attempt's wait in short steps, so a stop during the wait ends the thread promptly
/// instead of after the full backoff.
pub(super) fn backoff(attempt: u32, stop: &AtomicBool) {
    let mut left = Duration::from_secs(wait_secs(attempt));
    while !left.is_zero() {
        if stop.load(Ordering::Relaxed) {
            return;
        }
        let step = left.min(Duration::from_millis(100));
        std::thread::sleep(step);
        left -= step;
    }
}

/// The production [`Io`]: `niri msg --json` for snapshots and `niri msg --json event-stream` for
/// the live connection. Both quiet their stdin and stderr.
pub(super) struct Cli {
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
}

impl Cli {
    pub(super) fn new(stop: Arc<AtomicBool>, child: Arc<Mutex<Option<Child>>>) -> Self {
        Self { stop, child }
    }
}

impl Io for Cli {
    fn snapshot(&mut self) -> Option<(String, String)> {
        let windows = command_output(&["msg", "--json", "windows"])?;
        let workspaces = command_output(&["msg", "--json", "workspaces"])?;
        Some((windows, workspaces))
    }

    fn open(&mut self) -> Option<Box<dyn BufRead + Send>> {
        if self.stop.load(Ordering::Relaxed) {
            return None;
        }
        // A stream that ended (or was killed) stays a zombie until it is waited on; reap the last
        // child before this connection replaces it.
        if let Some(mut previous) = lock(&self.child).take() {
            drop(previous.kill());
            drop(previous.wait());
        }
        let mut child = Command::new("niri")
            .args(["msg", "--json", "event-stream"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        if self.stop.load(Ordering::Relaxed) {
            drop(child.kill());
            drop(child.wait());
            return None;
        }
        let stdout = child.stdout.take()?;
        *lock(&self.child) = Some(child);
        Some(Box::new(BufReader::new(stdout)))
    }
}

/// Run one `niri msg` and return its stdout when it succeeded and is UTF-8.
fn command_output(args: &[&str]) -> Option<String> {
    let output = Command::new("niri")
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::VecDeque;
    use std::io::Cursor;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// A fake laptop: it hands out the queued snapshots and connections, and stops the run as
    /// soon as it runs out, so a test never relies on a timer or a real compositor.
    struct Scripted {
        snapshots: VecDeque<Option<(&'static str, &'static str)>>,
        connections: VecDeque<Option<&'static str>>,
        stop: Arc<AtomicBool>,
    }

    impl Scripted {
        fn new(
            stop: &Arc<AtomicBool>,
            snapshots: impl IntoIterator<Item = Option<(&'static str, &'static str)>>,
            connections: impl IntoIterator<Item = Option<&'static str>>,
        ) -> Self {
            Self {
                snapshots: snapshots.into_iter().collect(),
                connections: connections.into_iter().collect(),
                stop: stop.clone(),
            }
        }
    }

    impl Io for Scripted {
        fn snapshot(&mut self) -> Option<(String, String)> {
            let Some(next) = self.snapshots.pop_front() else {
                self.stop.store(true, Ordering::Relaxed);
                return None;
            };
            next.map(|(windows, workspaces)| (windows.to_owned(), workspaces.to_owned()))
        }

        fn open(&mut self) -> Option<Box<dyn BufRead + Send>> {
            let Some(next) = self.connections.pop_front() else {
                self.stop.store(true, Ordering::Relaxed);
                return None;
            };
            // A failure with no connection left is the test's last word, not a real outage:
            // nothing would follow it, so the run ends instead of backing off.
            if next.is_none() && self.connections.is_empty() {
                self.stop.store(true, Ordering::Relaxed);
            }
            next.map(|lines| Box::new(Cursor::new(lines)) as Box<dyn BufRead + Send>)
        }
    }

    const WINDOWS: &str = include_str!("../../../tests/fixtures/niri-windows.json");
    const WORKSPACES: &str = include_str!("../../../tests/fixtures/niri-workspaces.json");

    #[test]
    fn a_stream_fills_the_cache_and_clears_it_when_it_ends() {
        let cache = Mutex::new(Cache::default());
        let stop = Arc::new(AtomicBool::new(false));
        let mut io = Scripted::new(
            &stop,
            [Some((WINDOWS, WORKSPACES))],
            [Some(
                "{\"WindowOpenedOrChanged\":{\"window\":{\"id\":9,\"title\":\"Draft\",\"app_id\":\"org.example.Editor\",\"workspace_id\":10,\"is_focused\":false,\"is_urgent\":false}}}\n",
            )],
        );
        let mut waits = Vec::new();
        let mut events = Vec::new();
        let mut warnings = Vec::new();
        run(
            &cache,
            &stop,
            &mut io,
            &mut |attempt| waits.push(attempt),
            &mut |event| events.push(event),
            &mut |warning| warnings.push(warning),
        );
        assert_eq!(
            events,
            vec![WmEvent::Snapshot, WmEvent::Opened, WmEvent::Snapshot]
        );
        assert_eq!(waits, vec![0]);
        assert!(warnings.is_empty());
        assert!(
            cache.lock().expect("the niri cache").windows().is_empty(),
            "a disconnect clears the set"
        );
    }

    #[test]
    fn a_snapshot_half_that_does_not_parse_warns_and_keeps_the_other() {
        let cache = Mutex::new(Cache::default());
        let stop = Arc::new(AtomicBool::new(false));
        let mut io = Scripted::new(&stop, [Some((WINDOWS, "not json"))], [Some("")]);
        let mut events = Vec::new();
        let mut warnings = Vec::new();
        run(
            &cache,
            &stop,
            &mut io,
            &mut |_| {},
            &mut |event| events.push(event),
            &mut |warning| warnings.push(warning),
        );
        assert_eq!(
            events,
            vec![WmEvent::Snapshot, WmEvent::Snapshot],
            "the windows half applied and the disconnect cleared it"
        );
        assert_eq!(warnings.len(), 1, "the workspace half failed: {warnings:?}");
    }

    #[test]
    fn the_retry_schedule_grows_to_ten_seconds() {
        let waits: Vec<u64> = (0..6).map(wait_secs).collect();
        assert_eq!(waits, vec![1, 2, 4, 8, 10, 10]);
    }

    #[test]
    fn failed_connections_back_off_and_a_decoded_event_resets_the_wait() {
        let cache = Mutex::new(Cache::default());
        let stop = Arc::new(AtomicBool::new(false));
        let snapshot = Some((WINDOWS, WORKSPACES));
        let mut io = Scripted::new(
            &stop,
            [snapshot, snapshot, snapshot, snapshot],
            [None, None, Some("{\"WindowClosed\":{\"id\":1}}\n"), None],
        );
        let mut waits = Vec::new();
        let mut warnings = Vec::new();
        run(
            &cache,
            &stop,
            &mut io,
            &mut |attempt| waits.push(attempt),
            &mut |_| {},
            &mut |warning| warnings.push(warning),
        );
        assert_eq!(
            waits,
            vec![0, 1, 0],
            "the event reset the backoff before the next end"
        );
        assert_eq!(
            warnings.len(),
            1,
            "the same failure warns once: {warnings:?}"
        );
    }

    #[test]
    fn a_stopped_backend_starts_nothing() {
        let cache = Mutex::new(Cache::default());
        let stop = Arc::new(AtomicBool::new(true));
        let mut io = Scripted::new(&stop, [Some((WINDOWS, WORKSPACES))], [None]);
        let (mut waits, mut events, mut warnings) = (0, 0, 0);
        run(
            &cache,
            &stop,
            &mut io,
            &mut |_| waits += 1,
            &mut |_| events += 1,
            &mut |_| warnings += 1,
        );
        assert_eq!(waits + events + warnings, 0);
    }
}
