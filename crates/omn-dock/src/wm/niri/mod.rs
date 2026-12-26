//! niri's backend: the JSON snapshot, the event cache and the event stream.

use std::collections::BTreeMap;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;

use super::{Window, Wm, WmEvent};

mod parse;
mod stream;

/// One window exactly as niri reported it, before the workspace-output join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct RawWindow {
    pub(super) id: u64,
    pub(super) app_id: String,
    pub(super) title: String,
    pub(super) workspace_id: Option<u64>,
    pub(super) focused: bool,
    pub(super) urgent: bool,
}

/// One decoded change from the event stream.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Windows(Vec<RawWindow>),
    Workspaces(BTreeMap<u64, String>),
    Opened(RawWindow),
    Closed(u64),
    Focused(Option<u64>),
    Urgency(u64, bool),
    Ignored,
}

/// The last known state: niri's windows and the workspaces that name their outputs.
#[derive(Default)]
pub(super) struct Cache {
    windows: Vec<RawWindow>,
    outputs: BTreeMap<u64, String>,
}

/// Lock `mutex`, recovering the data if a thread panicked while holding it: nothing here has an
/// invariant a panic could break, and a poisoned cache must not take the dock down.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Cache {
    /// Replace the windows with a fresh snapshot.
    pub(super) fn replace_windows(&mut self, windows: Vec<RawWindow>) {
        self.windows = windows;
    }

    /// Replace the workspace-output map with a fresh snapshot.
    pub(super) fn replace_outputs(&mut self, outputs: BTreeMap<u64, String>) {
        self.outputs = outputs;
    }

    /// The dock's view of the cache, with each window joined to its output name.
    pub(super) fn windows(&self) -> Vec<Window> {
        self.windows
            .iter()
            .map(|raw| Window {
                id: raw.id.to_string(),
                app_id: raw.app_id.clone(),
                title: raw.title.clone(),
                focused: raw.focused,
                urgent: raw.urgent,
                output: raw
                    .workspace_id
                    .and_then(|workspace| self.outputs.get(&workspace).cloned()),
            })
            .collect()
    }

    /// Forget everything, after the stream ends or before a fresh snapshot.
    pub(super) fn clear(&mut self) {
        self.windows.clear();
        self.outputs.clear();
    }

    /// Apply one decoded change and say what the dock should react to. `None` means nothing
    /// visible changed, so no frame is requested.
    pub(super) fn apply(&mut self, change: Change) -> Option<WmEvent> {
        match change {
            Change::Windows(windows) => {
                self.replace_windows(windows);
                Some(WmEvent::Snapshot)
            }
            Change::Workspaces(outputs) => {
                self.replace_outputs(outputs);
                Some(WmEvent::Snapshot)
            }
            Change::Opened(window) => {
                if window.focused {
                    self.clear_focus();
                }
                match self.windows.iter_mut().find(|raw| raw.id == window.id) {
                    Some(existing) => *existing = window,
                    None => self.windows.push(window),
                }
                Some(WmEvent::Opened)
            }
            Change::Closed(id) => {
                self.windows.retain(|raw| raw.id != id);
                Some(WmEvent::Closed)
            }
            Change::Focused(id) => {
                self.clear_focus();
                if let Some(id) = id
                    && let Some(raw) = self.windows.iter_mut().find(|raw| raw.id == id)
                {
                    raw.focused = true;
                }
                Some(WmEvent::Focused)
            }
            Change::Urgency(id, urgent) => {
                if let Some(raw) = self.windows.iter_mut().find(|raw| raw.id == id) {
                    raw.urgent = urgent;
                }
                Some(WmEvent::Urgency(urgent))
            }
            Change::Ignored => None,
        }
    }

    fn clear_focus(&mut self) {
        for raw in &mut self.windows {
            raw.focused = false;
        }
    }
}

/// niri's [`Wm`]: a cache filled by one event-stream thread, with focus and close sent to a
/// short-lived command thread so a press never waits for the compositor.
pub(crate) struct Niri {
    cache: Arc<Mutex<Cache>>,
    stop: Arc<AtomicBool>,
    child: Arc<Mutex<Option<Child>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Niri {
    pub(crate) fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(Cache::default())),
            stop: Arc::new(AtomicBool::new(false)),
            child: Arc::new(Mutex::new(None)),
            thread: Mutex::new(None),
        }
    }
}

impl Wm for Niri {
    fn windows(&self) -> Vec<Window> {
        lock(&self.cache).windows()
    }

    fn focus(&self, id: &str) -> bool {
        action("focus-window", id)
    }

    fn close(&self, id: &str) -> bool {
        action("close-window", id)
    }

    fn subscribe(&self, on_event: Box<dyn Fn(WmEvent) + Send>) {
        let mut slot = lock(&self.thread);
        if slot.is_some() {
            return;
        }
        let cache = self.cache.clone();
        let stop = self.stop.clone();
        let mut io = stream::Cli::new(stop.clone(), self.child.clone());
        let spawned = std::thread::Builder::new()
            .name("omn-dock-niri".to_owned())
            .spawn(move || {
                let mut emit = |event| on_event(event);
                stream::run(
                    &cache,
                    &stop,
                    &mut io,
                    &mut |attempt| stream::backoff(attempt, &stop),
                    &mut emit,
                    &mut |warning| eprintln!("omn-dock: {warning}"),
                );
            });
        if let Ok(handle) = spawned {
            *slot = Some(handle);
        }
    }
}

impl Drop for Niri {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(mut child) = lock(&self.child).take() {
            drop(child.kill());
            drop(child.wait());
        }
        // The thread is not joined: the backoff checks the flag every 100 ms, and a callback that
        // upgraded its `Weak<Niri>` can make the stream thread the last owner, so joining it here
        // could wait on itself. It wakes, sees the flag and exits.
    }
}

/// Send one `niri msg action` on its own thread. `false` only when the thread could not start.
#[allow(dead_code)] // step 4's press handler calls it
fn action(verb: &str, id: &str) -> bool {
    let verb = verb.to_owned();
    let id = id.to_owned();
    std::thread::Builder::new()
        .name("omn-dock-niri-action".to_owned())
        .spawn(move || {
            drop(
                Command::new("niri")
                    .args(["msg", "action", &verb, "--id", &id])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .status(),
            );
        })
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wm::WmEvent;

    #[test]
    fn each_window_is_joined_to_its_output() {
        let mut cache = Cache::default();
        cache.replace_windows(
            parse::windows_json(include_str!("../../../tests/fixtures/niri-windows.json"))
                .expect("the window fixture"),
        );
        cache.replace_outputs(
            parse::workspaces_json(include_str!("../../../tests/fixtures/niri-workspaces.json"))
                .expect("the workspace fixture"),
        );
        let list = cache.windows();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].output.as_deref(), Some("DP-1"));
        assert_eq!(list[1].output.as_deref(), Some("HDMI-A-1"));
        assert_eq!(list[2].output, None);
        assert!(list[0].focused);
        assert!(list[1].urgent);
    }

    #[test]
    fn the_stream_replaces_upserts_and_clears() {
        let lines = include_str!("../../../tests/fixtures/niri-events.jsonl");
        let mut cache = Cache::default();
        let mut events = Vec::new();
        for line in lines.lines() {
            let change = parse::event_json(line).unwrap_or_else(|| panic!("unparsed: {line}"));
            if let Some(event) = cache.apply(change) {
                events.push(event);
            }
        }
        assert_eq!(
            events,
            vec![
                WmEvent::Snapshot,
                WmEvent::Snapshot,
                WmEvent::Opened,
                WmEvent::Focused,
                WmEvent::Urgency(true),
                WmEvent::Closed,
                WmEvent::Focused,
            ]
        );
        let list = cache.windows();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].id, "2");
        assert!(!list[0].focused, "the last FocusChanged cleared the focus");
        assert!(list[0].urgent);
        assert_eq!(list[0].output.as_deref(), Some("DP-1"));
    }

    #[test]
    fn an_unknown_event_is_ignored_and_a_broken_one_is_none() {
        assert_eq!(
            parse::event_json(r#"{"OutputsChanged":{"outputs":[]}}"#),
            Some(Change::Ignored)
        );
        assert!(parse::event_json(r#"{"WindowsChanged":{}}"#).is_none());
        assert!(parse::event_json("{").is_none());
    }
}
