//! File I/O shared by the components that save JSONC settings.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_TEMP: AtomicU64 = AtomicU64::new(1);

/// Read `path`, or return `default_text` in memory when the file does not exist.
pub fn read_or_default(path: &Path, default_text: &str) -> io::Result<String> {
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(default_text.to_owned()),
        Err(err) => Err(io::Error::new(
            err.kind(),
            format!("{}: {err}", path.display()),
        )),
    }
}

/// Write `text` to a sibling temporary file and atomically rename it over `path`.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty());
    if let Some(parent) = parent {
        std::fs::create_dir_all(parent)?;
    }
    let parent = parent.unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "settings".to_owned());
    let serial = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
    let temp = parent.join(format!(".{name}.tmp.{}.{serial}", std::process::id()));
    if let Err(err) = std::fs::write(&temp, text) {
        remove_file(&temp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        remove_file(&temp);
        return Err(err);
    }
    Ok(())
}

fn remove_file(path: &Path) {
    if std::fs::remove_file(path).is_err() {}
}

#[cfg(test)]
fn remove_dir(path: &Path) {
    std::fs::remove_dir_all(path).unwrap_or(());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "omn-config-{name}-{}",
            std::process::id()
        ));
        remove_dir(&dir);
        dir
    }

    #[test]
    fn read_or_default_returns_the_default_without_creating_a_file() {
        let dir = dir("read-default");
        let path = dir.join("nested/settings.jsonc");
        assert_eq!(read_or_default(&path, "{}").unwrap(), "{}");
        assert!(!path.exists());
    }

    #[test]
    fn read_or_default_returns_existing_bytes() {
        let dir = dir("read-existing");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("settings.jsonc");
        std::fs::write(&path, "{\"a\": 1}\n").unwrap();
        assert_eq!(read_or_default(&path, "{}").unwrap(), "{\"a\": 1}\n");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn write_atomic_creates_parents_and_replaces() {
        let dir = dir("write");
        let path = dir.join("nested/settings.jsonc");
        write_atomic(&path, "first").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "first");
        write_atomic(&path, "second").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "second");
        let entries: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(entries, vec![std::ffi::OsString::from("settings.jsonc")]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
