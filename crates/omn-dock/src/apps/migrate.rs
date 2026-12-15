//! `omn-dock --migrate-ags`: carry the AGS dock's pinned list into `dock.jsonc`.
//!
//! The AGS dock keeps its list in `~/.config/omn-dock-ags/config.json`, under `dock.pinnedApps`
//! and `dock.specialIcon`, in the same shape this dock reads. The migration never edits either
//! file in place: it writes `<dock.jsonc>.new` beside the settings, keeping every other key the
//! target already had, and leaves the user to diff and rename it.
//!
//! ```sh
//! omn-dock --migrate-ags                       # ~/.config/omn-dock-ags/config.json
//! omn-dock --migrate-ags /tmp/ags-config.json  # an explicit source
//! ```

use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};

use omn_theme::jsonc;
use serde_json::Value;

use crate::dock::config::{self, Config};

/// Read the AGS config in `arg` (or the default path) and write the migrated settings beside
/// `dock.jsonc`. Returns the file it wrote.
pub(crate) fn run(arg: Option<&OsStr>) -> Result<PathBuf, String> {
    let source = match arg {
        Some(path) => PathBuf::from(path),
        None => rune::dirs::home()
            .ok_or("no home directory; pass the AGS config path explicitly")?
            .join(".config/omn-dock-ags/config.json"),
    };
    let target = Config::path().ok_or("no config path; set OMN_DOCK_CONFIG")?;
    migrate(&source, &target)
}

/// [`migrate`] with the warnings the config readers produced, for the CLI to print. The tests
/// call this so a malformed entry is checked, not merely dropped.
fn migrate_with_warnings(source: &Path, target: &Path) -> Result<(PathBuf, Vec<String>), String> {
    let text = fs::read_to_string(source).map_err(|err| format!("{}: {err}", source.display()))?;
    let value: Value = serde_json::from_str(&jsonc::normalize(&text))
        .map_err(|err| format!("{}: not valid JSON: {err}", source.display()))?;
    let dock = value.get("dock");

    // The same readers `dock.jsonc` uses, so a malformed pin is dropped or defaulted exactly as a
    // hand-written one would be.
    let mut warnings = Vec::new();
    let pinned = dock
        .and_then(|dock| dock.get("pinnedApps"))
        .map_or_else(Vec::new, |value| config::pinned_from(value, &mut warnings));
    let special = dock
        .and_then(|dock| dock.get("specialIcon"))
        .map_or_else(std::collections::BTreeMap::new, |value| {
            config::special_from(value, &mut warnings)
        });

    let mut config = read_target(target)?;
    config.pinned = pinned;
    config.special = special;

    let path = new_path(target);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("{}: {err}", parent.display()))?;
    }
    fs::write(&path, config.render()).map_err(|err| format!("{}: {err}", path.display()))?;
    Ok((path, warnings))
}

/// Write `target.new` from `source` and return the file written. The warnings the config readers
/// produced are printed here, one per line, and so is the file that was read; the caller prints
/// the file it wrote. The target itself is only read, never written: the user reviews the new file
/// and renames it.
pub(crate) fn migrate(source: &Path, target: &Path) -> Result<PathBuf, String> {
    let (path, warnings) = migrate_with_warnings(source, target)?;
    for warning in warnings {
        eprintln!("omn-dock: {warning}");
    }
    println!("read {}", source.display());
    Ok(path)
}

/// The settings as they are today. A target that does not exist yet is the built-in default, so a
/// migration on a fresh install still writes a complete file.
fn read_target(target: &Path) -> Result<Config, String> {
    match fs::read_to_string(target) {
        Ok(text) => Config::from_jsonc(&text)
            .map(|(config, _)| config)
            .map_err(|err| format!("{}: {err}", target.display())),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
        Err(err) => Err(format!("{}: {err}", target.display())),
    }
}

/// `<target>.new`, the file the migration writes.
fn new_path(target: &Path) -> PathBuf {
    let mut name = target.as_os_str().to_owned();
    name.push(".new");
    PathBuf::from(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "omn-dock-migrate-{}-{name}-{n}",
            std::process::id()
        ));
        drop(fs::remove_dir_all(&path));
        fs::create_dir_all(&path).expect("a temp directory");
        path
    }

    fn put(path: &Path, text: &str) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the parent directory");
        }
        fs::write(path, text).expect("the fixture file");
    }

    const AGS: &str = r#"{
        "dock": {
            "pinnedApps": [
                { "id": "org.example.Files" },
                { "id": "org.example.Editor", "cmd": "editor --new" },
                { "id": 7 },
                { "id": "org.example.Files" }
            ],
            "specialIcon": {
                "org.example.Files": "folder-symbolic",
                "org.example.Editor": 9
            }
        }
    }"#;

    fn parsed(path: &Path) -> Config {
        let text = fs::read_to_string(path).expect("the written file");
        Config::from_jsonc(&text)
            .expect("the migration writes a valid settings file")
            .0
    }

    #[test]
    fn the_pinned_list_lands_in_order_with_its_command() {
        let dir = scratch("list");
        let source = dir.join("config.json");
        let target = dir.join("dock.jsonc");
        put(&source, AGS);

        let written = migrate(&source, &target).expect("the migration succeeds");
        assert_eq!(written, new_path(&target));
        let config = parsed(&written);
        let ids: Vec<&str> = config.pinned.iter().map(|pin| pin.id.as_str()).collect();
        assert_eq!(ids, ["org.example.Files", "org.example.Editor"]);
        assert_eq!(config.pinned[1].cmd.as_deref(), Some("editor --new"));
        assert_eq!(
            config.special.get("org.example.Files").map(String::as_str),
            Some("folder-symbolic"),
            "only the string override survives"
        );
        assert_eq!(config.special.len(), 1);
        assert!(!target.exists(), "the target is never written");
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn an_existing_target_keeps_its_other_keys() {
        let dir = scratch("keep");
        let source = dir.join("config.json");
        let target = dir.join("dock.jsonc");
        put(&source, AGS);
        put(
            &target,
            r##"{
                "magnify": { "icon_size": 32, "anchor": "pointer" },
                "theme": "light",
                "style": { "blur": true }
            }"##,
        );
        let before = fs::read_to_string(&target).expect("the target's text");

        let written = migrate(&source, &target).expect("the migration succeeds");
        let config = parsed(&written);
        assert_eq!(config.icon_size, 32.0);
        assert_eq!(config.anchor, crate::dock::Anchor::Pointer);
        assert_eq!(config.theme, crate::dock::theme::Theme::Light);
        assert!(config.blur && config.glass, "blur implies the glass fill");
        assert_eq!(config.pinned.len(), 2);
        assert_eq!(
            fs::read_to_string(&target).expect("the target's text"),
            before,
            "the target keeps its own bytes"
        );
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_second_run_rewrites_the_new_file() {
        let dir = scratch("rerun");
        let source = dir.join("config.json");
        let target = dir.join("dock.jsonc");
        put(
            &source,
            r#"{"dock": {"pinnedApps": [{"id": "org.example.One"}]}}"#,
        );
        migrate(&source, &target).expect("the first run succeeds");
        put(
            &source,
            r#"{"dock": {"pinnedApps": [{"id": "org.example.Two"}]}}"#,
        );

        let written = migrate(&source, &target).expect("the second run succeeds");
        let config = parsed(&written);
        assert_eq!(config.pinned.len(), 1);
        assert_eq!(config.pinned[0].id, "org.example.Two");
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_config_without_dock_lists_writes_empty_ones() {
        let dir = scratch("empty");
        let source = dir.join("config.json");
        let target = dir.join("dock.jsonc");
        put(&source, "{ \"dock\": { \"monitor\": \"DP-1\" } }");

        let written = migrate(&source, &target).expect("a missing list is not an error");
        let config = parsed(&written);
        assert!(config.pinned.is_empty() && config.special.is_empty());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn invalid_json_is_an_error() {
        let dir = scratch("invalid");
        let source = dir.join("config.json");
        let target = dir.join("dock.jsonc");
        put(&source, "{ \"dock\": ");

        let err = migrate(&source, &target).expect_err("not JSON");
        assert!(err.contains("not valid JSON"), "{err}");
        assert!(!new_path(&target).exists(), "nothing is written");
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_malformed_entry_warns_and_is_skipped() {
        let dir = scratch("warn");
        let source = dir.join("config.json");
        let target = dir.join("dock.jsonc");
        put(
            &source,
            r#"{"dock": {"pinnedApps": [{"id": 7}, {"id": "org.example.One"}], "specialIcon": {"org.example.One": 9}}}"#,
        );

        let (written, warnings) =
            migrate_with_warnings(&source, &target).expect("the migration succeeds");
        let config = parsed(&written);
        assert_eq!(config.pinned.len(), 1);
        assert_eq!(config.pinned[0].id, "org.example.One");
        assert!(config.special.is_empty());
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_missing_source_names_the_path() {
        let dir = scratch("missing");
        let source = dir.join("absent.json");
        let target = dir.join("dock.jsonc");

        let err = migrate(&source, &target).expect_err("no source");
        assert!(err.contains("absent.json"), "{err}");
        drop(fs::remove_dir_all(dir));
    }
}
