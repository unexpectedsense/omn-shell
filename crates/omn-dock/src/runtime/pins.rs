//! The pin board: the menu's toggle written back to `dock.jsonc`.
//!
//! [`Pins`] hands over one [`Pin`]; this board owns the file work behind it. A toggle reads the
//! settings, drops every entry whose id is the target (case and a `.desktop` suffix ignored),
//! appends the new pin when none was dropped, and rewrites only the `pinnedApps` array — or the
//! whole documented file when it has no such key. The write is atomic: a sibling temporary with
//! the original's permissions is renamed over the file, so the watcher and the user only ever see
//! the old text or the new one. The watcher is woken once afterwards, so a running dock reloads.
//!
//! Nothing here runs on the frame or press path: Task 11 calls [`Pins::toggle`] off the UI thread.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::Sender;

use crate::apps::pins::{Pins, replace_pins};
use crate::apps::{self, Pin};
use crate::dock::config::Config;
use crate::dock::layout;

/// The file behind the menu's pin toggle: the settings path, when there is one, and the channel
/// that wakes the config watcher after a successful write.
#[allow(dead_code)] // Task 11's menu is the first caller.
pub(crate) struct PinBoard {
    /// The settings file to edit. `None` when the environment names no path, so a toggle reports
    /// `NotFound` instead of inventing one.
    path: Option<PathBuf>,
    /// Wakes the watcher; the `Mutex` is here only so the board is `Sync`. It is held for the send
    /// alone, never across the file work.
    wake: Mutex<Sender<()>>,
}

#[allow(dead_code)] // Task 11's menu is the first caller.
impl PinBoard {
    /// A board that edits `path` and wakes `wake` once per successful toggle.
    pub(crate) fn new(path: Option<PathBuf>, wake: Sender<()>) -> Self {
        Self {
            path,
            wake: Mutex::new(wake),
        }
    }
}

impl Pins for PinBoard {
    /// Add `pin` to the end of the list, or remove every entry whose normalised id is its own.
    /// Returns whether the app is pinned afterwards.
    ///
    /// A missing path is `NotFound`, a file that does not parse is `InvalidData` and is left
    /// untouched, and a list already at [`layout::ITEMS_MAX`] without the target is `InvalidInput`.
    fn toggle(&self, pin: &Pin) -> io::Result<bool> {
        let Some(path) = self.path.as_deref() else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "no `dock.jsonc` to write",
            ));
        };
        let text = fs::read_to_string(path)
            .map_err(|err| io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
        // Warnings are the watcher's to print on its own read; the edit only needs the values.
        let (mut config, _) = Config::from_jsonc(&text).map_err(|why| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                format!("{}: {why}", path.display()),
            )
        })?;

        let target = apps::normalise(&pin.id);
        let before = config.pinned.len();
        config
            .pinned
            .retain(|kept| apps::normalise(&kept.id) != target);
        let removed = config.pinned.len() != before;
        if !removed {
            if config.pinned.len() >= layout::ITEMS_MAX {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "`pinnedApps` already holds {} entries; not pinning `{}`",
                        layout::ITEMS_MAX,
                        pin.id
                    ),
                ));
            }
            config.pinned.push(pin.clone());
        }

        // The scanner keeps the file's comments and every other key. A file without the key (or a
        // value the scanner cannot follow) gets the documented render instead, which still carries
        // the keys the parse read.
        let edited = replace_pins(&text, &config.pinned).unwrap_or_else(|| config.render());
        write_atomically(path, &edited)?;
        self.wake();
        Ok(!removed)
    }
}

impl PinBoard {
    /// Wake the watcher once the edit is on disk. The lock is taken for the send alone, never
    /// across the file work; a poisoned lock is left alone rather than panicking a press.
    fn wake(&self) {
        if let Ok(wake) = self.wake.lock() {
            // A closed receiver (a test with no watcher, a shut-down runtime) is not the board's
            // error: the edit itself succeeded.
            wake.send(()).ok();
        }
    }
}

/// Write `text` to a sibling temporary file and rename it over `path`, so a reader sees either the
/// whole old file or the whole new one, never a half-written one. The temporary is `.<name>.tmp`
/// in the same directory, so the rename never crosses a filesystem, and it is removed again when
/// any step fails.
fn write_atomically(path: &Path, text: &str) -> io::Result<()> {
    let temp = temp_path(path)?;
    let result = write_temp(path, &temp, text);
    if result.is_err() {
        // The failure may be the write itself; either way nothing may be left behind.
        fs::remove_file(&temp).ok();
    }
    result
}

/// `.<name>.tmp` beside `path`, so the rename stays in one directory.
fn temp_path(path: &Path) -> io::Result<PathBuf> {
    let Some(name) = path.file_name() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{}: not a file path", path.display()),
        ));
    };
    let mut temp = std::ffi::OsString::from(".");
    temp.push(name);
    temp.push(".tmp");
    Ok(path.with_file_name(temp))
}

/// [`write_atomically`]'s steps, split out so the caller can remove whatever they may have
/// created. The original's permissions are copied when it exists, so the rewrite keeps the file's
/// mode; an original the read above saw and that has since vanished has no mode to keep.
fn write_temp(path: &Path, temp: &Path, text: &str) -> io::Result<()> {
    let named = |err: io::Error| io::Error::new(err.kind(), format!("{}: {err}", path.display()));
    fs::write(temp, text).map_err(named)?;
    match fs::metadata(path) {
        Ok(meta) => fs::set_permissions(temp, meta.permissions()).map_err(named)?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {}
        Err(err) => return Err(named(err)),
    }
    fs::rename(temp, path).map_err(named)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use crate::dock::layout::ITEMS_MAX;
    use crate::dock::theme::Theme;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    fn scratch(name: &str) -> PathBuf {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("omn-dock-pins-{}-{name}-{n}", std::process::id()));
        drop(fs::remove_dir_all(&path));
        fs::create_dir_all(&path).expect("a temp directory");
        path
    }

    fn pin(id: &str, cmd: Option<&str>) -> Pin {
        Pin {
            id: id.to_owned(),
            cmd: cmd.map(str::to_owned),
        }
    }

    /// A scratch directory holding one `dock.jsonc` with `text`.
    fn file(name: &str, text: &str) -> (PathBuf, PathBuf) {
        let dir = scratch(name);
        let path = dir.join("dock.jsonc");
        fs::write(&path, text).expect("the fixture file");
        (dir, path)
    }

    #[test]
    fn a_toggle_adds_to_the_end_and_survives_a_re_read() {
        let (dir, path) = file(
            "toggle",
            "{\n  // keep me\n  \"pinnedApps\": [{\"id\":\"one\"}],\n  \"theme\": \"light\"\n}\n",
        );
        let (tx, rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        assert!(board.toggle(&pin("two", None)).unwrap());
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.contains("// keep me"));
        assert!(text.contains("\"theme\": \"light\""));
        assert!(text.contains("\"id\":\"one\""));
        assert!(text.contains("\"id\":\"two\""));
        assert!(rx.try_recv().is_ok(), "the watcher is woken once");
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_toggle_removes_a_duplicate_id_case_insensitively() {
        let (dir, path) = file(
            "dupes",
            "{\"pinnedApps\":[{\"id\":\"One\"},{\"id\":\"ONE\"}]}",
        );
        let (tx, _rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        assert!(
            !board.toggle(&pin("one", None)).unwrap(),
            "nothing is pinned now"
        );
        let config = Config::from_jsonc(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .0;
        assert!(config.pinned.is_empty());
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_broken_file_is_an_error_and_is_untouched() {
        let before = "{ \"pinnedApps\": ";
        let (dir, path) = file("broken", before);
        let (tx, _rx) = std::sync::mpsc::channel();
        assert!(
            PinBoard::new(Some(path.clone()), tx)
                .toggle(&pin("x", None))
                .is_err()
        );
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_file_without_the_key_gets_a_whole_render_fallback() {
        let (dir, path) = file("no-key", "{\"theme\":\"light\"}");
        let (tx, _rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        assert!(board.toggle(&pin("new", None)).unwrap());
        let config = Config::from_jsonc(&fs::read_to_string(&path).unwrap())
            .unwrap()
            .0;
        assert_eq!(config.pinned.len(), 1);
        assert_eq!(config.pinned[0].id, "new");
        assert_eq!(config.theme, Theme::Light, "the rest of the file is kept");
        drop(fs::remove_dir_all(dir));
    }

    #[cfg(unix)]
    #[test]
    fn a_read_only_directory_is_an_error_and_keeps_the_original() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = file("read-only", "{\"pinnedApps\":[]}");
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555))
            .expect("a read-only directory");
        if fs::write(dir.join(".probe"), b"x").is_ok() {
            // Running as root: the kernel ignores the directory mode, so there is nothing to prove.
            fs::set_permissions(&dir, fs::Permissions::from_mode(0o755))
                .expect("the restored mode");
            drop(fs::remove_dir_all(dir));
            return;
        }
        let (tx, _rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        assert!(board.toggle(&pin("new", None)).is_err());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("the restored mode");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{\"pinnedApps\":[]}");
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn a_full_list_refuses_one_more_pin() {
        let entries: Vec<String> = (0..ITEMS_MAX)
            .map(|index| format!(r#"{{"id":"fixture-{index}"}}"#))
            .collect();
        let before = format!(r#"{{"pinnedApps":[{}]}}"#, entries.join(","));
        let (dir, path) = file("cap", &before);
        let (tx, rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        let err = board
            .toggle(&pin("fixture-one-more", None))
            .expect_err("the list is full");
        assert_eq!(err.kind(), io::ErrorKind::InvalidInput, "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), before);
        assert!(rx.try_recv().is_err(), "a refused toggle wakes no watcher");
        assert!(
            !dir.join(".dock.jsonc.tmp").exists(),
            "no temporary is left behind"
        );
        drop(fs::remove_dir_all(dir));
    }

    #[test]
    fn no_path_is_not_found() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let err = PinBoard::new(None, tx)
            .toggle(&pin("new", None))
            .expect_err("there is no file to write");
        assert_eq!(err.kind(), io::ErrorKind::NotFound, "{err}");
    }

    #[test]
    fn a_successful_toggle_leaves_no_temporary_and_wakes_once() {
        let (dir, path) = file("clean", "{\"pinnedApps\":[]}");
        let (tx, rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        assert!(board.toggle(&pin("new", None)).unwrap());
        assert!(
            !dir.join(".dock.jsonc.tmp").exists(),
            "the temporary is renamed, not left"
        );
        assert!(rx.try_recv().is_ok(), "the watcher is woken");
        assert!(rx.try_recv().is_err(), "exactly once");
        drop(fs::remove_dir_all(dir));
    }

    #[cfg(unix)]
    #[test]
    fn a_toggle_keeps_the_file_mode() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, path) = file("mode", "{\"pinnedApps\":[]}");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o640))
            .expect("a private fixture mode");
        let (tx, _rx) = std::sync::mpsc::channel();
        let board = PinBoard::new(Some(path.clone()), tx);
        assert!(board.toggle(&pin("new", None)).unwrap());
        let mode = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640, "the rewrite copies the original's mode");
        drop(fs::remove_dir_all(dir));
    }
}
