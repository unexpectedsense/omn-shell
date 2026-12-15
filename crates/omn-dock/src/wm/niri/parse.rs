//! niri's JSON parsers: the window snapshot and the workspace-output map.

use std::collections::BTreeMap;

use serde_json::Value;

use super::RawWindow;

/// Every window niri reports, in its order. A record without a numeric `id` is dropped; the
/// nullable fields become empty strings or `None`.
pub(super) fn windows_json(text: &str) -> Option<Vec<RawWindow>> {
    let value: Value = serde_json::from_str(text).ok()?;
    let array = value.as_array()?;
    Some(array.iter().filter_map(window).collect())
}

fn window(value: &Value) -> Option<RawWindow> {
    Some(RawWindow {
        id: value.get("id")?.as_u64()?,
        app_id: text(value, "app_id"),
        title: text(value, "title"),
        workspace_id: value.get("workspace_id").and_then(Value::as_u64),
        focused: flag(value, "is_focused"),
        urgent: flag(value, "is_urgent"),
    })
}

/// The id → output name map the snapshot needs to name each window's display.
pub(super) fn workspaces_json(text: &str) -> Option<BTreeMap<u64, String>> {
    let value: Value = serde_json::from_str(text).ok()?;
    let array = value.as_array()?;
    Some(
        array
            .iter()
            .filter_map(|workspace| {
                let id = workspace.get("id")?.as_u64()?;
                let output = workspace.get("output")?.as_str()?.to_owned();
                Some((id, output))
            })
            .collect(),
    )
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_snapshot_keeps_every_window_and_its_focus() {
        let list = windows_json(include_str!("../../../tests/fixtures/niri-windows.json")).unwrap();
        assert_eq!(list.len(), 3);
        assert_eq!(list[0].id, 1);
        assert_eq!(list[0].app_id, "org.example.Editor");
        assert_eq!(list[0].workspace_id, Some(10));
        assert!(list[0].focused);
        assert!(list[1].urgent);
        assert_eq!(list[2].app_id, "");
        assert_eq!(list[2].title, "");
    }

    #[test]
    fn the_workspaces_name_each_output() {
        let outputs =
            workspaces_json(include_str!("../../../tests/fixtures/niri-workspaces.json")).unwrap();
        assert_eq!(outputs.get(&10).map(String::as_str), Some("DP-1"));
        assert_eq!(outputs.get(&11).map(String::as_str), Some("HDMI-A-1"));
    }

    #[test]
    fn a_malformed_snapshot_is_none_not_a_panic() {
        assert!(windows_json("not json").is_none());
        assert!(windows_json(r#"{"windows": []}"#).is_none());
        assert!(workspaces_json("[] trailing").is_none());
    }
}
