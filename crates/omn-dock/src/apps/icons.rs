//! The icon-theme lookup: the theme chain, its roots and the size probes.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::fs;
use std::path::{Component, Path, PathBuf};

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
    /// The GSettings icon theme, consulted only when no `settings.ini` names one.
    pub(crate) gsettings_theme: Option<String>,
}

impl Roots {
    /// The roots from the process environment.
    pub(crate) fn from_env() -> Roots {
        let mut roots = roots_from(
            &|key: &str| std::env::var_os(key),
            rune::dirs::home().as_deref(),
        );
        if theme_name(roots.config_home.as_deref()).is_none() {
            roots.gsettings_theme = gsettings_theme();
        }
        roots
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
        gsettings_theme: None,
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

    // Some installers drop a loose icon straight under `icons/` instead of a theme folder; accept
    // it as a fallback before the pixmaps.
    for root in icon_roots(roots) {
        for extension in ["svg", "png"] {
            let path = root.join(format!("{name}.{extension}"));
            if path.is_file() {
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

/// The icon theme from GSettings/dconf (`org.gnome.desktop.interface icon-theme`), used only when
/// neither `settings.ini` names one. `Roots::from_env` calls this on the desktop scan thread,
/// never on the UI thread.
fn gsettings_theme() -> Option<String> {
    let output = std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "icon-theme"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8(output.stdout).ok()?;
    parse_gsettings_theme(&text)
}

/// A GVariant string as `gsettings get` prints it: a single-quoted, possibly escaped value.
fn parse_gsettings_theme(text: &str) -> Option<String> {
    let text = text.trim();
    let inner = text.strip_prefix('\'')?.strip_suffix('\'')?;
    if inner.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            out.push(chars.next()?);
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

/// The theme chain: the configured theme (`settings.ini` first, then GSettings), what it inherits
/// (transitively, visiting each theme once), then `hicolor`. At most eight themes are probed.
fn theme_chain(roots: &Roots) -> Vec<String> {
    let start = theme_name(roots.config_home.as_deref())
        .or_else(|| {
            roots
                .gsettings_theme
                .clone()
                .filter(|name| !name.is_empty())
        })
        .unwrap_or_else(|| "hicolor".to_owned());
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

/// One app icon directory and how it ranks.
struct ProbeDir {
    path: PathBuf,
    class: u8,
    size: u32,
}

/// The theme's app icon directories, in probe order.
///
/// When `index.theme` declares directories, those are used: scalable and symbolic first, then
/// rasters largest first, with flat `apps` last. This resolves themes such as Kora where the
/// style comes before the category (`apps/scalable`). A theme without a usable declaration falls
/// back to the freedesktop layout (`scalable/apps`, `NxN/apps`, `apps`).
fn probe_dirs(theme: &Path) -> Vec<PathBuf> {
    let declared = declared_app_dirs(theme);
    if declared.is_empty() {
        let mut dirs = vec![theme.join("scalable/apps")];
        for size in SIZES {
            dirs.push(theme.join(format!("{size}x{size}/apps")));
        }
        dirs.push(theme.join("apps"));
        return dirs;
    }

    let mut ranked: Vec<ProbeDir> = declared
        .into_iter()
        .map(|rel| ProbeDir {
            class: relative_style(&rel),
            size: relative_size(&rel),
            path: theme.join(&rel),
        })
        .collect();
    ranked.sort_by_key(|dir| (dir.class, Reverse(dir.size)));
    let mut dirs: Vec<PathBuf> = ranked.into_iter().map(|dir| dir.path).collect();
    let flat = theme.join("apps");
    if !dirs.contains(&flat) {
        dirs.push(flat);
    }
    dirs
}

/// The app directories declared by `index.theme` (`Directories` and `ScaledDirectories`).
fn declared_app_dirs(theme: &Path) -> Vec<PathBuf> {
    let Ok(text) = fs::read_to_string(theme.join("index.theme")) else {
        return Vec::new();
    };
    let mut rels: Vec<PathBuf> = Vec::new();
    for key in ["Directories", "ScaledDirectories"] {
        let Some(value) = ini_value(&text, "Icon Theme", key) else {
            continue;
        };
        for rel in value
            .split(',')
            .map(str::trim)
            .filter(|rel| !rel.is_empty())
        {
            let rel = Path::new(rel);
            if rel.is_absolute()
                || rel.components().any(|c| {
                    matches!(
                        c,
                        Component::ParentDir | Component::RootDir | Component::Prefix(_)
                    )
                })
                || !rel
                    .components()
                    .any(|c| c.as_os_str().to_str() == Some("apps"))
            {
                continue;
            }
            let rel = rel.to_path_buf();
            if !rels.contains(&rel) {
                rels.push(rel);
            }
        }
    }
    rels
}

/// `0` for scalable, `1` for symbolic, `2` for a raster directory.
fn relative_style(rel: &Path) -> u8 {
    for component in rel.components() {
        let Some(text) = component.as_os_str().to_str() else {
            continue;
        };
        let base = text.split('@').next().unwrap_or(text);
        if base == "scalable" {
            return 0;
        }
        if base == "symbolic" {
            return 1;
        }
    }
    2
}

/// The largest nominal size named by the directory components (`48x48`, `48x48@2`, `64`).
fn relative_size(rel: &Path) -> u32 {
    rel.components()
        .filter_map(|component| component.as_os_str().to_str())
        .filter_map(component_size)
        .max()
        .unwrap_or(0)
}

fn component_size(component: &str) -> Option<u32> {
    let (base, scale) = match component.split_once('@') {
        Some((base, factor)) => (base, factor.parse::<u32>().ok()?),
        None => (component, 1),
    };
    let size = match base.split_once('x') {
        Some((width, height)) if width == height => width.parse::<u32>().ok()?,
        Some(_) => return None,
        None => base.parse::<u32>().ok()?,
    };
    size.checked_mul(scale)
}

/// One theme's icon, in its declared directory order, or the freedesktop fallback order.
fn probe(theme: &Path, name: &str) -> Option<PathBuf> {
    for dir in probe_dirs(theme) {
        for extension in ["svg", "png"] {
            let path = dir.join(format!("{name}.{extension}"));
            if path.is_file() {
                return Some(path);
            }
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
            gsettings_theme: None,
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
            gsettings_theme: None,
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
    fn a_flat_icon_in_an_icon_root_is_the_fallback_before_pixmaps() {
        let home = scratch("flat");
        let flat = home.join("icons/flat-app.png");
        put(&flat, b"png");
        assert_eq!(
            find("flat-app", &roots(Some(home.clone()), Vec::new())),
            Some(flat)
        );
        let themed = icon(&home.join("icons"), "hicolor", "scalable/apps", "target.svg");
        put(&home.join("icons/target.png"), b"png");
        assert_eq!(
            find("target", &roots(Some(home.clone()), Vec::new())),
            Some(themed),
            "a themed icon still beats a flat root icon"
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
    fn an_index_theme_can_put_the_style_before_the_category() {
        let home = scratch("index-layout");
        let icons = home.join("icons");
        put(
            &icons.join("fixture-kora/index.theme"),
            "[Icon Theme]\nDirectories=actions/16,apps/scalable,apps/symbolic\n",
        );
        let expected = icon(&icons, "fixture-kora", "apps/scalable", "target.svg");

        let config = scratch("index-layout-config");
        theme_file(&config, "gtk-4.0", "fixture-kora");
        let roots = Roots {
            data_home: Some(home.clone()),
            data_dirs: Vec::new(),
            home: None,
            config_home: Some(config),
            gsettings_theme: None,
        };
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn gsettings_theme_is_used_when_settings_ini_is_missing() {
        let home = scratch("gsettings");
        let icons = home.join("icons");
        put(
            &icons.join("fixture-kora/index.theme"),
            "[Icon Theme]\nDirectories=apps/scalable\n",
        );
        let expected = icon(&icons, "fixture-kora", "apps/scalable", "target.svg");
        let roots = Roots {
            data_home: Some(home.clone()),
            data_dirs: Vec::new(),
            home: None,
            config_home: None,
            gsettings_theme: Some("fixture-kora".to_owned()),
        };
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn gtk_settings_ini_takes_priority_over_gsettings() {
        let home = scratch("settings-priority");
        let icons = home.join("icons");
        let expected = icon(&icons, "fixture-classic", "scalable/apps", "target.svg");
        icon(&icons, "fixture-kora", "apps/scalable", "target.svg");

        let config = scratch("settings-priority-config");
        theme_file(&config, "gtk-4.0", "fixture-classic");
        let roots = Roots {
            data_home: Some(home.clone()),
            data_dirs: Vec::new(),
            home: None,
            config_home: Some(config),
            gsettings_theme: Some("fixture-kora".to_owned()),
        };
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
    }

    #[test]
    fn gsettings_output_is_read_as_a_quoted_string() {
        assert_eq!(parse_gsettings_theme("'kora'\n"), Some("kora".to_owned()));
        assert_eq!(
            parse_gsettings_theme(" 'Papirus-Dark' "),
            Some("Papirus-Dark".to_owned())
        );
        assert_eq!(parse_gsettings_theme("''\n"), None);
        assert_eq!(parse_gsettings_theme("kora\n"), None);
        assert_eq!(parse_gsettings_theme(""), None);
    }

    #[test]
    fn declared_rasters_are_probed_largest_first() {
        let home = scratch("declared-raster");
        let icons = home.join("icons");
        put(
            &icons.join("fixture-raster/index.theme"),
            "[Icon Theme]\nDirectories=72x72/apps,48x48/apps,scalable/apps\n",
        );
        icon(&icons, "fixture-raster", "48x48/apps", "target.png");
        let expected = icon(&icons, "fixture-raster", "72x72/apps", "target.png");

        let config = scratch("declared-raster-config");
        theme_file(&config, "gtk-4.0", "fixture-raster");
        let roots = Roots {
            data_home: Some(home.clone()),
            data_dirs: Vec::new(),
            home: None,
            config_home: Some(config),
            gsettings_theme: None,
        };
        assert_eq!(find("target", &roots), Some(expected));
        drop(fs::remove_dir_all(home));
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
            gsettings_theme: None,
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
