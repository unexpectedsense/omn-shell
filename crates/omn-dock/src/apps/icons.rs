//! The icon-theme lookup: the theme chain, its roots and the size probes.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// The raster sizes probed, largest first, so a theme without a scalable icon still lands on the
/// sharpest one it ships.
const SIZES: [u32; 10] = [512, 256, 128, 96, 64, 48, 32, 24, 22, 16];

/// The folders the icon lookup starts from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Roots {
    pub(crate) data_home: Option<PathBuf>,
    pub(crate) data_dirs: Vec<PathBuf>,
    pub(crate) home: Option<PathBuf>,
    pub(crate) config_home: Option<PathBuf>,
}

impl Roots {
    /// The roots from the process environment.
    pub(crate) fn from_env() -> Roots {
        roots_from(
            &|key: &str| std::env::var_os(key),
            rune::dirs::home().as_deref(),
        )
    }
}

/// [`Roots`] with the environment looked up through `var` and the home folder passed in, so the
/// order can be tested without touching the real environment.
pub(crate) fn roots_from(var: &dyn Fn(&str) -> Option<OsString>, home: Option<&Path>) -> Roots {
    let absolute = |name: &str| match var(name) {
        Some(value) if Path::new(&value).is_absolute() => Some(PathBuf::from(value)),
        _ => None,
    };

    Roots {
        data_home: absolute("XDG_DATA_HOME").or_else(|| home.map(|home| home.join(".local/share"))),
        data_dirs: match var("XDG_DATA_DIRS") {
            Some(value) => std::env::split_paths(&value)
                .filter(|dir| dir.is_absolute())
                .collect(),
            None => vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share"),
            ],
        },
        home: home.map(Path::to_path_buf),
        config_home: absolute("XDG_CONFIG_HOME").or_else(|| home.map(|home| home.join(".config"))),
    }
}

/// The GTK icon theme, from `gtk-4.0/settings.ini` and then `gtk-3.0/settings.ini`.
pub(crate) fn theme_name(config_home: Option<&Path>) -> Option<String> {
    let config_home = config_home?;
    for version in ["gtk-4.0", "gtk-3.0"] {
        let path = config_home.join(version).join("settings.ini");
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        if let Some(name) = ini_value(&text, "Settings", "gtk-icon-theme-name")
            && !name.is_empty()
        {
            return Some(name);
        }
    }
    None
}

/// The icon file `name` names, or `None`.
///
/// The theme chain starts at the GTK theme (else `hicolor`) and follows `Inherits`, then always
/// ends at `hicolor`. Each theme is probed in every icon root before its parent: `scalable`
/// first, then the raster sizes largest first, then a flat `apps/`; `pixmaps/` is the last
/// fallback. A name with a path separator is never a file name.
pub(crate) fn find(name: &str, roots: &Roots) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.contains('\\') {
        return None;
    }

    for theme in theme_chain(roots) {
        for root in icon_roots(roots) {
            if let Some(path) = probe(&root.join(&theme), name) {
                return Some(path);
            }
        }
    }

    for root in pixmap_roots(roots) {
        for extension in ["svg", "png"] {
            let path = root.join(format!("{name}.{extension}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }

    None
}

/// The icon folders in XDG order.
fn icon_roots(roots: &Roots) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(data_home) = &roots.data_home {
        dirs.push(data_home.join("icons"));
    }
    if let Some(home) = &roots.home {
        dirs.push(home.join(".icons"));
    }
    for dir in &roots.data_dirs {
        dirs.push(dir.join("icons"));
    }
    dirs
}

/// The `pixmaps` folders: the data home and the data directories, not `~/.icons`.
fn pixmap_roots(roots: &Roots) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(data_home) = &roots.data_home {
        dirs.push(data_home.join("pixmaps"));
    }
    for dir in &roots.data_dirs {
        dirs.push(dir.join("pixmaps"));
    }
    dirs
}

/// The theme chain: the configured theme, what it inherits (transitively, visiting each theme
/// once), then `hicolor`. At most eight themes are probed.
fn theme_chain(roots: &Roots) -> Vec<String> {
    let start = theme_name(roots.config_home.as_deref()).unwrap_or_else(|| "hicolor".to_owned());
    let mut chain: Vec<String> = Vec::new();
    let mut queue = std::collections::VecDeque::from([start]);

    while let Some(theme) = queue.pop_front() {
        if chain.len() >= 8 {
            break;
        }
        if chain.contains(&theme) {
            continue;
        }
        for parent in inherits(&theme, roots) {
            if !chain.contains(&parent) && !queue.contains(&parent) {
                queue.push_back(parent);
            }
        }
        chain.push(theme);
    }

    if !chain.iter().any(|theme| theme == "hicolor") {
        if chain.len() >= 8 {
            chain.pop();
        }
        chain.push("hicolor".to_owned());
    }

    chain
}

/// The `Inherits=` names of `theme`, from the first root that has its `index.theme`.
fn inherits(theme: &str, roots: &Roots) -> Vec<String> {
    for root in icon_roots(roots) {
        let path = root.join(theme).join("index.theme");
        let Ok(text) = fs::read_to_string(path) else {
            continue;
        };
        let Some(value) = ini_value(&text, "Icon Theme", "Inherits") else {
            continue;
        };
        return value
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_owned)
            .collect();
    }
    Vec::new()
}

/// One theme's icon, in the probe order: scalable, the raster sizes, the flat folder.
fn probe(theme: &Path, name: &str) -> Option<PathBuf> {
    let path = theme.join("scalable/apps").join(format!("{name}.svg"));
    if path.is_file() {
        return Some(path);
    }

    for size in SIZES {
        let dir = theme.join(format!("{size}x{size}/apps"));
        for extension in ["svg", "png"] {
            let path = dir.join(format!("{name}.{extension}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }

    let dir = theme.join("apps");
    for extension in ["svg", "png"] {
        let path = dir.join(format!("{name}.{extension}"));
        if path.is_file() {
            return Some(path);
        }
    }

    None
}

/// One `key=value` from `[group]` in an INI file.
fn ini_value(text: &str, group: &str, key: &str) -> Option<String> {
    let header = format!("[{group}]");
    let mut in_group = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_group = line == header;
            continue;
        }
        if !in_group {
            continue;
        }
        let Some((candidate, value)) = line.split_once('=') else {
            continue;
        };
        if candidate.trim() == key {
            return Some(value.trim().to_owned());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("omn-dock-icons-{}-{name}-{n}", std::process::id()));
        drop(fs::remove_dir_all(&path));
        fs::create_dir_all(&path).expect("a temp directory");
        path
    }

    fn put(path: &Path, bytes: impl AsRef<[u8]>) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("the parent directory");
        }
        fs::write(path, bytes).expect("the fixture file");
    }

    fn icon(root: &Path, theme: &str, dir: &str, name: &str) -> PathBuf {
        let path = root.join(theme).join(dir).join(name);
        put(&path, b"<svg/>");
        path
    }

    fn theme_file(config_home: &Path, version: &str, theme: &str) {
        put(
            &config_home.join(version).join("settings.ini"),
            format!("[Settings]\ngtk-icon-theme-name={theme}\n"),
        );
    }

    fn roots(data_home: Option<PathBuf>, data_dirs: Vec<PathBuf>) -> Roots {
        Roots {
            data_home,
            data_dirs,
            home: None,
            config_home: None,
        }
    }

    #[test]
    fn the_theme_chain_follows_inherits_and_stops_on_a_cycle() {
        let home = scratch("chain");
        let icons = home.join("icons");
        put(
            &icons.join("fixture-a/index.theme"),
            "[Icon Theme]\nInherits=fixture-b\n",
        );
        put(
            &icons.join("fixture-b/index.theme"),
            "[Icon Theme]\nInherits=fixture-a\n",
        );
        let expected = icon(&icons, "hicolor", "scalable/apps", "target.svg");

        let config = scratch("chain-config");
        theme_file(&config, "gtk-4.0", "fixture-a");

        let roots = Roots {
            data_home: Some(home.clone()),
            data_dirs: Vec::new(),
            home: None,
            config_home: Some(config),
        };
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn scalable_wins_over_a_raster_size() {
        let home = scratch("scalable");
        let icons = home.join("icons");
        let expected = icon(&icons, "hicolor", "scalable/apps", "target.svg");
        icon(&icons, "hicolor", "48x48/apps", "target.png");
        assert_eq!(
            find("target", &roots(Some(home.clone()), Vec::new())),
            Some(expected)
        );
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn the_largest_raster_size_wins() {
        let home = scratch("raster");
        let icons = home.join("icons");
        icon(&icons, "hicolor", "48x48/apps", "target.png");
        let expected = icon(&icons, "hicolor", "256x256/apps", "target.png");
        assert_eq!(
            find("target", &roots(Some(home.clone()), Vec::new())),
            Some(expected)
        );
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn pixmaps_are_the_last_fallback() {
        let home = scratch("pixmaps");
        let expected = home.join("pixmaps/target.png");
        put(&expected, b"png");
        assert_eq!(
            find("target", &roots(Some(home.clone()), Vec::new())),
            Some(expected)
        );
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn a_missing_icon_is_none() {
        let home = scratch("missing");
        assert_eq!(find("target", &roots(Some(home.clone()), Vec::new())), None);
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn roots_follow_xdg_order() {
        let home = scratch("order-home");
        let system = scratch("order-system");
        let expected = icon(
            &home.join("icons"),
            "hicolor",
            "scalable/apps",
            "target.svg",
        );
        icon(
            &system.join("icons"),
            "hicolor",
            "scalable/apps",
            "target.svg",
        );
        let roots = roots(Some(home.clone()), vec![system.clone()]);
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
        drop(fs::remove_dir_all(system));
    }

    #[test]
    fn gtk_settings_pick_the_theme() {
        let config = scratch("settings");
        assert_eq!(theme_name(Some(&config)), None);
        theme_file(&config, "gtk-3.0", "Adwaita");
        assert_eq!(theme_name(Some(&config)), Some("Adwaita".to_owned()));
        theme_file(&config, "gtk-4.0", "Papirus");
        assert_eq!(theme_name(Some(&config)), Some("Papirus".to_owned()));
        assert_eq!(theme_name(None), None);
        drop(fs::remove_dir_all(config));
    }

    #[test]
    fn a_name_with_a_slash_is_not_a_path() {
        let home = scratch("slash");
        put(&home.join("etc/passwd"), b"not an icon");
        assert_eq!(
            find("/etc/passwd", &roots(Some(home.clone()), Vec::new())),
            None
        );
        assert_eq!(
            find("..\\target", &roots(Some(home.clone()), Vec::new())),
            None
        );
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn a_broken_index_theme_does_not_stop_the_search() {
        let home = scratch("broken");
        let icons = home.join("icons");
        put(&icons.join("fixture-a/index.theme"), [0xff, 0xfe, 0x00]);
        let expected = icon(&icons, "hicolor", "scalable/apps", "target.svg");

        let config = scratch("broken-config");
        theme_file(&config, "gtk-4.0", "fixture-a");

        let roots = Roots {
            data_home: Some(home.clone()),
            data_dirs: Vec::new(),
            home: None,
            config_home: Some(config),
        };
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn roots_from_uses_the_environment_and_the_home_fallbacks() {
        let var = |name: &str| match name {
            "XDG_DATA_HOME" => Some(OsString::from("/data")),
            "XDG_DATA_DIRS" => Some(OsString::from("/one:/two:relative")),
            "XDG_CONFIG_HOME" => Some(OsString::from("/config")),
            _ => None,
        };
        let r = roots_from(&var, Some(Path::new("/home/person")));
        assert_eq!(r.data_home, Some(PathBuf::from("/data")));
        assert_eq!(
            r.data_dirs,
            vec![PathBuf::from("/one"), PathBuf::from("/two")]
        );
        assert_eq!(r.home, Some(PathBuf::from("/home/person")));
        assert_eq!(r.config_home, Some(PathBuf::from("/config")));

        let empty = |_: &str| None;
        let r = roots_from(&empty, Some(Path::new("/home/person")));
        assert_eq!(
            r.data_home,
            Some(PathBuf::from("/home/person/.local/share"))
        );
        assert_eq!(
            r.data_dirs,
            vec![
                PathBuf::from("/usr/local/share"),
                PathBuf::from("/usr/share")
            ]
        );
        assert_eq!(r.config_home, Some(PathBuf::from("/home/person/.config")));
    }
}
