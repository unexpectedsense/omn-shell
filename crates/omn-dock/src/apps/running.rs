//! The unpinned apps the compositor reports, resolved once per app id.
//!
//! A window list arrives on the stream thread, so nothing here prints, warns or waits: [`running`]
//! walks the list, joins each window against the pins and reads only a cached resolution.
//! [`Catalog`] keeps one `.desktop` scan per app id and caps itself at [`CAP`] ids, so a session
//! that opens many short-lived apps cannot grow the dock's memory.

// `runtime/row.rs` calls `running` on every push; the module-wide `allow` below stays for the
// helpers only the tests use, like `Catalog::len`.
#![allow(dead_code)]

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::PathBuf;

use crate::apps::{Entry, IconSource, desktop, icon_candidates, icons, launch, normalise};
use crate::wm::Window;

/// The most app ids the catalog remembers. Past it the whole map is cleared rather than a slot
/// evicted: the next window of a still-running app costs one scan, and the bound is hard.
const CAP: usize = 64;

/// One window's app id, resolved from its `.desktop` entry and the icon theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Resolved {
    name: String,
    class: Option<String>,
    desktop: Option<PathBuf>,
    stem: Option<String>,
    icon_name: Option<String>,
    exec: Option<String>,
    icon: IconSource,
}

/// The bounded cache of resolutions, owned by the runtime's row hub and never read on the UI
/// thread.
pub(crate) struct Catalog {
    /// The `applications` directories, in XDG order.
    dirs: Vec<PathBuf>,
    /// The icon roots the resolutions draw from.
    roots: icons::Roots,
    /// One slot per normalised app id: the resolution, or `None` when no `.desktop` matched. A
    /// miss is cached too, so an id that is not installed is not scanned on every focus change.
    entries: HashMap<String, Option<Resolved>>,
    /// The insertion order of `entries`, for an eviction policy that picks the oldest; [`clear`]
    /// drops both so the map and the order never disagree about what is cached.
    order: VecDeque<String>,
}

impl Catalog {
    /// An empty catalog over `dirs` and `roots`.
    pub(crate) fn new(dirs: Vec<PathBuf>, roots: icons::Roots) -> Catalog {
        Catalog {
            dirs,
            roots,
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    /// A catalog over the desktop directories and icon roots read from the environment.
    pub(crate) fn from_env() -> Catalog {
        let home = rune::dirs::home();
        let dirs = desktop::search_dirs(&|key: &str| std::env::var_os(key), home.as_deref());
        Catalog::new(dirs, icons::Roots::from_env())
    }

    /// The number of cached app ids, hits and misses alike.
    pub(crate) fn len(&self) -> usize {
        self.entries.len()
    }

    /// Drop every cached id.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    /// The resolution for `app_id`, scanning the `.desktop` directories only the first time that
    /// id is seen. A miss returns `None` and is cached like a hit.
    pub(crate) fn resolve(
        &mut self,
        app_id: &str,
        special: &BTreeMap<String, String>,
    ) -> Option<Resolved> {
        let key = normalise(app_id);
        if let Some(cached) = self.entries.get(&key) {
            return cached.clone();
        }

        let resolved = self.load(app_id, special);
        if self.entries.len() >= CAP {
            self.clear();
        }
        self.order.push_back(key.clone());
        self.entries.insert(key, resolved.clone());
        resolved
    }

    /// Read `app_id`'s `.desktop` entry and pick its icon, warning about nothing: a missing
    /// `.desktop` or icon is the running row's drawn glyph, not a line on a window event.
    fn load(&self, app_id: &str, special: &BTreeMap<String, String>) -> Option<Resolved> {
        let (path, desktop) = desktop::find(app_id, &self.dirs)?;
        let stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .map(str::to_owned);

        // The same candidate list the pinned row uses: a `specialIcon` key picks one file for a
        // pin and for the window that joins it.
        let (_, candidates) = icon_candidates(
            app_id,
            desktop.class.as_deref(),
            desktop.icon.as_deref(),
            special,
        );

        let mut icon = IconSource::Missing;
        let mut tried: Vec<&str> = Vec::new();
        for candidate in &candidates {
            if tried.contains(candidate) {
                continue;
            }
            tried.push(candidate);
            if let Some(path) = icons::find(candidate, &self.roots) {
                icon = IconSource::File(path);
                break;
            }
        }

        Some(Resolved {
            name: desktop.name.unwrap_or_else(|| app_id.to_owned()),
            class: desktop.class,
            desktop: Some(path),
            stem,
            icon_name: desktop.icon,
            exec: desktop.exec,
            icon,
        })
    }
}

/// The entries after the pins: one per open app, in the window list's order.
///
/// A window whose app id is empty takes no slot: it has no name to draw, no class to join and no
/// id to pin. A window that any pinned entry claims is skipped through [`Entry::matches`], not by
/// comparing ids, so a pin under its `LocalSend` id still owns a `localsend_app` window.
pub(crate) fn running(
    catalog: &mut Catalog,
    pinned: &[Entry],
    windows: &[Window],
    special: &BTreeMap<String, String>,
) -> Vec<Entry> {
    let mut entries = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for window in windows {
        let app_id = normalise(&window.app_id);
        if app_id.is_empty() || seen.contains(&app_id) {
            continue;
        }
        // The settings window belongs to the synthetic cog icon, never to the dynamic app row.
        if launch::is_settings_window(window) {
            continue;
        }
        if pinned.iter().any(|entry| entry.matches(window)) {
            continue;
        }
        seen.push(app_id);

        entries.push(match catalog.resolve(&window.app_id, special) {
            Some(resolved) => resolved_entry(window, resolved),
            None => fallback_entry(window),
        });
    }

    entries
}

/// A running entry built from the `.desktop` resolution. The file and its stem are kept so the
/// join and a launch need no second read; `pin_cmd` stays `None` because a pin writes the stem
/// and resolves the file again on the next read.
fn resolved_entry(window: &Window, resolved: Resolved) -> Entry {
    let pin_id = resolved
        .stem
        .clone()
        .unwrap_or_else(|| window.app_id.clone());
    Entry {
        id: window.app_id.clone(),
        name: resolved.name,
        class: resolved.class,
        desktop: resolved.desktop,
        stem: resolved.stem,
        icon_name: resolved.icon_name,
        exec: resolved.exec,
        cmd: None,
        pin_id,
        pin_cmd: None,
        pinned: false,
        icon: resolved.icon,
    }
}

/// A window that no `.desktop` entry describes: it names itself and pins its app id as its own
/// command, so a press can still try `sh -c <app id>`.
fn fallback_entry(window: &Window) -> Entry {
    Entry {
        id: window.app_id.clone(),
        name: window.app_id.clone(),
        class: None,
        desktop: None,
        stem: None,
        icon_name: None,
        exec: None,
        cmd: None,
        pin_id: window.app_id.clone(),
        pin_cmd: Some(window.app_id.clone()),
        pinned: false,
        icon: IconSource::Missing,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps::{Entry, IconSource};
    use std::fs;
    use std::path::Path;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "omn-dock-running-{}-{name}-{n}",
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

    /// The scratch `applications` directory: one app that names its window class, one that does not.
    fn dirs() -> Vec<PathBuf> {
        let apps = scratch("apps").join("applications");
        put(
            &apps.join("localsend_app.desktop"),
            "[Desktop Entry]\nName=LocalSend\nIcon=localsend\nExec=localsend %U\nStartupWMClass=localsend_app\n",
        );
        put(
            &apps.join("other.desktop"),
            "[Desktop Entry]\nName=Other\nIcon=other\nExec=other\n",
        );
        vec![apps]
    }

    /// An icon theme holding exactly `names`.
    fn roots_with(names: &[&str]) -> icons::Roots {
        let data_home = scratch("icons");
        for name in names {
            put(
                &data_home.join(format!("icons/hicolor/scalable/apps/{name}.svg")),
                "<svg/>",
            );
        }
        icons::Roots {
            data_home: Some(data_home),
            data_dirs: Vec::new(),
            home: None,
            config_home: None,
            gsettings_theme: None,
        }
    }

    fn roots() -> icons::Roots {
        roots_with(&[])
    }

    fn pinned_local_send() -> Entry {
        Entry {
            id: "LocalSend".to_owned(),
            name: "LocalSend".to_owned(),
            class: Some("localsend_app".to_owned()),
            desktop: None,
            stem: Some("LocalSend".to_owned()),
            icon_name: Some("localsend".to_owned()),
            exec: Some("localsend %U".to_owned()),
            cmd: None,
            pin_id: "LocalSend".to_owned(),
            pin_cmd: None,
            pinned: true,
            icon: IconSource::Missing,
        }
    }

    fn window(id: &str, app_id: &str) -> Window {
        Window {
            id: id.to_owned(),
            app_id: app_id.to_owned(),
            title: "Invented".to_owned(),
            focused: false,
            urgent: false,
            output: None,
        }
    }

    #[test]
    fn a_pinned_window_is_skipped_by_the_join_not_by_its_id() {
        let mut catalog = Catalog::new(dirs(), roots());
        let pinned = [pinned_local_send()]; // id LocalSend, class localsend_app, stem LocalSend
        let row = running(
            &mut catalog,
            &pinned,
            &[window("1", "localsend_app")],
            &BTreeMap::new(),
        );
        assert!(row.is_empty(), "the LocalSend pin owns this window");
    }

    #[test]
    fn running_apps_keep_window_order_and_appear_once() {
        let mut catalog = Catalog::new(dirs(), roots());
        let windows = [
            window("1", "other"),
            window("2", "localsend_app"),
            window("3", "other"),
        ];
        let row = running(&mut catalog, &[], &windows, &BTreeMap::new());
        let ids: Vec<&str> = row.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["other", "localsend_app"]);
        assert_eq!(row[1].name, "LocalSend");
        assert_eq!(row[1].pin_id, "localsend_app");
        assert_eq!(row[1].pin_cmd, None);
        assert!(!row[1].pinned);
    }

    #[test]
    fn an_app_without_a_desktop_pins_itself_with_its_id_as_the_command() {
        let mut catalog = Catalog::new(dirs(), roots());
        let row = running(
            &mut catalog,
            &[],
            &[window("1", "org.example.Gone")],
            &BTreeMap::new(),
        );
        assert_eq!(row[0].name, "org.example.Gone");
        assert_eq!(row[0].icon, IconSource::Missing);
        assert_eq!(row[0].pin_id, "org.example.Gone");
        assert_eq!(row[0].pin_cmd.as_deref(), Some("org.example.Gone"));
    }

    #[test]
    fn the_catalog_is_bounded_at_sixty_four_ids() {
        let mut catalog = Catalog::new(dirs(), roots());
        for i in 0..64 {
            catalog.resolve(&format!("fixture-{i}"), &BTreeMap::new());
        }
        assert_eq!(catalog.len(), 64);
        catalog.resolve("fixture-64", &BTreeMap::new());
        assert_eq!(catalog.len(), 1, "the sixty-fifth id clears the map");
    }

    #[test]
    fn a_window_without_an_app_id_has_no_row_slot() {
        let mut catalog = Catalog::new(dirs(), roots());
        let row = running(&mut catalog, &[], &[window("1", "")], &BTreeMap::new());
        assert!(
            row.is_empty(),
            "an unnamed window cannot be joined or pinned"
        );
    }


    #[test]
    fn the_settings_window_never_becomes_a_dynamic_app_entry() {
        let mut catalog = Catalog::new(dirs(), roots());
        let row = running(
            &mut catalog,
            &[],
            &[
                window("1", "omn-settings"),
                window("2", "other"),
                window("3", "OMN-SETTINGS.desktop"),
            ],
            &BTreeMap::new(),
        );
        let ids: Vec<&str> = row.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["other"], "the settings window belongs to the cog");
    }

    #[test]
    fn a_cached_resolution_is_not_scanned_again() {
        let apps = dirs();
        let mut catalog = Catalog::new(apps.clone(), roots());
        assert!(catalog.resolve("other", &BTreeMap::new()).is_some());
        fs::remove_file(apps[0].join("other.desktop")).expect("the fixture removal");
        assert!(
            catalog.resolve("other", &BTreeMap::new()).is_some(),
            "the cache answers, not the disk"
        );
    }

    #[test]
    fn a_running_icon_follows_the_shared_candidate_order() {
        let roots = roots_with(&["special", "localsend"]);
        let expected = icons::find("special", &roots).expect("the special icon");
        let mut catalog = Catalog::new(dirs(), roots);
        let mut special = BTreeMap::new();
        special.insert("localsend_app".to_owned(), "special".to_owned());
        let row = running(&mut catalog, &[], &[window("1", "localsend_app")], &special);
        assert_eq!(row[0].icon, IconSource::File(expected));
    }
}
