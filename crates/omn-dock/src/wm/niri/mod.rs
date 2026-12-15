//! niri's backend: the JSON snapshot, the event cache and the event stream.

use std::collections::BTreeMap;

use super::{Window, WmEvent};

mod parse;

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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wm::WmEvent;

    #[test]
    fn each_window_is_joined_to_its_output() {
        let mut cache = Cache::default();
        cache.replace_windows(
            parse::windows_json(include_str!("../../../tests/fixtures/niri-windows.json")).unwrap(),
        );
        cache.replace_outputs(
            parse::workspaces_json(include_str!("../../../tests/fixtures/niri-workspaces.json"))
                .unwrap(),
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
