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

use omn_config::{
    BluetoothSettings, EffectMode, Effects, Monitors, ProfileStore, SurfaceEffects, defaults,
    legacy_mode, parse_effects, set_path, validate_downloads_dir, validate_opener, write_atomic,
};
use omn_theme::jsonc;
use rune::AppHandle;
use serde_json::Value;

use crate::app::{
    App, DiskState, bar_settings_path, dock_config_path, profile_path,
    read_disk_from_paths_with_profiles,
};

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
    Bluetooth,
    Effects,
    ProfileAdd,
    ProfileUpdate,
    ProfileDelete,
    ProfileApply,
    ProfileUnapply,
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
    Effects {
        generation: u64,
        effects: Effects,
    },
    Bluetooth {
        generation: u64,
        value: BluetoothSettings,
    },
    ProfileAdd {
        generation: u64,
        name: String,
        effects: Effects,
    },
    ProfileUpdate {
        generation: u64,
        name: String,
        effects: Effects,
    },
    ProfileDelete {
        generation: u64,
        name: String,
    },
    ProfileApply {
        generation: u64,
        name: String,
    },
    ProfileUnapply {
        generation: u64,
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
            | Job::BarGlass { generation, .. }
            | Job::Effects { generation, .. }
            | Job::Bluetooth { generation, .. }
            | Job::ProfileAdd { generation, .. }
            | Job::ProfileUpdate { generation, .. }
            | Job::ProfileDelete { generation, .. }
            | Job::ProfileApply { generation, .. }
            | Job::ProfileUnapply { generation, .. } => *generation,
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
    Effects(Effects),
    Profiles(ProfileStore),
    Bluetooth(BluetoothSettings),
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
                "omn-settings-app: could not roll back {}: {rollback_err}",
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
    let blur = if value {
        glass
    } else {
        set_path(&glass, "style.blur", &Value::Bool(false))
            .ok_or_else(|| SaveError::at(path, "could not edit `style.blur`"))?
    };
    let mode = if value { "auto" } else { "opaque" };
    let edited = set_path(
        &blur,
        "effects.dock.mode",
        &Value::String(mode.to_owned()),
    )
    .ok_or_else(|| SaveError::at(path, "could not edit `effects.dock.mode`"))?;
    validate_object(&edited, path)?;
    fs.write_atomic(path, &edited)
        .map_err(|err| SaveError::at(path, err.to_string()))
}

fn surface_value(surface: SurfaceEffects) -> Value {
    serde_json::json!({
        "mode": surface.mode.as_str(),
        "opacity": surface.opacity,
        "radius": surface.radius,
        "border": surface.border,
        "blur_sigma": surface.blur_sigma,
        "frost": surface.frost,
    })
}

fn edit_effects_bar(text: &str, effects: Effects, path: &Path) -> Result<String, SaveError> {
    let bar = set_path(text, "effects.bar", &surface_value(effects.bar))
        .ok_or_else(|| SaveError::at(path, "could not edit `effects.bar`"))?;
    let edited = set_path(&bar, "effects.popups", &surface_value(effects.popups))
        .ok_or_else(|| SaveError::at(path, "could not edit `effects.popups`"))?;
    validate_object(&edited, path)?;
    Ok(edited)
}

fn edit_effects_dock(text: &str, effects: Effects, path: &Path) -> Result<String, SaveError> {
    let edited = set_path(text, "effects.dock", &surface_value(effects.dock))
        .ok_or_else(|| SaveError::at(path, "could not edit `effects.dock`"))?;
    validate_object(&edited, path)?;
    Ok(edited)
}

struct Change<'a> {
    path: &'a Path,
    previous: Option<String>,
    edited: String,
}

fn commit_changes(fs: &impl Fs, changes: &[Change<'_>]) -> Result<(), SaveError> {
    for (index, change) in changes.iter().enumerate() {
        if let Err(err) = fs.write_atomic(change.path, &change.edited) {
            for done in changes[..index].iter().rev() {
                let rollback = match &done.previous {
                    Some(previous) => fs.write_atomic(done.path, previous),
                    None => fs.remove_file(done.path),
                };
                if let Err(rollback_err) = rollback {
                    eprintln!(
                        "omn-settings-app: could not roll back {}: {rollback_err}",
                        done.path.display()
                    );
                }
            }
            return Err(SaveError::at(change.path, err.to_string()));
        }
    }
    Ok(())
}

fn save_effects_with(
    fs: &impl Fs,
    dock: &Path,
    bar: &Path,
    effects: Effects,
) -> Result<(), SaveError> {
    let dock_previous = read_previous(fs, dock)?;
    let bar_previous = read_previous(fs, bar)?;
    let dock_edited = edit_effects_dock(
        dock_previous.as_deref().unwrap_or(defaults::DOCK),
        effects,
        dock,
    )?;
    let bar_edited = edit_effects_bar(
        bar_previous.as_deref().unwrap_or(defaults::BAR_SETTINGS),
        effects,
        bar,
    )?;
    commit_changes(
        fs,
        &[
            Change {
                path: dock,
                previous: dock_previous,
                edited: dock_edited,
            },
            Change {
                path: bar,
                previous: bar_previous,
                edited: bar_edited,
            },
        ],
    )
}

fn load_profile_store(
    fs: &impl Fs,
    path: &Path,
) -> Result<(ProfileStore, Option<String>), SaveError> {
    let previous = read_previous(fs, path)?;
    let store = match &previous {
        None => ProfileStore::default(),
        Some(text) => ProfileStore::parse(text).map_err(|err| SaveError::at(path, err))?,
    };
    Ok((store, previous))
}

fn parse_effects_text(text: &str, path: &Path) -> Result<serde_json::Map<String, Value>, SaveError> {
    let value: Value = serde_json::from_str(&jsonc::normalize(text))
        .map_err(|err| SaveError::at(path, format!("not valid JSON ({err})")))?;
    value
        .as_object()
        .cloned()
        .ok_or_else(|| SaveError::at(path, "the top level is not a JSON object"))
}

fn current_effects(dock_text: &str, bar_text: &str) -> Result<Effects, SaveError> {
    let dock = parse_effects_text(dock_text, Path::new("dock.jsonc"))?;
    let bar = parse_effects_text(bar_text, Path::new("settings.jsonc"))?;
    let dock_style = dock.get("style").and_then(Value::as_object);
    let dock_glass = dock_style
        .and_then(|s| s.get("glass"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let dock_blur = dock_style
        .and_then(|s| s.get("blur"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let dock_mode = if dock_blur {
        EffectMode::Compositor
    } else if dock_glass || dock_blur {
        EffectMode::Auto
    } else {
        EffectMode::Opaque
    };
    let dock_defaults = Effects {
        dock: SurfaceEffects {
            mode: dock_mode,
            ..SurfaceEffects::dock_defaults()
        },
        ..Effects::default()
    };
    let mut warnings = Vec::new();
    let dock_effects = parse_effects(&dock, dock_defaults, &mut warnings).dock;

    let bar_style = bar.get("style").and_then(Value::as_object);
    let bar_glass = bar_style
        .and_then(|s| s.get("glass"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let bar_mode = legacy_mode(Some(bar_glass), None, EffectMode::Auto);
    let bar_defaults = Effects {
        bar: SurfaceEffects {
            mode: bar_mode,
            ..SurfaceEffects::bar_defaults()
        },
        popups: SurfaceEffects {
            mode: bar_mode,
            ..SurfaceEffects::popups_defaults()
        },
        ..Effects::default()
    };
    let parsed_bar = parse_effects(&bar, bar_defaults, &mut Vec::new());
    Ok(Effects {
        bar: parsed_bar.bar,
        popups: parsed_bar.popups,
        dock: dock_effects,
    })
}

fn save_bar_glass_with(
    fs: &impl Fs,
    path: &Path,
    value: bool,
) -> Result<(), SaveError> {
    let previous = read_previous(fs, path)?;
    let text = previous.as_deref().unwrap_or(defaults::BAR_SETTINGS);
    let mut edited = set_path(text, "style.glass", &Value::Bool(value))
        .ok_or_else(|| SaveError::at(path, "could not edit `style.glass`"))?;
    let mode = if value { "auto" } else { "opaque" };
    for surface in ["bar", "popups"] {
        edited = set_path(
            &edited,
            &format!("effects.{surface}.mode"),
            &Value::String(mode.to_owned()),
        )
        .ok_or_else(|| SaveError::at(path, format!("could not edit `effects.{surface}.mode`")))?;
    }
    validate_object(&edited, path)?;
    fs.write_atomic(path, &edited).map_err(|err| SaveError::at(path, err.to_string()))
}

pub(crate) fn save_bluetooth_with(
    fs: &impl Fs,
    path: &Path,
    value: &BluetoothSettings,
) -> Result<(), SaveError> {
    let downloads = validate_downloads_dir(&value.downloads_dir)
        .map_err(|why| SaveError::at(path, format!("`bluetooth.downloads_dir`: {why}")))?;
    let opener = validate_opener(&value.opener)
        .map_err(|why| SaveError::at(path, format!("`bluetooth.opener`: {why}")))?;
    let previous = read_previous(fs, path)?;
    let text = previous.as_deref().unwrap_or(defaults::BAR_SETTINGS);
    let with_downloads = set_path(
        text,
        "bluetooth.downloads_dir",
        &Value::String(downloads),
    )
    .ok_or_else(|| SaveError::at(path, "could not edit `bluetooth.downloads_dir`"))?;
    let edited = set_path(
        &with_downloads,
        "bluetooth.opener",
        &Value::String(opener),
    )
    .ok_or_else(|| SaveError::at(path, "could not edit `bluetooth.opener`"))?;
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

#[allow(dead_code)]
fn run_job_with(
    fs: &impl Fs,
    dock: Option<&Path>,
    bar: Option<&Path>,
    job: Job,
) -> Completion {
    run_job_with_paths(fs, dock, bar, None, job)
}

fn run_job_with_paths(
    fs: &impl Fs,
    dock: Option<&Path>,
    bar: Option<&Path>,
    profiles: Option<&Path>,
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
                Some(bar) => save_bar_glass_with(fs, bar, value)
                    .map(|()| Saved::BarGlass(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::BarGlass, result)
        }
        Job::Bluetooth { value, .. } => {
            let result = match bar {
                Some(bar) => save_bluetooth_with(fs, bar, &value)
                    .map(|()| Saved::Bluetooth(value)),
                None => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Bluetooth, result)
        }
        Job::Effects { effects, .. } => {
            let result = match (dock, bar) {
                (Some(dock), Some(bar)) => save_effects_with(fs, dock, bar, effects)
                    .map(|()| Saved::Effects(effects)),
                _ => Err(SaveError::plain(
                    "no settings paths available (HOME is not set)",
                )),
            };
            (JobKind::Effects, result)
        }
        Job::ProfileAdd { name, effects, .. } => {
            let result = match profiles {
                Some(profiles) => (|| {
                    let (mut store, previous) = load_profile_store(fs, profiles)?;
                    let added = store
                        .add_profile(&name, effects)
                        .map_err(|err| SaveError::at(profiles, err.to_string()))?;
                    let _ = added;
                    commit_changes(
                        fs,
                        &[Change {
                            path: profiles,
                            previous,
                            edited: store.render(),
                        }],
                    )?;
                    Ok(Saved::Profiles(store))
                })(),
                None => Err(SaveError::plain(
                    "no profile path available (HOME is not set)",
                )),
            };
            (JobKind::ProfileAdd, result)
        }
        Job::ProfileUpdate { name, effects, .. } => {
            let result = match profiles {
                Some(profiles) => (|| {
                    let (mut store, previous) = load_profile_store(fs, profiles)?;
                    store
                        .update_profile(&name, effects)
                        .map_err(|err| SaveError::at(profiles, err.to_string()))?;
                    commit_changes(
                        fs,
                        &[Change {
                            path: profiles,
                            previous,
                            edited: store.render(),
                        }],
                    )?;
                    Ok(Saved::Profiles(store))
                })(),
                None => Err(SaveError::plain(
                    "no profile path available (HOME is not set)",
                )),
            };
            (JobKind::ProfileUpdate, result)
        }
        Job::ProfileDelete { name, .. } => {
            let result = match profiles {
                Some(profiles) => (|| {
                    let (mut store, previous) = load_profile_store(fs, profiles)?;
                    store
                        .delete_profile(&name)
                        .map_err(|err| SaveError::at(profiles, err.to_string()))?;
                    commit_changes(
                        fs,
                        &[Change {
                            path: profiles,
                            previous,
                            edited: store.render(),
                        }],
                    )?;
                    Ok(Saved::Profiles(store))
                })(),
                None => Err(SaveError::plain(
                    "no profile path available (HOME is not set)",
                )),
            };
            (JobKind::ProfileDelete, result)
        }
        Job::ProfileApply { name, .. } => {
            let result = match (dock, bar, profiles) {
                (Some(dock), Some(bar), Some(profiles)) => (|| {
                    let (mut store, profile_previous) = load_profile_store(fs, profiles)?;
                    let dock_previous = read_previous(fs, dock)?;
                    let bar_previous = read_previous(fs, bar)?;
                    let current = current_effects(
                        dock_previous.as_deref().unwrap_or(defaults::DOCK),
                        bar_previous.as_deref().unwrap_or(defaults::BAR_SETTINGS),
                    )?;
                    let next = store
                        .apply(&name, current)
                        .map_err(|err| SaveError::at(profiles, err.to_string()))?;
                    let dock_edited = edit_effects_dock(
                        dock_previous.as_deref().unwrap_or(defaults::DOCK),
                        next,
                        dock,
                    )?;
                    let bar_edited = edit_effects_bar(
                        bar_previous.as_deref().unwrap_or(defaults::BAR_SETTINGS),
                        next,
                        bar,
                    )?;
                    commit_changes(
                        fs,
                        &[
                            Change {
                                path: dock,
                                previous: dock_previous,
                                edited: dock_edited,
                            },
                            Change {
                                path: bar,
                                previous: bar_previous,
                                edited: bar_edited,
                            },
                            Change {
                                path: profiles,
                                previous: profile_previous,
                                edited: store.render(),
                            },
                        ],
                    )?;
                    Ok(Saved::Profiles(store))
                })(),
                _ => Err(SaveError::plain(
                    "no profile/settings paths available (HOME is not set)",
                )),
            };
            (JobKind::ProfileApply, result)
        }
        Job::ProfileUnapply { .. } => {
            let result = match (dock, bar, profiles) {
                (Some(dock), Some(bar), Some(profiles)) => (|| {
                    let (mut store, profile_previous) = load_profile_store(fs, profiles)?;
                    let Some(base) = store.unapply() else {
                        return Ok(Saved::Profiles(store));
                    };
                    let dock_previous = read_previous(fs, dock)?;
                    let bar_previous = read_previous(fs, bar)?;
                    let dock_edited = edit_effects_dock(
                        dock_previous.as_deref().unwrap_or(defaults::DOCK),
                        base,
                        dock,
                    )?;
                    let bar_edited = edit_effects_bar(
                        bar_previous.as_deref().unwrap_or(defaults::BAR_SETTINGS),
                        base,
                        bar,
                    )?;
                    commit_changes(
                        fs,
                        &[
                            Change {
                                path: dock,
                                previous: dock_previous,
                                edited: dock_edited,
                            },
                            Change {
                                path: bar,
                                previous: bar_previous,
                                edited: bar_edited,
                            },
                            Change {
                                path: profiles,
                                previous: profile_previous,
                                edited: store.render(),
                            },
                        ],
                    )?;
                    Ok(Saved::Profiles(store))
                })(),
                _ => Err(SaveError::plain(
                    "no profile/settings paths available (HOME is not set)",
                )),
            };
            (JobKind::ProfileUnapply, result)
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
    run_job_with_paths(
        &RealFs,
        dock_config_path().as_deref(),
        bar_settings_path().as_deref(),
        profile_path().as_deref(),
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
    profiles: Option<PathBuf>,
    last_dock: Stamp,
    last_bar: Stamp,
    last_profiles: Stamp,
}

impl Watcher {
    #[allow(dead_code)]
    pub(crate) fn new(dock: Option<PathBuf>, bar: Option<PathBuf>) -> Self {
        Self::new_with_profiles(dock, bar, None)
    }

    pub(crate) fn new_with_profiles(
        dock: Option<PathBuf>,
        bar: Option<PathBuf>,
        profiles: Option<PathBuf>,
    ) -> Self {
        let last_dock = stamp(dock.as_deref());
        let last_bar = stamp(bar.as_deref());
        let last_profiles = stamp(profiles.as_deref());
        Self {
            dock,
            bar,
            profiles,
            last_dock,
            last_bar,
            last_profiles,
        }
    }

    /// Forget what the last stamp was after our own write, so the save does not wake the watcher.
    pub(crate) fn reset_stamps(&mut self) {
        self.last_dock = stamp(self.dock.as_deref());
        self.last_bar = stamp(self.bar.as_deref());
        self.last_profiles = stamp(self.profiles.as_deref());
    }

    /// Return the newly read disk state when any watched file's stamp moved since the last
    /// poll, or `None` when nothing changed.
    pub(crate) fn poll(&mut self) -> Option<DiskState> {
        let dock = stamp(self.dock.as_deref());
        let bar = stamp(self.bar.as_deref());
        let profiles = stamp(self.profiles.as_deref());
        if dock == self.last_dock && bar == self.last_bar && profiles == self.last_profiles {
            return None;
        }
        self.last_dock = dock;
        self.last_bar = bar;
        self.last_profiles = profiles;
        Some(read_disk_from_paths_with_profiles(
            self.dock.as_deref(),
            self.bar.as_deref(),
            self.profiles.as_deref(),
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
    let profiles = profile_path();
    let handle = handle.clone();
    std::thread::spawn(move || {
        let mut watcher = Watcher::new_with_profiles(dock.clone(), bar.clone(), profiles.clone());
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
                        let state = read_disk_from_paths_with_profiles(
                            dock.as_deref(),
                            bar.as_deref(),
                            profiles.as_deref(),
                        );
                        for warning in &state.warnings {
                            eprintln!("omn-settings-app: {warning}");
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
                            eprintln!("omn-settings-app: {warning}");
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
            "omn-settings-app-{name}-{}",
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
        assert!(matches!(
            jobs[6],
            Job::Effects { effects, .. } if effects.dock.mode == omn_config::EffectMode::Auto
        ));
        assert!(matches!(jobs[7], Job::BarTheme { value: true, .. }));
        assert!(matches!(
            jobs[8],
            Job::Effects { effects, .. } if effects.bar.mode == omn_config::EffectMode::Opaque
        ));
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
        let mut external_effects = omn_config::Effects::default();
        external_effects.bar.mode = omn_config::EffectMode::Opaque;
        external_effects.popups.mode = omn_config::EffectMode::Opaque;
        external_effects.dock.mode = omn_config::EffectMode::Auto;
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
            effects: external_effects,
            profiles: omn_config::ProfileStore::default(),
            bluetooth: BluetoothSettings::default(),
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
    fn effect_value(text: &str) -> Value {
        serde_json::from_str(&jsonc::normalize(text)).expect("valid JSON")
    }

    fn effects_with_opacity(opacity: f32, mode: omn_config::EffectMode) -> omn_config::Effects {
        let mut effects = omn_config::Effects::default();
        effects.bar.mode = mode;
        effects.bar.opacity = opacity;
        effects.popups.mode = mode;
        effects.popups.opacity = opacity;
        effects.dock.mode = mode;
        effects.dock.opacity = opacity;
        effects
    }

    #[test]
    fn effects_job_updates_both_files_and_creates_defaults() {
        let dir = temp_dir("effectsjob");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let profiles = dir.join("profiles.jsonc");
        std::fs::write(
            &dock,
            r##"{
  // dock comment
  "style": { "glass": false, "blur": false },
  "future": 1
}
"##,
        )
        .unwrap();
        std::fs::write(
            &bar,
            r##"{
  // bar comment
  "style": { "glass": true },
  "future": 2
}
"##,
        )
        .unwrap();
        let effects = effects_with_opacity(0.7, omn_config::EffectMode::Simulated);
        let job = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::Effects {
                generation: 1,
                effects,
            },
        );
        assert_eq!(job.outcome, Outcome::Saved(Saved::Effects(effects)));
        let dock_text = std::fs::read_to_string(&dock).unwrap();
        let bar_text = std::fs::read_to_string(&bar).unwrap();
        assert!(dock_text.contains("// dock comment"), "{dock_text}");
        assert!(bar_text.contains("// bar comment"), "{bar_text}");
        assert_eq!(effect_value(&dock_text)["effects"]["dock"]["mode"], "simulated");
        assert!(
            (effect_value(&dock_text)["effects"]["dock"]["opacity"]
                .as_f64()
                .unwrap()
                - 0.7)
                .abs()
                < 1e-6
        );
        assert_eq!(effect_value(&bar_text)["effects"]["bar"]["mode"], "simulated");
        assert!(
            (effect_value(&bar_text)["effects"]["popups"]["opacity"]
                .as_f64()
                .unwrap()
                - 0.7)
                .abs()
                < 1e-6
        );
        assert_eq!(effect_value(&dock_text)["future"], 1);
        assert_eq!(effect_value(&bar_text)["future"], 2);

        let fresh_dir = temp_dir("effectsjobfresh");
        let fresh_dock = fresh_dir.join("dock.jsonc");
        let fresh_bar = fresh_dir.join("settings.jsonc");
        let fresh = run_job_with_paths(
            &RealFs,
            Some(&fresh_dock),
            Some(&fresh_bar),
            Some(&fresh_dir.join("profiles.jsonc")),
            Job::Effects {
                generation: 2,
                effects,
            },
        );
        assert_eq!(fresh.outcome, Outcome::Saved(Saved::Effects(effects)));
        assert!(std::fs::read_to_string(&fresh_dock).unwrap().contains("pinnedApps"));
        assert!(std::fs::read_to_string(&fresh_bar).unwrap().contains("thick_borders"));
        std::fs::remove_dir_all(&dir).unwrap_or(());
        std::fs::remove_dir_all(&fresh_dir).unwrap_or(());
    }

    #[test]
    fn profiles_add_update_apply_unapply_and_delete_round_trip() {
        let dir = temp_dir("profilesrun");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let profiles = dir.join("profiles.jsonc");
        let base = effects_with_opacity(0.4, omn_config::EffectMode::Auto);
        let night = effects_with_opacity(0.8, omn_config::EffectMode::Simulated);
        let day = effects_with_opacity(0.6, omn_config::EffectMode::Compositor);

        let setup = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::Effects {
                generation: 1,
                effects: base,
            },
        );
        assert_eq!(setup.outcome, Outcome::Saved(Saved::Effects(base)));

        let add = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileAdd {
                generation: 2,
                name: " Night ".to_owned(),
                effects: night,
            },
        );
        match add.outcome {
            Outcome::Saved(Saved::Profiles(store)) => {
                assert_eq!(store.profiles.len(), 1);
                assert_eq!(store.profiles[0].name, "Night");
                assert_eq!(store.active, None);
            }
            other => panic!("unexpected add outcome: {other:?}"),
        }

        let apply = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileApply {
                generation: 3,
                name: "Night".to_owned(),
            },
        );
        match apply.outcome {
            Outcome::Saved(Saved::Profiles(store)) => {
                assert_eq!(store.active.as_deref(), Some("Night"));
                assert_eq!(store.base, Some(base));
            }
            other => panic!("unexpected apply outcome: {other:?}"),
        }
        assert_eq!(
            effect_value(&std::fs::read_to_string(&dock).unwrap())["effects"]["dock"]["mode"],
            "simulated"
        );
        let bar_after = effect_value(&std::fs::read_to_string(&bar).unwrap());
        assert!(
            (bar_after["effects"]["bar"]["opacity"]
                .as_f64()
                .unwrap()
                - 0.8)
                .abs()
                < 1e-6
        );

        let update = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileUpdate {
                generation: 4,
                name: "Night".to_owned(),
                effects: day,
            },
        );
        match update.outcome {
            Outcome::Saved(Saved::Profiles(store)) => {
                assert_eq!(store.profile("Night"), Some(&day));
                assert_eq!(store.base, Some(base), "update keeps the base");
            }
            other => panic!("unexpected update outcome: {other:?}"),
        }

        let add_day = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileAdd {
                generation: 5,
                name: "Day".to_owned(),
                effects: day,
            },
        );
        assert!(matches!(add_day.outcome, Outcome::Saved(Saved::Profiles(_))));
        let delete_active = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileDelete {
                generation: 6,
                name: "Night".to_owned(),
            },
        );
        assert!(matches!(
            delete_active.outcome,
            Outcome::Failed {
                kind: JobKind::ProfileDelete,
                ..
            }
        ));

        let unapply = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileUnapply { generation: 7 },
        );
        match unapply.outcome {
            Outcome::Saved(Saved::Profiles(store)) => {
                assert_eq!(store.active, None);
                assert_eq!(store.base, None);
                assert_eq!(store.profiles.len(), 2);
            }
            other => panic!("unexpected unapply outcome: {other:?}"),
        }
        let dock_after = effect_value(&std::fs::read_to_string(&dock).unwrap());
        let bar_after = effect_value(&std::fs::read_to_string(&bar).unwrap());
        assert!(
            (dock_after["effects"]["dock"]["opacity"]
                .as_f64()
                .unwrap()
                - 0.4)
                .abs()
                < 1e-6
        );
        assert!(
            (bar_after["effects"]["bar"]["opacity"]
                .as_f64()
                .unwrap()
                - 0.4)
                .abs()
                < 1e-6
        );

        let delete_day = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileDelete {
                generation: 8,
                name: "Day".to_owned(),
            },
        );
        match delete_day.outcome {
            Outcome::Saved(Saved::Profiles(store)) => {
                assert_eq!(store.profile("Day"), None);
                assert_eq!(store.profiles.len(), 1);
            }
            other => panic!("unexpected delete outcome: {other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn profile_apply_rolls_back_the_first_config_when_the_second_write_fails() {
        let dir = temp_dir("profilerollback");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let profiles = dir.join("profiles.jsonc");
        let base = effects_with_opacity(0.4, omn_config::EffectMode::Auto);
        let night = effects_with_opacity(0.8, omn_config::EffectMode::Simulated);
        run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::Effects {
                generation: 1,
                effects: base,
            },
        );
        run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileAdd {
                generation: 2,
                name: "Night".to_owned(),
                effects: night,
            },
        );
        let dock_before = std::fs::read_to_string(&dock).unwrap();
        let bar_before = std::fs::read_to_string(&bar).unwrap();
        let profiles_before = std::fs::read_to_string(&profiles).unwrap();
        let fs = FaultFs { fail: bar.clone() };
        let completion = run_job_with_paths(
            &fs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileApply {
                generation: 3,
                name: "Night".to_owned(),
            },
        );
        assert!(matches!(
            completion.outcome,
            Outcome::Failed {
                kind: JobKind::ProfileApply,
                ..
            }
        ));
        assert_eq!(std::fs::read_to_string(&dock).unwrap(), dock_before);
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), bar_before);
        assert_eq!(
            std::fs::read_to_string(&profiles).unwrap(),
            profiles_before,
            "profile store is untouched when a config write fails"
        );
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn unapply_with_no_active_profile_is_a_noop() {
        let dir = temp_dir("profileunapplynoop");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let profiles = dir.join("profiles.jsonc");
        run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::Effects {
                generation: 1,
                effects: effects_with_opacity(0.4, omn_config::EffectMode::Auto),
            },
        );
        let dock_before = std::fs::read_to_string(&dock).unwrap();
        let bar_before = std::fs::read_to_string(&bar).unwrap();
        let completion = run_job_with_paths(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Some(&profiles),
            Job::ProfileUnapply { generation: 2 },
        );
        assert!(matches!(completion.outcome, Outcome::Saved(Saved::Profiles(store)) if store.active.is_none()));
        assert_eq!(std::fs::read_to_string(&dock).unwrap(), dock_before);
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), bar_before);
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn watcher_observes_profile_file_changes() {
        let dir = temp_dir("profilewatcher");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let profiles = dir.join("profiles.jsonc");
        std::fs::write(&dock, r#"{"effects":{"dock":{"mode":"opaque"}}}"#).unwrap();
        std::fs::write(&bar, r#"{"effects":{"bar":{"mode":"opaque"}}}"#).unwrap();
        let mut store = ProfileStore::default();
        store
            .add_profile("Night", effects_with_opacity(0.8, omn_config::EffectMode::Simulated))
            .unwrap();
        std::fs::write(&profiles, store.render()).unwrap();
        let mut watcher = Watcher::new_with_profiles(
            Some(dock.clone()),
            Some(bar.clone()),
            Some(profiles.clone()),
        );
        assert!(watcher.poll().is_none());
        std::thread::sleep(Duration::from_millis(5));
        store
            .add_profile("Day", effects_with_opacity(0.6, omn_config::EffectMode::Compositor))
            .unwrap();
        std::fs::write(&profiles, store.render()).unwrap();
        let state = watcher.poll().expect("profile edit is observed");
        assert_eq!(state.profiles.profiles.len(), 2);
        assert!(watcher.poll().is_none());
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn bluetooth_job_edits_both_leaves_preserving_comments_and_unknown_keys() {
        let dir = temp_dir("bluetoothjob");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(
            &bar,
            r##"{
  // keep this settings comment
  "thick_borders": true,
  "bluetooth": {
    // downloads comment
    "downloads_dir": "~/Downloads/bluetooth",
    "opener": "nautilus",
    "future": 7
  },
  "unknown": { "x": 1 }
}
"##,
        )
        .unwrap();
        let value = omn_config::BluetoothSettings {
            downloads_dir: "/tmp/in".to_owned(),
            opener: "nautilus --new-window".to_owned(),
        };
        let completion = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::Bluetooth {
                generation: 5,
                value: value.clone(),
            },
        );
        assert_eq!(completion.generation, 5);
        assert_eq!(completion.outcome, Outcome::Saved(Saved::Bluetooth(value)));
        let text = std::fs::read_to_string(&bar).unwrap();
        assert!(text.contains("// keep this settings comment"), "{text}");
        assert!(text.contains("// downloads comment"), "{text}");
        assert!(text.contains("\"downloads_dir\": \"/tmp/in\""), "{text}");
        assert!(text.contains("\"opener\": \"nautilus --new-window\""), "{text}");
        assert!(text.contains("\"future\": 7"), "{text}");
        assert!(text.contains("\"unknown\": { \"x\": 1 }"), "{text}");
        let parsed: Value = serde_json::from_str(&jsonc::normalize(&text)).unwrap();
        assert_eq!(parsed["bluetooth"]["future"], Value::from(7));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn bluetooth_job_creates_the_default_file_when_missing() {
        let dir = temp_dir("bluetoothmissing");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let value = omn_config::BluetoothSettings {
            downloads_dir: "~/Incoming".to_owned(),
            opener: "dolphin".to_owned(),
        };
        let completion = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::Bluetooth {
                generation: 1,
                value: value.clone(),
            },
        );
        assert_eq!(completion.outcome, Outcome::Saved(Saved::Bluetooth(value)));
        let text = std::fs::read_to_string(&bar).unwrap();
        assert!(text.contains("// Bluetooth file transfers."), "{text}");
        assert!(text.contains("\"downloads_dir\": \"~/Incoming\""), "{text}");
        assert!(text.contains("\"opener\": \"dolphin\""), "{text}");
        assert!(text.contains("\"thick_borders\""));
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn malformed_bluetooth_save_leaves_the_file_untouched_and_names_the_path() {
        let dir = temp_dir("bluetoothmalformed");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let broken = "{ not json";
        std::fs::write(&bar, broken).unwrap();
        let completion = run_job_with(
            &RealFs,
            Some(&dock),
            Some(&bar),
            Job::Bluetooth {
                generation: 2,
                value: omn_config::BluetoothSettings::default(),
            },
        );
        assert_eq!(std::fs::read_to_string(&bar).unwrap(), broken);
        match completion.outcome {
            Outcome::Failed {
                kind: JobKind::Bluetooth,
                error,
            } => assert!(error.contains("settings.jsonc"), "{error}"),
            other => panic!("unexpected outcome: {other:?}"),
        }
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn watcher_observes_bluetooth_file_changes() {
        let dir = temp_dir("bluetoothwatcher");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(&bar, r#"{"bluetooth":{"downloads_dir":"~/Downloads/bluetooth","opener":"nautilus"}}"#).unwrap();
        let mut watcher = Watcher::new(Some(dock), Some(bar.clone()));
        assert!(watcher.poll().is_none());
        std::thread::sleep(Duration::from_millis(5));
        std::fs::write(&bar, r#"{"bluetooth":{"downloads_dir":"/tmp/ext","opener":"thunar"}}"#).unwrap();
        let state = watcher.poll().expect("bluetooth edit is observed");
        assert_eq!(state.bluetooth.downloads_dir, "/tmp/ext");
        assert_eq!(state.bluetooth.opener, "thunar");
        assert!(watcher.poll().is_none());
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }
}
