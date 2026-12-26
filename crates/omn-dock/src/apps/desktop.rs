//! The `.desktop` entries a pinned app id names.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

/// The fields of one application's `.desktop` entry that the dock reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Desktop {
    pub(crate) name: Option<String>,
    pub(crate) icon: Option<String>,
    pub(crate) exec: Option<String>,
    pub(crate) class: Option<String>,
    pub(crate) no_display: bool,
}

/// Parse a `.desktop` file, keeping only the `[Desktop Entry]` group.
///
/// Localised keys (`Name[es]`) are different keys, so they never override the plain one. A
/// missing or invalid `NoDisplay` reads as `false`.
pub(crate) fn parse(text: &str) -> Desktop {
    let mut desktop = Desktop::default();
    let mut in_entry = false;
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let value = value.trim();
        match key.trim() {
            "Name" => desktop.name = Some(value.to_owned()),
            "Icon" => desktop.icon = Some(value.to_owned()),
            "Exec" => desktop.exec = Some(value.to_owned()),
            "StartupWMClass" => desktop.class = Some(value.to_owned()),
            "NoDisplay" => desktop.no_display = value.eq_ignore_ascii_case("true"),
            _ => {}
        }
    }
    desktop
}

/// The `applications` directories to search, in XDG order: the user's data home first, then each
/// data directory. Relative and empty entries are skipped, and repeats collapse.
pub(crate) fn search_dirs(
    var: &dyn Fn(&str) -> Option<OsString>,
    home: Option<&Path>,
) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    let mut push = |dir: PathBuf| {
        if !dirs.contains(&dir) {
            dirs.push(dir);
        }
    };

    match var("XDG_DATA_HOME") {
        Some(value) if Path::new(&value).is_absolute() => {
            push(Path::new(&value).join("applications"));
        }
        _ => {
            if let Some(home) = home {
                push(home.join(".local/share/applications"));
            }
        }
    }

    match var("XDG_DATA_DIRS") {
        Some(value) => {
            for dir in std::env::split_paths(&value) {
                if dir.is_absolute() {
                    push(dir.join("applications"));
                }
            }
        }
        None => {
            for dir in ["/usr/local/share", "/usr/share"] {
                push(PathBuf::from(dir).join("applications"));
            }
        }
    }

    dirs
}

/// Find the `.desktop` entry `id` names.
///
/// The id matches the file stem case-insensitively, with or without the `.desktop` suffix; the
/// first directory wins. When no file name matches, the entry whose `Name` matches is returned,
/// and only then the entry whose `StartupWMClass` matches. Directories, non-UTF-8 files and files
/// that are not `.desktop` entries are skipped.
pub(crate) fn find(id: &str, dirs: &[PathBuf]) -> Option<(PathBuf, Desktop)> {
    let lower = id.to_ascii_lowercase();
    let needle = lower.strip_suffix(".desktop").unwrap_or(&lower);
    // Some installers name the desktop entry `<app>.desktop.desktop` while the window reports
    // `<app>.desktop`; match both the bare stem and the full id so that entry is still found.
    let needles = if needle == lower {
        vec![needle]
    } else {
        vec![needle, lower.as_str()]
    };
    let matches = |candidate: &str| needles.iter().any(|n| candidate.eq_ignore_ascii_case(n));

    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Some((stem, _)) = desktop_name(&path) else {
                continue;
            };
            if !matches(stem) {
                continue;
            }
            if let Some(desktop) = read(&path) {
                return Some((path, desktop));
            }
        }
    }

    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if desktop_name(&path).is_none() {
                continue;
            }
            let Some(desktop) = read(&path) else {
                continue;
            };
            if desktop.name.as_deref().is_some_and(matches) {
                return Some((path, desktop));
            }
        }
    }

    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if desktop_name(&path).is_none() {
                continue;
            }
            let Some(desktop) = read(&path) else {
                continue;
            };
            if desktop.class.as_deref().is_some_and(matches) {
                return Some((path, desktop));
            }
        }
    }

    None
}

/// The file stem and extension of a regular `.desktop` file, or `None` for anything else.
fn desktop_name(path: &Path) -> Option<(&str, &str)> {
    if !path.is_file() {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let path = Path::new(name);
    let extension = path.extension()?.to_str()?;
    if !extension.eq_ignore_ascii_case("desktop") {
        return None;
    }
    Some((path.file_stem()?.to_str()?, extension))
}

/// Read and parse an entry, or `None` when the file is not UTF-8.
fn read(path: &Path) -> Option<Desktop> {
    fs::read_to_string(path).ok().map(|text| parse(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "omn-dock-desktop-{}-{name}-{n}",
            std::process::id()
        ));
        drop(fs::remove_dir_all(&path));
        fs::create_dir_all(&path).expect("a temp directory");
        path
    }

    fn write(path: &Path, name: &str, text: &str) -> PathBuf {
        let file = path.join(name);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).expect("the parent directory");
        }
        fs::write(&file, text).expect("the fixture file");
        file
    }

    fn empty_var(_: &str) -> Option<OsString> {
        None
    }

    #[test]
    fn parses_the_fields_the_dock_uses() {
        let text = "[Desktop Entry]\nName=Fixture Editor\nIcon=fixture-editor\nExec=fixture --new\nStartupWMClass=fixture-editor\nNoDisplay=true\n";
        let d = parse(text);
        assert_eq!(d.name.as_deref(), Some("Fixture Editor"));
        assert_eq!(d.icon.as_deref(), Some("fixture-editor"));
        assert_eq!(d.exec.as_deref(), Some("fixture --new"));
        assert_eq!(d.class.as_deref(), Some("fixture-editor"));
        assert!(d.no_display);
    }

    #[test]
    fn a_localised_name_does_not_override_the_plain_one() {
        let d = parse("[Desktop Entry]\nName=Fixture\nName[es]=Ficticio\n");
        assert_eq!(d.name.as_deref(), Some("Fixture"));
    }

    #[test]
    fn only_the_desktop_entry_group_is_read() {
        let d = parse(
            "[Desktop Entry]\nName=Fixture\n\n[Desktop Action new-window]\nName=Other\nExec=other\n",
        );
        assert_eq!(d.name.as_deref(), Some("Fixture"));
        assert_eq!(d.exec, None);
    }

    #[test]
    fn an_invalid_no_display_reads_as_false() {
        assert!(!parse("[Desktop Entry]\nNoDisplay=maybe\n").no_display);
        assert!(!parse("[Desktop Entry]\n").no_display);
    }

    #[test]
    fn search_dirs_follow_xdg_order() {
        let home = PathBuf::from("/home/person");
        let dirs = search_dirs(&empty_var, Some(&home));
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/home/person/.local/share/applications"),
                PathBuf::from("/usr/local/share/applications"),
                PathBuf::from("/usr/share/applications"),
            ]
        );

        let var = |name: &str| match name {
            "XDG_DATA_HOME" => Some(OsString::from("/data/home")),
            "XDG_DATA_DIRS" => Some(OsString::from("/one:/two:/one:relative")),
            _ => None,
        };
        let dirs = search_dirs(&var, Some(&home));
        assert_eq!(
            dirs,
            vec![
                PathBuf::from("/data/home/applications"),
                PathBuf::from("/one/applications"),
                PathBuf::from("/two/applications"),
            ]
        );
    }

    #[test]
    fn a_relative_data_home_is_skipped() {
        let var = |name: &str| match name {
            "XDG_DATA_HOME" => Some(OsString::from("relative/share")),
            _ => None,
        };
        let dirs = search_dirs(&var, Some(Path::new("/home/person")));
        assert_eq!(
            dirs.first(),
            Some(&PathBuf::from("/home/person/.local/share/applications"))
        );
    }

    #[test]
    fn the_first_directory_wins() {
        let a = scratch("first-a");
        let b = scratch("first-b");
        write(
            &a,
            "org.example.Editor.desktop",
            "[Desktop Entry]\nName=First\nIcon=first\n",
        );
        write(
            &b,
            "org.example.Editor.desktop",
            "[Desktop Entry]\nName=Second\nIcon=second\n",
        );
        let (path, desktop) = find("org.example.Editor", &[a.clone(), b.clone()]).expect("a hit");
        assert_eq!(path, a.join("org.example.Editor.desktop"));
        assert_eq!(desktop.name.as_deref(), Some("First"));
        drop(fs::remove_dir_all(a));
        drop(fs::remove_dir_all(b));
    }

    #[test]
    fn find_matches_case_insensitively_and_without_the_suffix() {
        let dir = scratch("case");
        write(
            &dir,
            "Org.Example.Files.desktop",
            "[Desktop Entry]\nName=Files\n",
        );
        for id in ["org.example.files", "ORG.EXAMPLE.FILES.desktop"] {
            let (path, desktop) = find(id, std::slice::from_ref(&dir)).expect("a hit");
            assert_eq!(path, dir.join("Org.Example.Files.desktop"));
            assert_eq!(desktop.name.as_deref(), Some("Files"));
        }
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn find_falls_back_to_the_name() {
        let dir = scratch("name");
        write(
            &dir,
            "fixture_app.desktop",
            "[Desktop Entry]\nName=Fixture App\n",
        );
        let (path, desktop) = find("Fixture App", std::slice::from_ref(&dir)).expect("a hit");
        assert_eq!(path, dir.join("fixture_app.desktop"));
        assert_eq!(desktop.name.as_deref(), Some("Fixture App"));
        drop(fs::remove_dir_all(dir));
    }


    #[test]
    fn find_matches_an_id_that_itself_ends_in_desktop() {
        let dir = scratch("double-suffix");
        write(
            &dir,
            "ai.opencode.desktop.desktop",
            "[Desktop Entry]\nName=OpenCode\nIcon=opencode-desktop\nStartupWMClass=ai.opencode.desktop\n",
        );
        let (path, desktop) = find("ai.opencode.desktop", std::slice::from_ref(&dir))
            .expect("the double-suffix entry matches its id");
        assert_eq!(path, dir.join("ai.opencode.desktop.desktop"));
        assert_eq!(desktop.name.as_deref(), Some("OpenCode"));
        assert_eq!(desktop.icon.as_deref(), Some("opencode-desktop"));
        let (_, by_class) = find("ai.opencode.desktop", std::slice::from_ref(&dir))
            .expect("the class also matches the full id");
        assert_eq!(by_class.class.as_deref(), Some("ai.opencode.desktop"));
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn find_matches_the_stem_then_the_name_then_the_class() {
        let dir = scratch("passes");
        write(
            &dir,
            "fixture_app.desktop",
            "[Desktop Entry]\nName=Fixture App\n",
        );
        write(&dir, "by-name.desktop", "[Desktop Entry]\nName=Wanted\n");
        write(
            &dir,
            "by-class.desktop",
            "[Desktop Entry]\nName=Other\nStartupWMClass=Wanted\n",
        );
        assert_eq!(
            find("Fixture_App", std::slice::from_ref(&dir)).unwrap().0,
            dir.join("fixture_app.desktop"),
            "the stem"
        );
        assert_eq!(
            find("Fixture App", std::slice::from_ref(&dir)).unwrap().0,
            dir.join("fixture_app.desktop"),
            "the name"
        );
        assert_eq!(
            find("Wanted", std::slice::from_ref(&dir)).unwrap().0,
            dir.join("by-name.desktop"),
            "the name beats the class"
        );
        assert_eq!(find("wanted-class", std::slice::from_ref(&dir)), None);
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn find_reaches_a_startup_class_after_both_earlier_passes() {
        let dir = scratch("class-pass");
        // Neither the stem (`localsend`) nor the `Name` (`LocalSend`) is `localsend_app`, so only the
        // third pass can answer.
        write(
            &dir,
            "localsend.desktop",
            "[Desktop Entry]\nName=LocalSend\nStartupWMClass=localsend_app\n",
        );
        let (path, desktop) =
            find("localsend_app", std::slice::from_ref(&dir)).expect("the class pass");
        assert_eq!(path, dir.join("localsend.desktop"));
        assert_eq!(desktop.class.as_deref(), Some("localsend_app"));
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn find_skips_a_directory_and_a_non_utf8_file() {
        let dir = scratch("skip");
        fs::create_dir_all(dir.join("bad.desktop")).expect("a directory named like an entry");
        write(&dir, "binary.desktop", "");
        fs::write(dir.join("binary.desktop"), [0xff, 0xfe, 0x00]).expect("invalid UTF-8");
        write(&dir, "notes.txt", "not an entry");
        assert!(find("bad", std::slice::from_ref(&dir)).is_none());
        assert!(find("binary", std::slice::from_ref(&dir)).is_none());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn an_unknown_id_is_none() {
        let dir = scratch("unknown");
        write(&dir, "a.desktop", "[Desktop Entry]\nName=A\n");
        assert!(find("nothing", std::slice::from_ref(&dir)).is_none());
        drop(fs::remove_dir_all(dir));
    }
}
