//! niri's JSON parsers: the window snapshot, the workspace-output map and one event line.

use std::collections::BTreeMap;

use serde_json::Value;

use super::{Change, RawWindow};

/// Every window niri reports, in its order. A record without a numeric `id` is dropped; the
/// nullable fields become empty strings or `None`. A non-empty list that keeps nothing is
/// unreadable, not an empty session, so a protocol drift warns instead of clearing the dock.
pub(super) fn windows_json(text: &str) -> Option<Vec<RawWindow>> {
    let value: Value = serde_json::from_str(text).ok()?;
    windows(value.as_array()?)
}

/// The id → output name map the snapshot needs to name each window's display.
pub(super) fn workspaces_json(text: &str) -> Option<BTreeMap<u64, String>> {
    let value: Value = serde_json::from_str(text).ok()?;
    Some(workspaces(value.as_array()?))
}

/// One `niri msg --json event-stream` line. A known key with a body of the wrong shape is `None`;
/// a key this dock does not follow is `Change::Ignored`.
pub(super) fn event_json(line: &str) -> Option<Change> {
    let value: Value = serde_json::from_str(line).ok()?;
    let object = value.as_object()?;
    let (key, body) = object.iter().next()?;
    Some(match key.as_str() {
        "WindowsChanged" => Change::Windows(windows(body.get("windows")?.as_array()?)?),
        "WorkspacesChanged" => Change::Workspaces(workspaces(body.get("workspaces")?.as_array()?)),
        "WindowOpenedOrChanged" => Change::Opened(window(body.get("window")?)?),
        "WindowClosed" => Change::Closed(body.get("id")?.as_u64()?),
        "WindowFocusChanged" => Change::Focused(body.get("id").and_then(Value::as_u64)),
        "WindowUrgencyChanged" => {
            Change::Urgency(body.get("id")?.as_u64()?, body.get("urgent")?.as_bool()?)
        }
        _ => Change::Ignored,
    })
}

fn windows(array: &[Value]) -> Option<Vec<RawWindow>> {
    let parsed: Vec<RawWindow> = array.iter().filter_map(window).collect();
    if parsed.is_empty() && !array.is_empty() {
        return None;
    }
    Some(parsed)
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

fn workspaces(array: &[Value]) -> BTreeMap<u64, String> {
    array
        .iter()
        .filter_map(|workspace| {
            let id = workspace.get("id")?.as_u64()?;
            let output = workspace.get("output")?.as_str()?.to_owned();
            Some((id, output))
        })
        .collect()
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
        let list = windows_json(include_str!("../../../tests/fixtures/niri-windows.json"))
            .expect("the window fixture");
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
        let outputs = workspaces_json(include_str!("../../../tests/fixtures/niri-workspaces.json"))
            .expect("the workspace fixture");
        assert_eq!(outputs.get(&10).map(String::as_str), Some("DP-1"));
        assert_eq!(outputs.get(&11).map(String::as_str), Some("HDMI-A-1"));
    }

    #[test]
    fn a_malformed_snapshot_is_none_not_a_panic() {
        assert!(windows_json("not json").is_none());
        assert!(windows_json(r#"{"windows": []}"#).is_none());
        assert!(workspaces_json("[] trailing").is_none());
    }

    #[test]
    fn a_list_of_unreadable_records_is_none_but_an_empty_list_is_not() {
        let drifted = r#"[
            {"title": "Draft"},
            {"app_id": "org.example.Editor", "workspace_id": 10}
        ]"#;
        assert!(
            windows_json(drifted).is_none(),
            "every record lacked an id, so the shape is unknown"
        );
        assert_eq!(
            windows_json("[]").map(|list| list.len()),
            Some(0),
            "an empty session is a real empty list"
        );
        let partial = r#"[
            {"id": 1, "app_id": "org.example.Editor"},
            {"title": "no id"}
        ]"#;
        assert_eq!(
            windows_json(partial).map(|list| list.len()),
            Some(1),
            "the records that parse are kept"
        );
    }
}
