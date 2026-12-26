//! Language catalog metadata: folder rules and reading each file's `meta.code` / `meta.name`.
//!
//! The bar keeps its message tables and the settings window only needs the selector rows, so the
//! discovery rules live here.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The largest catalog considered.
pub const MAX_BYTES: u64 = 256 * 1024;
/// The only catalog format this build understands.
pub const FORMAT_VERSION: u32 = 1;

/// The built-in catalogs always present even before the bar has seeded its folder.
pub const BUILTIN: [(&str, &str); 2] = [("en", "English"), ("es", "Español")];

/// The metadata one selector row needs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CatalogMeta {
    pub code: String,
    pub name: String,
}

/// The language folder: `$OMN_BAR_LANG`, else `~/.config/omynix/apps/omn-bar/lang/`.
pub fn lang_dir(env_override: Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = env_override.filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix")
        .map(|dirs| dirs.config().join("apps").join("omn-bar").join("lang"))
}

/// Read one catalog file's selector metadata.
pub fn read_meta(file: &str, text: &str) -> Result<CatalogMeta, String> {
    let normalized = omn_theme::jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("{file}: not valid JSON ({err})"))?;
    let object = value
        .as_object()
        .ok_or_else(|| format!("{file}: not a JSON object"))?;
    let meta = object
        .get("meta")
        .and_then(Value::as_object)
        .ok_or_else(|| format!("{file}: no meta object"))?;
    let code = meta
        .get("code")
        .and_then(Value::as_str)
        .filter(|code| !code.is_empty())
        .ok_or_else(|| format!("{file}: no meta.code"))?;
    let version = meta
        .get("format_version")
        .and_then(Value::as_u64)
        .unwrap_or(FORMAT_VERSION as u64);
    if version != FORMAT_VERSION as u64 {
        return Err(format!(
            "{file}: unsupported format_version {version}; this build reads {FORMAT_VERSION}"
        ));
    }
    let name = meta
        .get("name")
        .and_then(Value::as_str)
        .filter(|name| !name.is_empty())
        .unwrap_or(code);
    Ok(CatalogMeta {
        code: code.to_owned(),
        name: name.to_owned(),
    })
}

/// The built-in metadata plus every valid `*.jsonc` file in `dir`, sorted by code.
///
/// A missing folder is not a warning: the built-ins are still available. Invalid files are
/// skipped with one warning each; a folder file replaces a built-in with the same code, and a
/// second folder file with an already-seen code warns and is ignored.
pub fn catalogs(dir: Option<&Path>, warnings: &mut Vec<String>) -> Vec<CatalogMeta> {
    let mut by_code: BTreeMap<String, CatalogMeta> = BUILTIN
        .iter()
        .map(|(code, name)| {
            (
                (*code).to_owned(),
                CatalogMeta {
                    code: (*code).to_owned(),
                    name: (*name).to_owned(),
                },
            )
        })
        .collect();
    let Some(dir) = dir else {
        return by_code.into_values().collect();
    };
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            return by_code.into_values().collect();
        }
        Err(err) => {
            warnings.push(format!("{}: {err}", dir.display()));
            return by_code.into_values().collect();
        }
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonc"))
        .collect();
    files.sort();
    let mut from_folder = std::collections::BTreeSet::new();
    for file in files {
        let name = file
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let size = std::fs::metadata(&file).map(|meta| meta.len()).unwrap_or(0);
        if size > MAX_BYTES {
            warnings.push(format!(
                "{name}: larger than {} KiB; ignored",
                MAX_BYTES / 1024
            ));
            continue;
        }
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) => {
                warnings.push(format!("{name}: {err}"));
                continue;
            }
        };
        match read_meta(&name, &text) {
            Ok(meta) => {
                if !from_folder.insert(meta.code.clone()) {
                    warnings.push(format!(
                        "{name}: language \"{}\" conflicts with an earlier file; ignored",
                        meta.code
                    ));
                } else {
                    by_code.insert(meta.code.clone(), meta);
                }
            }
            Err(why) => warnings.push(why),
        }
    }
    by_code.into_values().collect()
}

/// Selector rows: `Automatic` first, then each catalog.
pub fn choices(metas: &[CatalogMeta]) -> Vec<(String, String)> {
    let mut rows = vec![("auto".to_owned(), "Automatic".to_owned())];
    rows.extend(
        metas
            .iter()
            .map(|meta| (meta.code.clone(), meta.name.clone())),
    );
    rows
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "omn-config-lang-{name}-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).unwrap_or(());
        dir
    }

    fn catalog(code: &str, name: &str) -> String {
        format!(
            "{{\"meta\":{{\"code\":\"{code}\",\"name\":\"{name}\",\"format_version\":1}}}}"
        )
    }

    #[test]
    fn discovers_valid_catalogs_in_deterministic_order_and_skips_invalid() {
        let dir = dir("discover");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("zz.jsonc"), catalog("fr", "Français")).unwrap();
        std::fs::write(dir.join("aa.jsonc"), "{ broken").unwrap();
        std::fs::write(dir.join("bb.jsonc"), "{\"meta\":{}}").unwrap();
        let mut warnings = Vec::new();
        let found = catalogs(Some(&dir), &mut warnings);
        let codes: Vec<&str> = found.iter().map(|meta| meta.code.as_str()).collect();
        assert_eq!(codes, vec!["en", "es", "fr"]);
        assert_eq!(found[2].name, "Français");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn folder_file_overrides_builtin_but_duplicate_warns() {
        let dir = dir("override");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.jsonc"), catalog("en", "English (custom)")).unwrap();
        std::fs::write(dir.join("b.jsonc"), catalog("en", "English again")).unwrap();
        let mut warnings = Vec::new();
        let found = catalogs(Some(&dir), &mut warnings);
        let en = found.iter().find(|meta| meta.code == "en").unwrap();
        assert_eq!(en.name, "English (custom)");
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("conflicts"), "{}", warnings[0]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn missing_folder_keeps_builtins_without_warnings() {
        let dir = dir("missing");
        let mut warnings = Vec::new();
        let found = catalogs(Some(&dir), &mut warnings);
        assert_eq!(found.len(), 2);
        assert!(warnings.is_empty());
    }

    #[test]
    fn choices_put_automatic_first() {
        let metas = vec![CatalogMeta {
            code: "en".to_owned(),
            name: "English".to_owned(),
        }];
        assert_eq!(
            choices(&metas),
            vec![
                ("auto".to_owned(), "Automatic".to_owned()),
                ("en".to_owned(), "English".to_owned())
            ]
        );
    }

    #[test]
    fn lang_dir_honours_the_override_and_default() {
        assert_eq!(
            lang_dir(Some(OsString::from("/tmp/lang"))),
            Some(PathBuf::from("/tmp/lang"))
        );
        let default = lang_dir(Some(OsString::new())).expect("a config folder");
        assert!(
            default.ends_with("omynix/apps/omn-bar/lang"),
            "{}",
            default.display()
        );
    }
}
