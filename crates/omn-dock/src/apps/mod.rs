//! The pinned applications: their `.desktop` entries and their icons.

use std::collections::BTreeMap;
use std::path::PathBuf;

pub(crate) mod desktop;
pub(crate) mod fixtures;
pub(crate) mod icons;
pub(crate) mod launch;
pub(crate) mod migrate;
pub(crate) mod pins;
pub(crate) mod running;

/// One entry of `pinnedApps`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Pin {
    pub(crate) id: String,
    pub(crate) cmd: Option<String>,
}

/// Where an entry's icon comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum IconSource {
    File(PathBuf),
    Fixture(&'static [u8]),
    Missing,
}

/// One resolved pinned app, ready to draw and to join against the compositor's windows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) class: Option<String>,
    pub(crate) desktop: Option<PathBuf>,
    pub(crate) stem: Option<String>,
    pub(crate) icon_name: Option<String>,
    pub(crate) exec: Option<String>,
    pub(crate) cmd: Option<String>,
    pub(crate) pin_id: String,
    pub(crate) pin_cmd: Option<String>,
    pub(crate) pinned: bool,
    pub(crate) icon: IconSource,
}

impl Entry {
    /// Whether the window's `app_id` names this entry: its id, its class or its file stem, in that
    /// order, each compared through [`normalise`].
    ///
    /// A window without an `app_id` matches nothing, and a blank candidate is skipped: an empty
    /// `StartupWMClass=` would otherwise join every app-id-less window, and an empty id or stem
    /// must not stand for a name either.
    pub(crate) fn matches(&self, window: &crate::wm::Window) -> bool {
        let app_id = normalise(&window.app_id);
        if app_id.is_empty() {
            return false;
        }
        let agrees = |candidate: &str| {
            let candidate = normalise(candidate);
            !candidate.is_empty() && candidate == app_id
        };
        agrees(&self.id)
            || self.class.as_deref().is_some_and(agrees)
            || self.stem.as_deref().is_some_and(agrees)
    }
}

/// Resolve every pin against `dirs` and `roots`, keeping one entry per pin in order. An entry
/// that does not resolve keeps its slot and draws its labelled glyph; each problem is one
/// warning.
pub(crate) fn resolve(
    pins: &[Pin],
    special: &BTreeMap<String, String>,
    dirs: &[PathBuf],
    roots: &icons::Roots,
) -> (Vec<Entry>, Vec<String>) {
    let mut entries = Vec::with_capacity(pins.len());
    let mut warnings = Vec::new();

    for pin in pins {
        let mut entry = Entry {
            id: pin.id.clone(),
            name: pin.id.clone(),
            class: None,
            desktop: None,
            stem: None,
            icon_name: None,
            exec: None,
            cmd: pin.cmd.clone(),
            pin_id: pin.id.clone(),
            pin_cmd: pin.cmd.clone(),
            pinned: true,
            icon: IconSource::Missing,
        };

        let Some((path, desktop)) = desktop::find(&pin.id, dirs) else {
            warnings.push(format!(
                "no .desktop entry for `{}`; drawing a labelled glyph",
                pin.id
            ));
            entries.push(entry);
            continue;
        };

        entry.stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::to_owned);
        entry.desktop = Some(path);
        entry.icon_name = desktop.icon.clone();
        entry.exec = desktop.exec;
        if let Some(name) = desktop.name {
            entry.name = name;
        }
        entry.class = desktop.class;

        // An id override wins over a class one, which wins over the entry's `Icon`, which wins over
        // the id used as an icon name. A missing id override does not hide a usable class one.
        let (special_names, candidates) = icon_candidates(
            &pin.id,
            entry.class.as_deref(),
            desktop.icon.as_deref(),
            special,
        );

        let mut chosen: Option<(&str, PathBuf)> = None;
        let mut tried: Vec<&str> = Vec::new();
        for candidate in &candidates {
            if tried.contains(candidate) {
                continue;
            }
            tried.push(candidate);
            if let Some(path) = icons::find(candidate, roots) {
                chosen = Some((*candidate, path));
                break;
            }
        }

        let icon = match chosen {
            Some((name, path)) => {
                if !special_names.contains(&name)
                    && let Some(special) = special_names.first()
                {
                    warnings.push(format!(
                        "the icon `{special}` for `{}` is not in the icon theme; using `{name}`",
                        pin.id
                    ));
                }
                IconSource::File(path)
            }
            None => {
                let last = candidates.last().copied().unwrap_or(&pin.id);
                warnings.push(format!(
                    "the icon `{last}` for `{}` is not in the icon theme; drawing a labelled glyph",
                    pin.id
                ));
                IconSource::Missing
            }
        };
        entry.icon = icon;

        entries.push(entry);
    }

    (entries, warnings)
}

/// [`resolve`] with the desktop directories and icon roots read from the environment.
pub(crate) fn resolve_env(
    pins: &[Pin],
    special: &BTreeMap<String, String>,
) -> (Vec<Entry>, Vec<String>) {
    let home = rune::dirs::home();
    let dirs = desktop::search_dirs(&|key: &str| std::env::var_os(key), home.as_deref());
    resolve(pins, special, &dirs, &icons::Roots::from_env())
}

/// The `specialIcon` names in order (the id, then the class), and the full icon candidate list
/// (the specials, the entry's `Icon`, then the id). The caller de-duplicates the candidates.
///
/// Both the pinned row's [`resolve`] and the running row's catalog build their icons from this one
/// list, so a `specialIcon` key picks the same file for a pin and for its window.
pub(crate) fn icon_candidates<'a>(
    id: &'a str,
    class: Option<&'a str>,
    icon: Option<&'a str>,
    special: &'a BTreeMap<String, String>,
) -> (Vec<&'a str>, Vec<&'a str>) {
    let special_names: Vec<&'a str> = [Some(id), class]
        .into_iter()
        .flatten()
        .filter_map(|key| special_for(special, &normalise(key)))
        .map(String::as_str)
        .collect();

    let mut candidates = special_names.clone();
    if let Some(icon) = icon {
        candidates.push(icon);
    }
    candidates.push(id);

    (special_names, candidates)
}

/// The `specialIcon` value whose key normalises to `key`.
fn special_for<'a>(special: &'a BTreeMap<String, String>, key: &str) -> Option<&'a String> {
    special
        .iter()
        .find(|(candidate, _)| normalise(candidate) == key)
        .map(|(_, value)| value)
}

/// Drop a trailing `.desktop` and lowercase, so the pin, the class and the AGS keys agree.
pub(crate) fn normalise(id: &str) -> String {
    let lower = id.to_ascii_lowercase();
    lower.strip_suffix(".desktop").unwrap_or(&lower).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("omn-dock-apps-{}-{name}-{n}", std::process::id()));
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

    fn desktop(dir: &Path, file: &str, name: &str, icon: &str) {
        put(
            &dir.join(format!("{file}.desktop")),
            &format!("[Desktop Entry]\nName={name}\nIcon={icon}\n"),
        );
    }

    fn icon(root: &Path, name: &str) -> PathBuf {
        let path = root.join(format!("icons/hicolor/scalable/apps/{name}.svg"));
        put(&path, "<svg/>");
        path
    }

    fn roots(data_home: &Path) -> icons::Roots {
        icons::Roots {
            data_home: Some(data_home.to_path_buf()),
            data_dirs: Vec::new(),
            home: None,
            config_home: None,
            gsettings_theme: None,
        }
    }

    fn pin(id: &str) -> Pin {
        Pin {
            id: id.to_owned(),
            cmd: None,
        }
    }

    fn entry_with(id: &str, class: Option<&str>, stem: Option<&str>) -> Entry {
        Entry {
            id: id.to_owned(),
            name: id.to_owned(),
            class: class.map(str::to_owned),
            desktop: None,
            stem: stem.map(str::to_owned),
            icon_name: None,
            exec: None,
            cmd: None,
            pin_id: id.to_owned(),
            pin_cmd: None,
            pinned: true,
            icon: IconSource::Missing,
        }
    }

    fn window(app_id: &str) -> crate::wm::Window {
        crate::wm::Window {
            id: "1".to_owned(),
            app_id: app_id.to_owned(),
            title: "Invented".to_owned(),
            focused: false,
            urgent: false,
            output: None,
        }
    }

    #[test]
    fn the_join_tries_the_id_the_class_and_the_file_stem_case_insensitively() {
        let entry = entry_with("LocalSend", Some("LOCALSEND_APP"), Some("LocalSend"));
        assert!(entry.matches(&window("localsend_app")));
        assert!(entry.matches(&window("LocalSend")));
        assert!(entry.matches(&window("LocalSend.desktop")));
        assert!(!entry.matches(&window("org.example.Other")));
    }

    #[test]
    fn a_blank_class_does_not_match_a_window_without_an_app_id() {
        // `StartupWMClass=` parses to an empty class and niri reports an empty `app_id` for a
        // window without one; both normalise to `""`, so the empty candidate must be absent.
        let entry = entry_with("LocalSend", Some(""), Some("LocalSend"));
        assert!(!entry.matches(&window("")), "a blank class is no candidate");
        assert!(
            !entry.matches(&window("org.example.Other")),
            "and it does not widen the join either"
        );
        // A class that names something still joins its own window.
        let entry = entry_with("LocalSend", Some("localsend_app"), Some("LocalSend"));
        assert!(entry.matches(&window("localsend_app")));
        assert!(!entry.matches(&window("")));
    }

    #[test]
    fn an_empty_app_id_matches_no_entry() {
        // Even an entry whose every candidate is blank cannot claim a window it cannot name.
        let blank = entry_with("", Some(""), Some(""));
        assert!(!blank.matches(&window("")));
        assert!(!entry_with("LocalSend", None, None).matches(&window("")));
    }

    #[test]
    fn resolve_keeps_the_pinned_order() {
        let home = scratch("order");
        let apps = home.join("applications");
        desktop(&apps, "org.example.one", "One", "one");
        desktop(&apps, "org.example.two", "Two", "two");
        desktop(&apps, "org.example.three", "Three", "three");
        let one = icon(&home, "one");
        let two = icon(&home, "two");
        let three = icon(&home, "three");

        let pins = [
            pin("org.example.one"),
            pin("org.example.two"),
            pin("org.example.three"),
        ];
        let (entries, warnings) = resolve(&pins, &BTreeMap::new(), &[apps], &roots(&home));
        assert!(warnings.is_empty(), "{warnings:?}");
        let ids: Vec<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
        assert_eq!(
            ids,
            ["org.example.one", "org.example.two", "org.example.three"]
        );
        let names: Vec<&str> = entries.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["One", "Two", "Three"]);
        assert_eq!(entries[0].icon, IconSource::File(one));
        assert_eq!(entries[1].icon, IconSource::File(two));
        assert_eq!(entries[2].icon, IconSource::File(three));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn a_missing_desktop_is_a_labelled_glyph() {
        let home = scratch("missing");
        let pins = [pin("org.example.gone")];
        let (entries, warnings) = resolve(
            &pins,
            &BTreeMap::new(),
            std::slice::from_ref(&home),
            &roots(&home),
        );
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, "org.example.gone");
        assert_eq!(entries[0].icon, IconSource::Missing);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("org.example.gone"), "{warnings:?}");
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn special_icon_beats_the_desktop_icon() {
        let home = scratch("special");
        let apps = home.join("applications");
        desktop(&apps, "org.example.one", "One", "theme-icon");
        icon(&home, "theme-icon");
        let special_icon = icon(&home, "special");

        let mut special = BTreeMap::new();
        special.insert("org.example.one".to_owned(), "special".to_owned());
        let (entries, warnings) =
            resolve(&[pin("org.example.one")], &special, &[apps], &roots(&home));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(entries[0].icon, IconSource::File(special_icon));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn special_icon_matches_the_class_and_ignores_case() {
        let home = scratch("class");
        let apps = home.join("applications");
        put(
            &apps.join("org.example.one.desktop"),
            "[Desktop Entry]\nName=One\nIcon=theme-icon\nStartupWMClass=Fixture-Class\n",
        );
        icon(&home, "theme-icon");
        let special_icon = icon(&home, "special");

        let mut special = BTreeMap::new();
        special.insert("FIXTURE-CLASS".to_owned(), "special".to_owned());
        let (entries, warnings) =
            resolve(&[pin("org.example.one")], &special, &[apps], &roots(&home));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(entries[0].icon, IconSource::File(special_icon));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn a_missing_id_override_falls_through_to_the_class_override() {
        let home = scratch("class-fallthrough");
        let apps = home.join("applications");
        put(
            &apps.join("org.example.one.desktop"),
            "[Desktop Entry]\nName=One\nIcon=theme-icon\nStartupWMClass=Fixture-Class\n",
        );
        icon(&home, "theme-icon");
        let special_icon = icon(&home, "special");

        let mut special = BTreeMap::new();
        special.insert("org.example.one".to_owned(), "absent".to_owned());
        special.insert("fixture-class".to_owned(), "special".to_owned());
        let (entries, warnings) =
            resolve(&[pin("org.example.one")], &special, &[apps], &roots(&home));
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(entries[0].icon, IconSource::File(special_icon));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn a_special_icon_without_a_file_warns_and_falls_back() {
        let home = scratch("fallback");
        let apps = home.join("applications");
        desktop(&apps, "org.example.one", "One", "theme-icon");
        let fallback = icon(&home, "theme-icon");

        let mut special = BTreeMap::new();
        special.insert("org.example.one".to_owned(), "absent".to_owned());
        let (entries, warnings) =
            resolve(&[pin("org.example.one")], &special, &[apps], &roots(&home));
        assert_eq!(entries[0].icon, IconSource::File(fallback));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("absent"), "{warnings:?}");
        assert!(warnings[0].contains("theme-icon"), "{warnings:?}");
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn the_fixture_set_cycles_eight_apps() {
        assert_eq!(fixtures::apps(30).len(), 30);
        assert_eq!(fixtures::apps(1)[0].name, "Fixture A");
        assert!(matches!(fixtures::apps(1)[0].icon, IconSource::Fixture(_)));
        assert_eq!(fixtures::apps(9)[8].name, "Fixture A");
    }
}
