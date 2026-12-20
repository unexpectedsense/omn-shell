//! The shared monitor selection value and its display matching rules.

use serde_json::{Map, Value};

/// How many displays the bar and the dock use.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    All,
    Selected,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::All => "all",
            Mode::Selected => "selected",
        }
    }
}

/// The shared `monitors` object stored in both component configs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Monitors {
    pub mode: Mode,
    pub selected: Vec<String>,
}

impl Monitors {
    /// Parse a `monitors` object value. Anything bad warns and keeps the default.
    pub fn from_value(value: &Value, prefix: &str, warnings: &mut Vec<String>) -> Self {
        let Some(object) = value.as_object() else {
            warnings.push(format!("`{prefix}` is not an object; keeping the defaults"));
            return Self::default();
        };
        let mut monitors = Self::default();
        if let Some(mode) = object.get("mode") {
            match mode.as_str() {
                Some("all") => monitors.mode = Mode::All,
                Some("selected") => monitors.mode = Mode::Selected,
                Some(other) => warnings.push(format!(
                    "`{prefix}.mode`: \"{other}\" is not \"all\" or \"selected\"; using \"all\""
                )),
                None => warnings.push(format!(
                    "`{prefix}.mode` is not a string; using \"all\""
                )),
            }
        }
        if let Some(selected) = object.get("selected") {
            monitors.selected = selected_from(selected, &format!("{prefix}.selected"), warnings);
        }
        monitors
    }

    /// Parse the top-level `monitors` key in a JSONC file.
    ///
    /// `Ok(None)` means valid JSONC without a `monitors` key. `Err` means malformed JSONC or a
    /// non-object top level; a bad `monitors` value inside valid JSONC returns defaults plus
    /// warnings.
    pub fn parse_file(
        text: &str,
        file: &str,
    ) -> Result<Option<(Self, Vec<String>)>, String> {
        let normalized = omn_theme::jsonc::normalize(text);
        let value: Value = serde_json::from_str(&normalized)
            .map_err(|err| format!("{file}: not valid JSON ({err})"))?;
        let Some(object) = value.as_object() else {
            return Err(format!("{file}: not a JSON object"));
        };
        let Some(monitors) = object.get("monitors") else {
            return Ok(None);
        };
        let mut warnings = Vec::new();
        let parsed = Self::from_value(monitors, "monitors", &mut warnings);
        Ok(Some((parsed, warnings)))
    }

    /// Parse the `monitors` field from an already-parsed top-level object.
    pub fn from_object(object: &Map<String, Value>, warnings: &mut Vec<String>) -> Self {
        match object.get("monitors") {
            None => Self::default(),
            Some(value) => Self::from_value(value, "monitors", warnings),
        }
    }

    /// Whether a display with this connector name is selected.
    pub fn matches(&self, name: Option<&str>, warnings: &mut Vec<String>) -> bool {
        match self.mode {
            Mode::All => true,
            Mode::Selected => match name {
                Some(name) => self.selected.iter().any(|selected| selected == name),
                None => {
                    warnings.push(
                        "monitors: an unnamed display cannot be selected; omitting it".to_owned(),
                    );
                    false
                }
            },
        }
    }

    /// The JSON value written back by the settings window.
    pub fn to_value(&self) -> Value {
        serde_json::json!({
            "mode": self.mode.as_str(),
            "selected": self.selected,
        })
    }
}

fn selected_from(value: &Value, prefix: &str, warnings: &mut Vec<String>) -> Vec<String> {
    let Some(items) = value.as_array() else {
        warnings.push(format!("`{prefix}` is not an array; keeping []"));
        return Vec::new();
    };
    let mut selected = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some(name) = item.as_str() else {
            warnings.push(format!(
                "`{prefix}[{index}]` is not a string; skipping it"
            ));
            continue;
        };
        let name = name.trim();
        if name.is_empty() {
            warnings.push(format!(
                "`{prefix}[{index}]` is empty; skipping it"
            ));
            continue;
        }
        if !selected.iter().any(|existing| existing == name) {
            selected.push(name.to_owned());
        }
    }
    selected
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_all_and_empty() {
        let monitors = Monitors::default();
        assert_eq!(monitors.mode, Mode::All);
        assert!(monitors.selected.is_empty());
    }

    #[test]
    fn parses_exact_modes() {
        let mut warnings = Vec::new();
        let selected = Monitors::from_value(
            &serde_json::json!({"mode": "selected", "selected": ["DP-1"]}),
            "monitors",
            &mut warnings,
        );
        assert_eq!(selected.mode, Mode::Selected);
        assert_eq!(selected.selected, vec!["DP-1"]);
        assert!(warnings.is_empty());

        let all = Monitors::from_value(
            &serde_json::json!({"mode": "all"}),
            "monitors",
            &mut warnings,
        );
        assert_eq!(all.mode, Mode::All);
    }

    #[test]
    fn invalid_mode_warns_and_keeps_all() {
        let mut warnings = Vec::new();
        let monitors = Monitors::from_value(
            &serde_json::json!({"mode": "some"}),
            "monitors",
            &mut warnings,
        );
        assert_eq!(monitors.mode, Mode::All);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("monitors.mode"), "{}", warnings[0]);

        warnings.clear();
        let monitors = Monitors::from_value(
            &serde_json::json!({"mode": 3}),
            "monitors",
            &mut warnings,
        );
        assert_eq!(monitors.mode, Mode::All);
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn selected_cleans_strings_and_dedupes() {
        let mut warnings = Vec::new();
        let monitors = Monitors::from_value(
            &serde_json::json!({"mode": "selected", "selected": [" DP-1 ", "DP-1", 4, "  ", "HDMI-A-1"]}),
            "monitors",
            &mut warnings,
        );
        assert_eq!(monitors.selected, vec!["DP-1", "HDMI-A-1"]);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn non_array_selected_warns_and_keeps_empty() {
        let mut warnings = Vec::new();
        let monitors = Monitors::from_value(
            &serde_json::json!({"mode": "selected", "selected": "DP-1"}),
            "monitors",
            &mut warnings,
        );
        assert!(monitors.selected.is_empty());
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn parse_file_honours_missing_key_and_malformed_input() {
        assert!(
            Monitors::parse_file("{}", "dock.jsonc")
                .expect("valid JSONC")
                .is_none()
        );
        assert!(Monitors::parse_file("{", "dock.jsonc").is_err());
        assert!(Monitors::parse_file("[]", "dock.jsonc").is_err());
        let (value, warnings) = Monitors::parse_file(
            "{\"monitors\": {\"mode\": \"selected\", \"selected\": [\"DP-1\"]}}",
            "dock.jsonc",
        )
        .expect("valid JSONC")
        .expect("the key exists");
        assert_eq!(value.mode, Mode::Selected);
        assert_eq!(value.selected, vec!["DP-1"]);
        assert!(warnings.is_empty());
    }

    #[test]
    fn all_matches_named_and_unnamed_displays() {
        let mut warnings = Vec::new();
        let monitors = Monitors::default();
        assert!(monitors.matches(Some("DP-1"), &mut warnings));
        assert!(monitors.matches(None, &mut warnings));
        assert!(warnings.is_empty());
    }

    #[test]
    fn selected_matches_exact_case_only() {
        let mut warnings = Vec::new();
        let monitors = Monitors {
            mode: Mode::Selected,
            selected: vec!["DP-1".to_owned()],
        };
        assert!(monitors.matches(Some("DP-1"), &mut warnings));
        assert!(!monitors.matches(Some("dp-1"), &mut warnings));
        assert!(!monitors.matches(Some("HDMI-A-1"), &mut warnings));
    }

    #[test]
    fn selected_omits_unnamed_with_one_warning() {
        let mut warnings = Vec::new();
        let monitors = Monitors {
            mode: Mode::Selected,
            selected: vec!["DP-1".to_owned()],
        };
        assert!(!monitors.matches(None, &mut warnings));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn empty_selected_matches_nothing() {
        let mut warnings = Vec::new();
        let monitors = Monitors {
            mode: Mode::Selected,
            selected: Vec::new(),
        };
        assert!(!monitors.matches(Some("DP-1"), &mut warnings));
    }

    #[test]
    fn round_trips_to_value() {
        let monitors = Monitors {
            mode: Mode::Selected,
            selected: vec!["DP-1".to_owned()],
        };
        assert_eq!(
            monitors.to_value(),
            serde_json::json!({"mode": "selected", "selected": ["DP-1"]})
        );
    }
}
