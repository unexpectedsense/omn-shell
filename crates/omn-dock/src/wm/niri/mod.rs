//! niri's backend: the JSON snapshot, the event cache and the event stream.

use std::collections::BTreeMap;

use super::Window;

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
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
