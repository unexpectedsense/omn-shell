//! Bluetooth transfer preferences shared by the bar and the settings window:
//! downloads folder and folder opener.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

/// Where completed Bluetooth transfers are moved unless configured otherwise.
pub const DEFAULT_DOWNLOADS_DIR: &str = "~/Downloads/bluetooth";
/// The program that opens a completed transfer's folder unless configured otherwise.
pub const DEFAULT_OPENER: &str = "nautilus";

/// The Bluetooth transfer preferences read from the bar's `settings.jsonc`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BluetoothSettings {
    pub downloads_dir: String,
    pub opener: String,
}

impl Default for BluetoothSettings {
    fn default() -> Self {
        Self {
            downloads_dir: DEFAULT_DOWNLOADS_DIR.to_owned(),
            opener: DEFAULT_OPENER.to_owned(),
        }
    }
}

/// Reads the root `"bluetooth"` object, warning and falling back on bad values.
pub fn parse_bluetooth(
    object: &Map<String, Value>,
    warnings: &mut Vec<String>,
) -> BluetoothSettings {
    let defaults = BluetoothSettings::default();
    let Some(block) = object.get("bluetooth") else {
        return defaults;
    };
    let Some(settings) = block.as_object() else {
        warnings.push("`bluetooth` is not an object; keeping the defaults".to_owned());
        return defaults;
    };
    let downloads_dir = match settings.get("downloads_dir") {
        None => defaults.downloads_dir.clone(),
        Some(Value::String(raw)) => match validate_downloads_dir(raw) {
            Ok(value) => value,
            Err(why) => {
                warnings.push(format!(
                    "`bluetooth.downloads_dir`: {why}; using \"{}\"",
                    defaults.downloads_dir
                ));
                defaults.downloads_dir.clone()
            }
        },
        Some(_) => {
            warnings.push(format!(
                "`bluetooth.downloads_dir` is not a string; using \"{}\"",
                defaults.downloads_dir
            ));
            defaults.downloads_dir.clone()
        }
    };
    let opener = match settings.get("opener") {
        None => defaults.opener.clone(),
        Some(Value::String(raw)) => match validate_opener(raw) {
            Ok(value) => value,
            Err(why) => {
                warnings.push(format!(
                    "`bluetooth.opener`: {why}; using \"{}\"",
                    defaults.opener
                ));
                defaults.opener.clone()
            }
        },
        Some(_) => {
            warnings.push(format!(
                "`bluetooth.opener` is not a string; using \"{}\"",
                defaults.opener
            ));
            defaults.opener.clone()
        }
    };
    BluetoothSettings {
        downloads_dir,
        opener,
    }
}

/// Trims and accepts `~`, `~/...` or an absolute path.
pub fn validate_downloads_dir(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("must not be empty");
    }
    if trimmed == "~" || trimmed.starts_with("~/") || Path::new(trimmed).is_absolute() {
        Ok(trimmed.to_owned())
    } else {
        Err("must be an absolute path or start with ~/")
    }
}

/// Splits a command into program and arguments without a shell.
pub fn parse_command(raw: &str) -> Result<(String, Vec<String>), String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut in_token = false;
    let mut quote: Option<char> = None;
    let mut chars = raw.chars();
    while let Some(c) = chars.next() {
        if let Some(active) = quote {
            if c == active {
                quote = None;
            } else if active == '"' && c == '\\' {
                let Some(escaped) = chars.next() else {
                    return Err("unfinished escape".to_owned());
                };
                current.push(escaped);
                in_token = true;
            } else {
                current.push(c);
                in_token = true;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                in_token = true;
            }
            '\\' => {
                let Some(escaped) = chars.next() else {
                    return Err("unfinished escape".to_owned());
                };
                current.push(escaped);
                in_token = true;
            }
            c if c.is_whitespace() => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            c => {
                current.push(c);
                in_token = true;
            }
        }
    }
    if quote.is_some() {
        return Err("unclosed quote".to_owned());
    }
    if in_token {
        tokens.push(current);
    }
    let Some(program) = tokens.first().cloned() else {
        return Err("empty command".to_owned());
    };
    if program.is_empty() {
        return Err("empty program".to_owned());
    }
    Ok((program, tokens.into_iter().skip(1).collect()))
}

/// Trims an opener and validates that it names a program with balanced quotes.
pub fn validate_opener(raw: &str) -> Result<String, &'static str> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("must name a program");
    }
    parse_command(trimmed).map_err(|_| "has invalid quoting or escapes")?;
    Ok(trimmed.to_owned())
}

/// Expands a validated downloads folder; `~/...` uses `home` when available.
pub fn resolve_downloads_dir(settings: &BluetoothSettings, home: Option<&Path>) -> PathBuf {
    let raw = validate_downloads_dir(&settings.downloads_dir)
        .unwrap_or_else(|_| DEFAULT_DOWNLOADS_DIR.to_owned());
    if raw == "~" {
        return home
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        return match home {
            Some(home) => home.join(rest),
            None => PathBuf::from(rest),
        };
    }
    PathBuf::from(raw)
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use serde_json::Value;

    use super::*;
    use crate::defaults;

    fn parse_text(text: &str) -> (BluetoothSettings, Vec<String>) {
        let value: Value = serde_json::from_str(&omn_theme::jsonc::normalize(text))
            .expect("valid JSONC");
        let object = value.as_object().expect("object");
        let mut warnings = Vec::new();
        let settings = parse_bluetooth(object, &mut warnings);
        (settings, warnings)
    }

    #[test]
    fn defaults_are_the_bluetooth_downloads_folder_and_nautilus() {
        assert_eq!(
            BluetoothSettings::default(),
            BluetoothSettings {
                downloads_dir: "~/Downloads/bluetooth".to_owned(),
                opener: "nautilus".to_owned(),
            }
        );
        assert_eq!(
            parse_text("{}"),
            (BluetoothSettings::default(), Vec::new())
        );
    }

    #[test]
    fn the_default_settings_file_has_the_bluetooth_block_and_parses_cleanly() {
        assert!(defaults::BAR_SETTINGS.contains("\"bluetooth\""));
        assert!(defaults::BAR_SETTINGS.contains("\"downloads_dir\": \"~/Downloads/bluetooth\""));
        assert!(defaults::BAR_SETTINGS.contains("\"opener\": \"nautilus\""));
        assert!(defaults::BAR_SETTINGS.contains("// Bluetooth file transfers."));
        assert_eq!(
            parse_text(defaults::BAR_SETTINGS),
            (BluetoothSettings::default(), Vec::new())
        );
    }

    #[test]
    fn valid_settings_round_trip_trimmed() {
        let (settings, warnings) = parse_text(
            r##"{
              "bluetooth": {
                "downloads_dir": "  /tmp/bluetooth files  ",
                "opener": "  nautilus --new-window  "
              }
            }"##,
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(settings.downloads_dir, "/tmp/bluetooth files");
        assert_eq!(settings.opener, "nautilus --new-window");

        for dir in ["~", "~/Pictures", "/var/tmp/in"] {
            let (settings, warnings) =
                parse_text(&format!(r#"{{"bluetooth":{{"downloads_dir":"{dir}"}}}}"#));
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(settings.downloads_dir, dir);
            assert_eq!(settings.opener, "nautilus");
        }
    }

    #[test]
    fn invalid_downloads_paths_warn_and_fall_back() {
        for raw in ["", "Downloads", "~bob/x"] {
            let (settings, warnings) = parse_text(&format!(
                r#"{{"bluetooth":{{"downloads_dir":"{raw}"}}}}"#
            ));
            assert_eq!(settings.downloads_dir, "~/Downloads/bluetooth", "{raw:?}");
            assert_eq!(warnings.len(), 1, "{raw:?}: {warnings:?}");
            assert!(warnings[0].contains("bluetooth.downloads_dir"), "{warnings:?}");
        }
    }

    #[test]
    fn invalid_bluetooth_types_and_openers_warn_and_fall_back() {
        let (settings, warnings) = parse_text(r#"{"bluetooth": 3}"#);
        assert_eq!(settings, BluetoothSettings::default());
        assert_eq!(warnings.len(), 1, "{warnings:?}");

        let (settings, warnings) = parse_text(
            r#"{"bluetooth":{"downloads_dir":true,"opener":7}}"#,
        );
        assert_eq!(settings, BluetoothSettings::default());
        assert_eq!(warnings.len(), 2, "{warnings:?}");

        for opener in ["", "nautilus 'unclosed", "nautilus \"unclosed", "nautilus \\"] {
            let text = serde_json::json!({"bluetooth": {"opener": opener}}).to_string();
            let (settings, warnings) = parse_text(&text);
            assert_eq!(settings.opener, "nautilus", "{opener:?}");
            assert_eq!(warnings.len(), 1, "{opener:?}: {warnings:?}");
            assert!(warnings[0].contains("bluetooth.opener"), "{warnings:?}");
        }
    }

    #[test]
    fn command_parsing_splits_quotes_and_backslash_without_a_shell() {
        assert_eq!(
            parse_command("nautilus --new-window"),
            Ok(("nautilus".to_owned(), vec!["--new-window".to_owned()]))
        );
        assert_eq!(
            parse_command(r#"'my opener' "a b" c\ d"#),
            Ok((
                "my opener".to_owned(),
                vec!["a b".to_owned(), "c d".to_owned()]
            ))
        );
        assert_eq!(
            parse_command("dolphin --select"),
            Ok(("dolphin".to_owned(), vec!["--select".to_owned()]))
        );
        for bad in ["", "   ", "'unclosed", "\"unclosed", "nautilus \\"] {
            assert!(parse_command(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn validators_trim_and_reject_bad_values() {
        assert_eq!(
            validate_downloads_dir("  ~/Downloads/bluetooth  "),
            Ok("~/Downloads/bluetooth".to_owned())
        );
        assert_eq!(validate_downloads_dir("~"), Ok("~".to_owned()));
        assert_eq!(validate_downloads_dir("/tmp/x"), Ok("/tmp/x".to_owned()));
        assert!(validate_downloads_dir("").is_err());
        assert!(validate_downloads_dir("Downloads/bluetooth").is_err());
        assert!(validate_downloads_dir("~bob/x").is_err());

        assert_eq!(
            validate_opener("  nautilus --new-window  "),
            Ok("nautilus --new-window".to_owned())
        );
        assert_eq!(
            validate_opener(r#"'my opener' --flag"#),
            Ok("'my opener' --flag".to_owned())
        );
        assert!(validate_opener("").is_err());
        assert!(validate_opener("nautilus 'unclosed").is_err());
    }

    #[test]
    fn resolving_expands_the_home_prefix_and_falls_back_when_home_is_missing() {
        let home = Path::new("/home/me");
        let settings = |dir: &str| BluetoothSettings {
            downloads_dir: dir.to_owned(),
            opener: "nautilus".to_owned(),
        };
        assert_eq!(
            resolve_downloads_dir(&settings("~/Downloads/bluetooth"), Some(home)),
            PathBuf::from("/home/me/Downloads/bluetooth")
        );
        assert_eq!(
            resolve_downloads_dir(&settings("~"), Some(home)),
            PathBuf::from("/home/me")
        );
        assert_eq!(
            resolve_downloads_dir(&settings("/tmp/x"), Some(home)),
            PathBuf::from("/tmp/x")
        );
        assert_eq!(
            resolve_downloads_dir(&settings("~/Downloads/bluetooth"), None),
            PathBuf::from("Downloads/bluetooth")
        );
        assert_eq!(
            resolve_downloads_dir(&settings("~"), None),
            PathBuf::from(".")
        );
        assert_eq!(
            resolve_downloads_dir(&settings("relative"), Some(home)),
            PathBuf::from("/home/me/Downloads/bluetooth")
        );
    }
}
