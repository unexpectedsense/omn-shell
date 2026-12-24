//! The save worker, the two-file preflight transaction, the generation guard and the 2 s
//! watcher.
//!
//! Nothing in this module runs on the UI thread. The UI press only updates the displayed value,
//! bumps the generation and sends one [`Job`] on a channel; this one background thread drains the
//! jobs in order, performs every read, preflight and atomic write, and feeds results back through
//! `AppHandle::update_if`. The same thread polls the watched files between jobs and ignores stamps
//! while a save is in flight.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, SystemTime};

use omn_config::{Monitors, defaults, set_path, write_atomic};
use omn_theme::jsonc;
use rune::AppHandle;
use serde_json::Value;

use crate::app::{App, DiskState, bar_settings_path, dock_config_path, read_disk_from_paths};

/// The kind of value one job saves, so a failure restores only that displayed field.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum JobKind {
    Monitors,
    ThickBorders,
    Language,
    Dots,
    Tooltip,
    Theme,
    Glass,
    BarTheme,
    BarGlass,
}

/// One save request, carrying the generation it was queued at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Job {
    Monitors {
        generation: u64,
        value: Monitors,
    },
    ThickBorders {
        generation: u64,
        value: bool,
    },
    Language {
        generation: u64,
        value: String,
    },
    Dots {
        generation: u64,
        value: bool,
    },
    Tooltip {
        generation: u64,
        value: bool,
    },
    /// true selects `"theme": "light"`, false `"dark"`.
    Theme {
        generation: u64,
        value: bool,
    },
    /// true turns `style.glass` on; false turns `style.glass` and `style.blur` off.
    Glass {
        generation: u64,
        value: bool,
    },
    /// true selects the bar's `"theme": "light"`, false `"dark"`.
    BarTheme {
        generation: u64,
        value: bool,
    },
    /// Saves the bar's `style.glass` leaf in `settings.jsonc`.
    BarGlass {
        generation: u64,
        value: bool,
    },
}

impl Job {
    pub(crate) fn generation(&self) -> u64 {
        match self {
            Job::Monitors { generation, .. }
            | Job::ThickBorders { generation, .. }
            | Job::Language { generation, .. }
            | Job::Dots { generation, .. }
            | Job::Tooltip { generation, .. }
            | Job::Theme { generation, .. }
            | Job::Glass { generation, .. }
            | Job::BarTheme { generation, .. }
            | Job::BarGlass { generation, .. } => *generation,
        }
    }
}

/// The values a successful save committed, echoed back so the UI can record them even when a
/// newer job has already been queued.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Saved {
    Monitors(Monitors),
    ThickBorders(bool),
    Language(String),
    Dots(bool),
    Tooltip(bool),
    Theme(bool),
    Glass(bool),
    BarTheme(bool),
    BarGlass(bool),
}

/// What the worker reports for one job.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Outcome {
    Saved(Saved),
    Failed { kind: JobKind, error: String },
}

/// One completion delivered to the UI thread.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Completion {
    pub(crate) generation: u64,
    pub(crate) outcome: Outcome,
}

/// An error naming the file that failed, so the inline error shows the path.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SaveError {
    pub(crate) path: Option<PathBuf>,
    pub(crate) message: String,
}

impl SaveError {
    fn at(path: &Path, message: impl Into<String>) -> Self {
        Self {
            path: Some(path.to_path_buf()),
            message: message.into(),
        }
    }

    fn plain(message: impl Into<String>) -> Self {
        Self {
            path: None,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SaveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match &self.path {
            Some(path) => write!(f, "{}: {}", path.display(), self.message),
            None => write!(f, "{}", self.message),
        }
    }
}

/// The filesystem seam, so the worker tests can inject a second-rename failure and prove the
/// rollback without touching permissions or a real failing disk.
pub(crate) trait Fs {
    fn read_existing(&self, path: &Path) -> io::Result<Option<String>>;
    fn write_atomic(&self, path: &Path, text: &str) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
}

pub(crate) struct RealFs;

impl Fs for RealFs {
    fn read_existing(&self, path: &Path) -> io::Result<Option<String>> {
        match std::fs::read_to_string(path) {
            Ok(text) => Ok(Some(text)),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(io::Error::new(err.kind(), format!("{err}"))),
        }
    }

    fn write_atomic(&self, path: &Path, text: &str) -> io::Result<()> {
        write_atomic(path, text)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }
}

fn read_previous(fs: &impl Fs, path: &Path) -> Result<Option<String>, SaveError> {
    fs.read_existing(path)
        .map_err(|err| SaveError::at(path, err.to_string()))
}

fn validate_object(text: &str, path: &Path) -> Result<(), SaveError> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| SaveError::at(path, format!("not valid JSON after edit ({err})")))?;
    if !value.is_object() {
        return Err(SaveError::at(path, "the top level is not a JSON object"));
    }
    Ok(())
}

fn edit_monitors(text: &str, monitors: &Monitors, path: &Path) -> Result<String, SaveError> {
    let zero = set_path(
        text,
        "monitors.mode",
        &Value::String(monitors.mode.as_str().to_owned()),
    )
    .ok_or_else(|| SaveError::at(path, "could not edit `monitors.mode`"))?;
    let both = set_path(
        &zero,
        "monitors.selected",
        &serde_json::json!(monitors.selected),
    )
    .ok_or_else(|| SaveError::at(path, "could not edit `monitors.selected`"))?;
    validate_object(&both, path)?;
    Monitors::parse_file(&both, &path.display().to_string())
        .map_err(|why| SaveError::at(path, why))?
        .ok_or_else(|| SaveError::at(path, "the edited file has no `monitors` object"))?;
    Ok(both)
}

/// Save the shared monitor value to both files after preflighting both. If either file is
/// malformed, either edit fails, or the first write fails, neither file is changed. If the second
/// write fails, the first is restored from its previous bytes (or removed if it did not exist)
/// best-effort.
pub(crate) fn save_monitors_with(
    fs: &impl Fs,
    dock_path: &Path,
    bar_path: &Path,
    monitors: &Monitors,
) -> Result<(), SaveError> {
    let dock_previous = read_previous(fs, dock_path)?;
    let bar_previous = read_previous(fs, bar_path)?;
    let dock_text = dock_previous
        .as_deref()
        .unwrap_or(defaults::DOCK);
    let bar_text = bar_previous
        .as_deref()
        .unwrap_or(defaults::BAR_SETTINGS);
    let dock_edited = edit_monitors(dock_text, monitors, dock_path)?;
    let bar_edited = edit_monitors(bar_text, monitors, bar_path)?;

    if let Err(err) = fs.write_atomic(dock_path, &dock_edited) {
        return Err(SaveError::at(dock_path, err.to_string()));
    }
    if let Err(err) = fs.write_atomic(bar_path, &bar_edited) {
        let rollback = match &dock_previous {
            Some(previous) => fs.write_atomic(dock_path, previous),
            None => fs.remove_file(dock_path),
        };
        if let Err(rollback_err) = rollback {
            eprintln!(
                "omn-settings: could not roll back {}: {rollback_err}",
                dock_path.display()
            );
        }
        return Err(SaveError::at(bar_path, err.to_string()));
    }
    Ok(())
}

/// Save one leaf key in the bar settings file, creating the documented default when the file is
/// missing and preserving comments, key order and unknown keys.
pub(crate) fn save_bar_key_with(
    fs: &impl Fs,
    path: &Path,
    key: &str,
    value: &Value,
) -> Result<(), SaveError> {
    save_key_with(fs, path, key, value, defaults::BAR_SETTINGS)
}

/// Save one leaf key in the dock configuration file, with the same contract as the bar key.
pub(crate) fn save_dock_key_with(
    fs: &impl Fs,
    path: &Path,
    key: &str,
    value: &Value,
) -> Result<(), SaveError> {
    save_key_with(fs, path, key, value, defaults::DOCK)
}

/// Save `style.glass`. Turning glass off also clears `style.blur`, because the dock parser lets
/// blur imply glass and the switch must be able to return to the solid surface.
pub(crate) fn save_dock_glass_with(
    fs: &impl Fs,
    path: &Path,
    value: bool,
) -> Result<(), SaveError> {
    let previous = read_previous(fs, path)?;
    let text = previous.as_deref().unwrap_or(defaults::DOCK);
    let glass = set_path(text, "style.glass", &Value::Bool(value))
        .ok_or_else(|| SaveError::at(path, "could not edit `style.glass`"))?;
    let edited = if value {
        glass
    } else {
        set_path(&glass, "style.blur", &Value::Bool(false))
            .ok_or_else(|| SaveError::at(path, "could not edit `style.blur`"))?
    };
    validate_object(&edited, path)?;
    fs.write_atomic(path, &edited)
        .map_err(|err| SaveError::at(path, err.to_string()))
}

fn save_key_with(
    fs: &impl Fs,
    path: &Path,
    key: &str,
    value: &Value,
    default_text: &str,
) -> Result<(), SaveError> {
    let previous = read_previous(fs, path)?;
    let text = previous.as_deref().unwrap_or(default_text);
    let edited = set_path(text, key, value)
        .ok_or_else(|| SaveError::at(path, format!("could not edit `{key}`")))?;
    validate_object(&edited, path)?;
    fs.write_atomic(path, &edited)
        .map_err(|err| SaveError::at(path, err.to_string()))
}

fn run_job_with(
    fs: &impl Fs,
    dock: Option<&Path>,
    bar: Option<&Path>,
    job: Job,
) -> Completion {
    let generation = job.generation();
    let (kind, result) = match job {
        Job::Monitors { value, .. } => {
            let result = match (dock, bar) {
                (Some(dock), Some(bar)) => {
                    save_monitors_with(fs, dock, bar, &value).map(|()| Saved::Monitors(value))
                }
                _ => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Monitors, result)
        }
        Job::ThickBorders { value, .. } => {
            let result = match bar {
                Some(bar) => {
                    save_bar_key_with(fs, bar, "thick_borders", &Value::Bool(value))
                        .map(|()| Saved::ThickBorders(value))
                }
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::ThickBorders, result)
        }
        Job::Language { value, .. } => {
            let result = match bar {
                Some(bar) => save_bar_key_with(
                    fs,
                    bar,
                    "language",
                    &Value::String(value.clone()),
                )
                .map(|()| Saved::Language(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Language, result)
        }
        Job::Dots { value, .. } => {
            let result = match dock {
                Some(dock) => save_dock_key_with(fs, dock, "dots.show", &Value::Bool(value))
                    .map(|()| Saved::Dots(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Dots, result)
        }
        Job::Tooltip { value, .. } => {
            let result = match dock {
                Some(dock) => {
                    save_dock_key_with(fs, dock, "tooltip.enabled", &Value::Bool(value))
                        .map(|()| Saved::Tooltip(value))
                }
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Tooltip, result)
        }
        Job::Theme { value, .. } => {
            let text = if value { "light" } else { "dark" };
            let result = match dock {
                Some(dock) => save_dock_key_with(
                    fs,
                    dock,
                    "theme",
                    &Value::String(text.to_owned()),
                )
                .map(|()| Saved::Theme(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Theme, result)
        }
        Job::Glass { value, .. } => {
            let result = match dock {
                Some(dock) => save_dock_glass_with(fs, dock, value)
                    .map(|()| Saved::Glass(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Glass, result)
        }
        Job::BarTheme { value, .. } => {
            let text = if value { "light" } else { "dark" };
            let result = match bar {
                Some(bar) => save_bar_key_with(
                    fs,
                    bar,
                    "theme",
                    &Value::String(text.to_owned()),
                )
                .map(|()| Saved::BarTheme(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::BarTheme, result)
        }
        Job::BarGlass { value, .. } => {
            let result = match bar {
                Some(bar) => save_bar_key_with(fs, bar, "style.glass", &Value::Bool(value))
                    .map(|()| Saved::BarGlass(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::BarGlass, result)
        }
    };
    let outcome = match result {
        Ok(saved) => Outcome::Saved(saved),
        Err(err) => Outcome::Failed {
            kind,
            error: err.to_string(),
        },
    };
    Completion { generation, outcome }
}

/// Run one job production-side against the configured paths.
pub(crate) fn run_job(job: Job) -> Completion {
    run_job_with(
        &RealFs,
        dock_config_path().as_deref(),
        bar_settings_path().as_deref(),
        job,
    )
}

type Stamp = Option<(SystemTime, u64)>;

fn stamp(path: Option<&Path>) -> Stamp {
    let meta = std::fs::metadata(path?).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

/// The watched files' stamps, so an external edit is noticed once without reacting to the
/// worker's own atomic rewrites.
pub(crate) struct Watcher {
    dock: Option<PathBuf>,
    bar: Option<PathBuf>,
    last_dock: Stamp,
    last_bar: Stamp,
}

impl Watcher {
    pub(crate) fn new(dock: Option<PathBuf>, bar: Option<PathBuf>) -> Self {
        let last_dock = stamp(dock.as_deref());
        let last_bar = stamp(bar.as_deref());
        Self {
            dock,
            bar,
            last_dock,
            last_bar,
        }
    }

    /// Forget what the last stamp was after our own write, so the save does not wake the watcher.
    pub(crate) fn reset_stamps(&mut self) {
        self.last_dock = stamp(self.dock.as_deref());
        self.last_bar = stamp(self.bar.as_deref());
    }

    /// Return the newly read disk state when either watched file's stamp moved since the last
    /// poll, or `None` when nothing changed.
    pub(crate) fn poll(&mut self) -> Option<DiskState> {
        let dock = stamp(self.dock.as_deref());
        let bar = stamp(self.bar.as_deref());
        if dock == self.last_dock && bar == self.last_bar {
            return None;
        }
        self.last_dock = dock;
        self.last_bar = bar;
        Some(read_disk_from_paths(
            self.dock.as_deref(),
            self.bar.as_deref(),
        ))
    }
}

/// Start the save worker and watcher. The worker gets the window's `AppHandle` to deliver
/// completions and external refreshes through `update_if`, and the shared generation counter so a
/// stale watcher read cannot clobber a newer local choice.
pub(crate) fn start(handle: &AppHandle<App>, shared_generation: Arc<AtomicU64>) {
    let (sender, receiver) = mpsc::channel::<Job>();
    let worker_handle = handle.clone();
    worker_handle.update_if(move |s, _| {
        s.attach_worker(sender);
        false
    });
    let dock = dock_config_path();
    let bar = bar_settings_path();
    let handle = handle.clone();
    std::thread::spawn(move || {
        let mut watcher = Watcher::new(dock.clone(), bar.clone());
        loop {
            match receiver.recv_timeout(Duration::from_secs(2)) {
                Ok(job) => {
                    let generation = job.generation();
                    let completion = run_job(job);
                    let complete = handle.clone();
                    complete.update_if(move |s, _| s.apply_completion(completion));
                    // Re-read once the save settles, but never let this read clobber a newer
                    // local choice queued while the worker was busy.
                    if shared_generation.load(Ordering::SeqCst) == generation {
                        let state = read_disk_from_paths(dock.as_deref(), bar.as_deref());
                        for warning in &state.warnings {
                            eprintln!("omn-settings: {warning}");
                        }
                        let observed = shared_generation.load(Ordering::SeqCst);
                        if observed == generation {
                            let refresh = handle.clone();
                            refresh.update_if(move |s, _| s.apply_external(&state, observed));
                        }
                    }
                    watcher.reset_stamps();
                }
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(state) = watcher.poll() {
                        for warning in &state.warnings {
                            eprintln!("omn-settings: {warning}");
                        }
                        let observed = shared_generation.load(Ordering::SeqCst);
                        let handle = handle.clone();
                        handle.update_if(move |s, _| s.apply_external(&state, observed));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{DisplayInfo, Page};

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "omn-settings-{name}-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).unwrap_or(());
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    fn catalogs() -> Vec<omn_config::lang::CatalogMeta> {
        vec![
            omn_config::lang::CatalogMeta {
                code: "en".to_owned(),
                name: "English".to_owned(),
            },
            omn_config::lang::CatalogMeta {
                code: "es".to_owned(),
                name: "Español".to_owned(),
            },
        ]
    }

    fn app() -> App {
        App::from_parts(
            vec![DisplayInfo {
                name: Some("DP-1".to_owned()),
                primary: true,
                width: 1920,
                height: 1080,
                scale: 1.0,
            }],
            Monitors::default(),
            true,
            "auto".to_owned(),
            catalogs(),
        )
    }

    fn selected(names: &[&str]) -> Monitors {
        Monitors {
            mode: omn_config::Mode::Selected,
            selected: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    struct FaultFs {
        fail: PathBuf,
    }

    impl Fs for FaultFs {
        fn read_existing(&self, path: &Path) -> io::Result<Option<String>> {
            RealFs.read_existing(path)
        }

        fn write_atomic(&self, path: &Path, text: &str) -> io::Result<()> {
            if path == self.fail {
                return Err(io::Error::other("injected second rename failure"));
            }
            RealFs.write_atomic(path, text)
        }

        fn remove_file(&self, path: &Path) -> io::Result<()> {
            RealFs.remove_file(path)
        }
    }

    #[test]
    fn missing_files_are_created_from_the_documented_defaults_and_edited() {
        let dir = temp_dir("missing");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let value = selected(&["DP-1"]);
        save_monitors_with(&RealFs, &dock, &bar, &value).expect("save succeeds");
        let dock_text = std::fs::read_to_string(&dock).unwrap();
        let bar_text = std::fs::read_to_string(&bar).unwrap();
        assert_eq!(
            dock_text,
            set_path(defaults::DOCK, "monitors.mode", &Value::String("selected".into()))
                .and_then(|text| set_path(
                    &text,
                    "monitors.selected",
                    &serde_json::json!(["DP-1"])
                ))
                .unwrap()
        );
        assert_eq!(
            bar_text,
            set_path(
                defaults::BAR_SETTINGS,
                "monitors.mode",
                &Value::String("selected".into())
            )
            .and_then(|text| set_path(
                &text,
                "monitors.selected",
                &serde_json::json!(["DP-1"])
            ))
            .unwrap()
        );
        assert_eq!(
            Monitors::parse_file(&dock_text, "dock.jsonc")
                .unwrap()
                .unwrap()
                .0,
            value
        );
        assert_eq!(
            Monitors::parse_file(&bar_text, "bar").unwrap().unwrap().0,
            value
        );
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn comments_unknown_keys_and_order_survive_both_file_edits() {
        let dir = temp_dir("preserve");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let original_dock = r##"{
  // keep this dock comment
  "pinnedApps": [{ "id": "org.example.App" }],
  "monitors": {
    // the selection comment
    "mode": "all",
    "selected": []
  },
  "future": 7
}
"##;
        let original_bar = r##"{
  // keep this settings comment
  "thick_borders": false,
  "language": "es",
  "monitors": { "mode": "all", "selected": [] },
  "unknown": { "x": 1 }
}
"##;
        std::fs::write(&dock, original_dock).unwrap();
        std::fs::write(&bar, original_bar).unwrap();
        save_monitors_with(&RealFs, &dock, &bar, &selected(&["HDMI-A-1"]))
            .expect("save succeeds");
        let new_dock = std::fs::read_to_string(&dock).unwrap();
        let new_bar = std::fs::read_to_string(&bar).unwrap();
        assert!(new_dock.contains("// keep this dock comment"));
        assert!(new_dock.contains("// the selection comment"));
        assert!(new_dock.contains("\"pinnedApps\": [{ \"id\": \"org.example.App\" }]"));
        assert!(new_dock.contains("\"future\": 7"));
        assert!(new_dock.contains("\"mode\": \"selected\""));
        assert!(new_dock.contains("\"selected\": [\"HDMI-A-1\"]"));
        assert!(new_bar.contains("// keep this settings comment"));
        assert!(new_bar.contains("\"thick_borders\": false"));
        assert!(new_bar.contains("\"language\": \"es\""));
        assert!(new_bar.contains("\"unknown\": { \"x\": 1 }"));
        assert!(new_bar.contains("\"selected\": [\"HDMI-A-1\"]"));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn malformed_dock_or_bar_writes_neither_file_and_reports_the_path() {
        let dir = temp_dir("malformed");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let good_bar = r#"{"monitors":{"mode":"all","selected":[]}}"#;
        std::fs::write(&dock, "{ broken").unwrap();
        std::fs::write(&bar, good_bar).unwrap();
        let err = save_monitors_with(&RealFs, &dock, &bar, &selected(&["DP-1"]))
            .expect_err("malformed dock fails");
        assert!(err.to_string().contains(&dock.display().to_string()), "{err}");
        assert_eq!(std::fs::read_to_string(&dock).unwrap(), "{ broken");
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), good_bar);

        let good_dock = r#"{"monitors":{"mode":"all","selected":[]}}"#;
        std::fs::write(&dock, good_dock).unwrap();
        std::fs::write(&bar, "{ nope").unwrap();
        let err = save_monitors_with(&RealFs, &dock, &bar, &selected(&["DP-1"]))
            .expect_err("malformed bar fails");
        assert!(err.to_string().contains(&bar.display().to_string()), "{err}");
        assert_eq!(std::fs::read_to_string(&dock).unwrap(), good_dock);
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), "{ nope");
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn an_unusable_monitors_parent_fails_the_edit_and_writes_neither() {
        let dir = temp_dir("editfail");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(&dock, r#"{"monitors": 3}"#).unwrap();
        let good_bar = r#"{"monitors":{"mode":"all","selected":[]}}"#;
        std::fs::write(&bar, good_bar).unwrap();
        let err = save_monitors_with(&RealFs, &dock, &bar, &selected(&["DP-1"]))
            .expect_err("edit fails");
        assert!(err.to_string().contains(&dock.display().to_string()), "{err}");
        assert_eq!(std::fs::read_to_string(&dock).unwrap(), r#"{"monitors": 3}"#);
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), good_bar);
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn a_second_write_failure_restores_the_first_file() {
        let dir = temp_dir("rollback");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let original_dock = r#"{"monitors":{"mode":"all","selected":[]},"x":1}"#;
        let original_bar = r#"{"monitors":{"mode":"all","selected":[]},"y":2}"#;
        std::fs::write(&dock, original_dock).unwrap();
        std::fs::write(&bar, original_bar).unwrap();
        let fs = FaultFs {
            fail: bar.clone(),
        };
        let err = save_monitors_with(&fs, &dock, &bar, &selected(&["DP-1"]))
            .expect_err("second write fails");
        assert!(err.to_string().contains(&bar.display().to_string()), "{err}");
        assert_eq!(
            std::fs::read_to_string(&dock).unwrap(),
            original_dock,
            "the first file is restored"
        );
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), original_bar);
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn two_quick_bar_saves_preserve_unrelated_keys_and_values() {
        let dir = temp_dir("quick");
        let bar = dir.join("settings.jsonc");
        std::fs::write(
            &bar,
            r##"{
  // keep
  "thick_borders": true,
  "language": "auto",
  "monitors": { "mode": "selected", "selected": ["DP-1"] },
  "other": "yes"
}
"##,
        )
        .unwrap();
        save_bar_key_with(&RealFs, &bar, "thick_borders", &Value::Bool(false)).unwrap();
        save_bar_key_with(&RealFs, &bar, "language", &Value::String("es".into())).unwrap();
        let text = std::fs::read_to_string(&bar).unwrap();
        assert!(text.contains("// keep"));
        assert!(text.contains("\"thick_borders\": false"));
        assert!(text.contains("\"language\": \"es\""));
        assert!(text.contains("\"monitors\": { \"mode\": \"selected\", \"selected\": [\"DP-1\"] }"));
        assert!(text.contains("\"other\": \"yes\""));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn bar_key_save_creates_the_full_default_when_missing() {
        let dir = temp_dir("barmissing");
        let bar = dir.join("settings.jsonc");
        save_bar_key_with(&RealFs, &bar, "language", &Value::String("es".into())).unwrap();
        let text = std::fs::read_to_string(&bar).unwrap();
        assert!(text.contains("\"thick_borders\": true"));
        assert!(text.contains("\"language\": \"es\""));
        assert!(text.contains("\"monitors\""));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn a_worker_job_reports_success_with_the_saved_value() {
        let dir = temp_dir("runjob");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let completion = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::Monitors {
                generation: 4,
                value: selected(&["DP-1"]),
            },
        );
        assert_eq!(completion.generation, 4);
        assert_eq!(
            completion.outcome,
            Outcome::Saved(Saved::Monitors(selected(&["DP-1"])))
        );
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn generation_ignores_stale_completion_and_failure_restores_the_last_saved_value() {
        let mut state = app();
        assert_eq!(state.page, Page::Dock);
        // Queue two monitor saves quickly: gen1 and gen2.
        state.choose_monitor_mode(omn_config::Mode::Selected);
        state.toggle_monitor("DP-1");
        assert_eq!(state.generation, 2);
        assert_eq!(state.monitors.selected, vec!["DP-1"]);

        // Job 1 succeeds, while gen2 is current: saved base advances, display is not touched.
        let first_saved = Monitors {
            mode: omn_config::Mode::Selected,
            selected: Vec::new(),
        };
        assert!(!state.apply_completion(Completion {
            generation: 1,
            outcome: Outcome::Saved(Saved::Monitors(first_saved.clone())),
        }));
        assert_eq!(state.saved_monitors, first_saved);
        assert_eq!(state.monitors.selected, vec!["DP-1"]);
        assert!(state.error.is_none());

        // Job 2 fails: restore the last successfully saved selection and show the error.
        let changed = state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Failed {
                kind: JobKind::Monitors,
                error: "/tmp/dock.jsonc: malformed JSONC".to_owned(),
            },
        });
        assert!(changed);
        assert_eq!(state.monitors, first_saved);
        assert_eq!(
            state.error.as_deref(),
            Some("/tmp/dock.jsonc: malformed JSONC")
        );

        // A stale failure after a newer generation is ignored.
        state.toggle_monitor("DP-1");
        let current = state.monitors.clone();
        assert_eq!(state.generation, 3);
        assert!(!state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Failed {
                kind: JobKind::Monitors,
                error: "old failure".to_owned(),
            },
        }));
        assert_eq!(state.monitors, current);
        assert_eq!(
            state.error.as_deref(),
            Some("/tmp/dock.jsonc: malformed JSONC")
        );
    }

    #[test]
    fn failing_thick_or_language_restores_only_that_displayed_field() {
        let mut state = app();
        state.toggle_thick_borders();
        state.choose_language("es");
        assert_eq!(state.generation, 2);
        assert!(!state.thick_borders);
        assert_eq!(state.language, "es");
        assert!(state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Failed {
                kind: JobKind::Language,
                error: "/tmp/settings.jsonc: could not edit `language`".to_owned(),
            },
        }));
        assert!(!state.thick_borders, "only language restores");
        assert_eq!(state.language, "auto");
        assert!(state.error.is_some());
    }

    #[test]
    fn failing_dock_switches_restore_only_their_own_field() {
        let mut state = app();
        state.toggle_dots();
        state.toggle_tooltip();
        assert_eq!(state.generation, 2);
        assert!(!state.dots && !state.tooltip);
        assert!(state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Failed {
                kind: JobKind::Tooltip,
                error: "/tmp/dock.jsonc: could not edit `tooltip.enabled`".to_owned(),
            },
        }));
        assert!(!state.dots, "dots stays as chosen");
        assert!(state.tooltip, "only tooltip restores");
        assert!(state.error.is_some());
    }

    #[test]
    fn dock_switch_key_saves_preserve_comments_and_create_defaults() {
        let dir = temp_dir("docksave");
        let dock = dir.join("dock.jsonc");
        std::fs::write(
            &dock,
            r##"{
  // keep this dock comment
  "pinnedApps": [{ "id": "org.example.App" }],
  "dots": {
    // the dots comment
    "show": true
  },
  "tooltip": { "enabled": true },
  "future": 7
}
"##,
        )
        .unwrap();
        save_dock_key_with(&RealFs, &dock, "dots.show", &Value::Bool(false)).unwrap();
        let text = std::fs::read_to_string(&dock).unwrap();
        assert!(text.contains("// keep this dock comment"));
        assert!(text.contains("// the dots comment"));
        assert!(text.contains("\"pinnedApps\": [{ \"id\": \"org.example.App\" }]"));
        assert!(text.contains("\"future\": 7"));
        assert!(text.contains("\"show\": false"));
        assert!(text.contains("\"enabled\": true"));

        let fresh = dir.join("fresh.jsonc");
        save_dock_key_with(&RealFs, &fresh, "tooltip.enabled", &Value::Bool(false)).unwrap();
        let fresh_text = std::fs::read_to_string(&fresh).unwrap();
        assert!(fresh_text.contains("\"pinnedApps\""));
        assert!(fresh_text.contains("\"show\": true"));
        assert!(fresh_text.contains("\"enabled\": false"));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn dock_switch_jobs_report_saved_values() {
        let dir = temp_dir("dockjob");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let first = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::Dots {
                generation: 7,
                value: false,
            },
        );
        assert_eq!(first.generation, 7);
        assert_eq!(first.outcome, Outcome::Saved(Saved::Dots(false)));
        let second = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::Tooltip {
                generation: 8,
                value: false,
            },
        );
        assert_eq!(second.generation, 8);
        assert_eq!(second.outcome, Outcome::Saved(Saved::Tooltip(false)));
        let text = std::fs::read_to_string(&dock).unwrap();
        assert!(text.contains("\"show\": false"));
        assert!(text.contains("\"enabled\": false"));
        assert!(text.contains("\"pinnedApps\""));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn theme_and_glass_jobs_write_dock_keys_and_preserve_comments() {
        let dir = temp_dir("docktheme");
        let dock = dir.join("dock.jsonc");
        std::fs::write(
            &dock,
            r##"{
  // keep this dock comment
  "theme": "dark",
  "style": {
    // the style comment
    "glass": false,
    "blur": false
  },
  "future": 7
}
"##,
        )
        .unwrap();
        let theme = run_job_with(
            &RealFs,
            Some(&dock),
            None,
            Job::Theme {
                generation: 1,
                value: true,
            },
        );
        assert_eq!(theme.outcome, Outcome::Saved(Saved::Theme(true)));
        let glass = run_job_with(
            &RealFs,
            Some(&dock),
            None,
            Job::Glass {
                generation: 2,
                value: true,
            },
        );
        assert_eq!(glass.outcome, Outcome::Saved(Saved::Glass(true)));
        let text = std::fs::read_to_string(&dock).unwrap();
        assert!(text.contains("// keep this dock comment"));
        assert!(text.contains("// the style comment"));
        assert!(text.contains("\"theme\": \"light\""));
        assert!(text.contains("\"glass\": true"));
        assert!(text.contains("\"blur\": false"));
        assert!(text.contains("\"future\": 7"));

        let fresh = dir.join("fresh.jsonc");
        let fresh_job = run_job_with(
            &RealFs,
            Some(&fresh),
            None,
            Job::Theme {
                generation: 3,
                value: false,
            },
        );
        assert_eq!(fresh_job.outcome, Outcome::Saved(Saved::Theme(false)));
        let fresh_text = std::fs::read_to_string(&fresh).unwrap();
        assert!(fresh_text.contains("\"theme\": \"dark\""));
        assert!(fresh_text.contains("\"pinnedApps\""));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn glass_off_also_clears_blur() {
        let dir = temp_dir("dockglassoff");
        let dock = dir.join("dock.jsonc");
        std::fs::write(&dock, r#"{"style":{"glass":true,"blur":true}}"#).unwrap();
        let job = run_job_with(
            &RealFs,
            Some(&dock),
            None,
            Job::Glass {
                generation: 1,
                value: false,
            },
        );
        assert_eq!(job.outcome, Outcome::Saved(Saved::Glass(false)));
        let text = std::fs::read_to_string(&dock).unwrap();
        let value: Value = serde_json::from_str(&jsonc::normalize(&text)).unwrap();
        assert_eq!(value["style"]["glass"], Value::Bool(false));
        assert_eq!(value["style"]["blur"], Value::Bool(false));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn queued_actions_send_one_generation_numbered_job_each() {
        let mut state = app();
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        state.choose_monitor_mode(omn_config::Mode::Selected);
        state.toggle_thick_borders();
        state.choose_language("es");
        state.toggle_dots();
        state.toggle_tooltip();
        state.toggle_light_theme();
        state.toggle_glass();
        state.toggle_bar_light_theme();
        state.toggle_bar_glass();
        let jobs: Vec<Job> = receiver.try_iter().collect();
        assert_eq!(jobs.len(), 9);
        for (index, job) in jobs.iter().enumerate() {
            assert_eq!(job.generation(), index as u64 + 1);
        }
        assert!(matches!(jobs[0], Job::Monitors { .. }));
        assert!(matches!(jobs[1], Job::ThickBorders { value: false, .. }));
        assert!(matches!(jobs[2], Job::Language { ref value, .. } if value == "es"));
        assert!(matches!(jobs[3], Job::Dots { value: false, .. }));
        assert!(matches!(jobs[4], Job::Tooltip { value: false, .. }));
        assert!(matches!(jobs[5], Job::Theme { value: true, .. }));
        assert!(matches!(jobs[6], Job::Glass { value: true, .. }));
        assert!(matches!(jobs[7], Job::BarTheme { value: true, .. }));
        assert!(matches!(jobs[8], Job::BarGlass { value: false, .. }));
    }

    #[test]
    fn watcher_ignores_own_writes_and_detects_external_edits() {
        let dir = temp_dir("watcher");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(
            &dock,
            r#"{"monitors":{"mode":"all","selected":[]}}"#,
        )
        .unwrap();
        std::fs::write(
            &bar,
            r#"{"thick_borders":true,"language":"auto","monitors":{"mode":"all","selected":[]}}"#,
        )
        .unwrap();
        let mut watcher = Watcher::new(Some(dock.clone()), Some(bar.clone()));
        assert!(watcher.poll().is_none());
        // Our own save followed by reset_stamps is not an external edit.
        save_monitors_with(&RealFs, &dock, &bar, &selected(&["DP-1"])).unwrap();
        watcher.reset_stamps();
        assert!(watcher.poll().is_none());
        // An external edit changes the stamp and is reported.
        std::thread::sleep(Duration::from_millis(5));
        let external = r#"{"monitors":{"mode":"selected","selected":["HDMI-A-1"]},"dots":{"show":false},"tooltip":{"enabled":false}}"#;
        std::fs::write(&dock, external).unwrap();
        let state = watcher.poll().expect("the external edit is seen");
        assert_eq!(state.monitors.selected, vec!["HDMI-A-1"]);
        assert!(!state.dots && !state.tooltip);
        assert!(state.warnings.is_empty());
        assert!(watcher.poll().is_none());
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }


    #[test]
    fn bar_theme_and_glass_jobs_write_bar_keys_and_preserve_comments() {
        let dir = temp_dir("barthemeworker");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(
            &bar,
            r##"{
  // keep this bar comment
  "thick_borders": true,
  "language": "auto",
  "theme": "dark",
  "style": {
    // glass comment
    "glass": true
  },
  "future": 7
}
"##,
        )
        .unwrap();
        let theme = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::BarTheme {
                generation: 1,
                value: true,
            },
        );
        assert_eq!(theme.outcome, Outcome::Saved(Saved::BarTheme(true)));
        let glass = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::BarGlass {
                generation: 2,
                value: false,
            },
        );
        assert_eq!(glass.outcome, Outcome::Saved(Saved::BarGlass(false)));
        let text = std::fs::read_to_string(&bar).unwrap();
        assert!(text.contains("// keep this bar comment"));
        assert!(text.contains("// glass comment"));
        assert!(text.contains("\"theme\": \"light\""));
        assert!(text.contains("\"glass\": false"));
        assert!(text.contains("\"future\": 7"));

        let legacy = dir.join("legacy.jsonc");
        std::fs::write(&legacy, r#"{"language":"auto"}"#).unwrap();
        let inserted = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&legacy),
            Job::BarGlass {
                generation: 3,
                value: false,
            },
        );
        assert_eq!(inserted.outcome, Outcome::Saved(Saved::BarGlass(false)));
        let value: Value =
            serde_json::from_str(&jsonc::normalize(&std::fs::read_to_string(&legacy).unwrap()))
                .unwrap();
        assert_eq!(value["style"]["glass"], Value::Bool(false));

        let fresh = dir.join("fresh.jsonc");
        let fresh_job = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&fresh),
            Job::BarTheme {
                generation: 4,
                value: true,
            },
        );
        assert_eq!(fresh_job.outcome, Outcome::Saved(Saved::BarTheme(true)));
        let fresh_text = std::fs::read_to_string(&fresh).unwrap();
        assert!(fresh_text.contains("\"theme\": \"light\""));
        assert!(fresh_text.contains("\"thick_borders\""));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn external_refresh_keeps_a_newer_local_generation_and_updates_an_idle_window() {
        let mut state = app();
        state.choose_monitor_mode(omn_config::Mode::Selected);
        assert_eq!(state.generation, 1);
        let external = DiskState {
            monitors: selected(&["DP-9"]),
            thick_borders: false,
            language: "es".to_owned(),
            dots: false,
            tooltip: false,
            light_theme: true,
            glass: true,
            bar_light_theme: true,
            bar_glass: false,
            warnings: Vec::new(),
        };
        // A watcher read from before the press (generation 0) must not clobber the local choice.
        assert!(!state.apply_external(&external, 0));
        assert_eq!(state.monitors.mode, omn_config::Mode::Selected);
        assert!(state.monitors.selected.is_empty());
        // A read at the current generation updates the displayed and saved values.
        assert!(state.apply_external(&external, 1));
        assert_eq!(state.monitors.selected, vec!["DP-9"]);
        assert!(!state.thick_borders);
        assert_eq!(state.language, "es");
        assert!(state.light_theme && state.glass);
        assert!(state.saved_light_theme && state.saved_glass);
        assert!(state.bar_light_theme && !state.bar_glass);
        assert!(state.saved_bar_light_theme && !state.saved_bar_glass);
        assert!(state.error.is_none());
    }

    #[test]
    fn opening_with_an_unavailable_language_never_queues_a_save() {
        let mut state = crate::app::App::from_parts(
            vec![DisplayInfo {
                name: Some("DP-1".to_owned()),
                primary: true,
                width: 1920,
                height: 1080,
                scale: 1.0,
            }],
            Monitors::default(),
            true,
            "fr".to_owned(),
            catalogs(),
        );
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        assert_eq!(state.language, "fr");
        assert!(receiver.try_recv().is_err(), "opening queues no write");
    }
}
