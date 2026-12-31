//! The settings window's state: which page is open, the monitor checklist, the bar preferences
//! and the values last successfully saved.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::Sender;

use omn_config::lang::{CatalogMeta, catalogs, lang_dir};
use omn_config::{
    BluetoothSettings, EffectMode, Effects, Monitors, Mode, ProfileStore, SurfaceEffects,
    legacy_mode, parse_bluetooth, parse_effects, validate_downloads_dir, validate_opener,
};
use omn_theme::jsonc;
use rune::{Key, KeyEvent, TextEdit, Tx};
use serde_json::Value;

use crate::theme::Palette;
use crate::worker::{Completion, Job, JobKind, Outcome, Saved};

/// The window's logical size.
pub(crate) const WIDTH: f32 = 720.0;
pub(crate) const HEIGHT: f32 = 480.0;
/// The sidebar's width.
pub(crate) const SIDEBAR_W: f32 = 190.0;

/// The sidebar pages in order: Bar, Dock, Bluetooth, Effects, then Lens; the window opens on Dock.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    Bar,
    #[default]
    Dock,
    Bluetooth,
    Effects,
    Lens,
}

/// One of the three effect surfaces edited on the Effects page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum EffectSurface {
    Bar,
    Popups,
    Dock,
}

impl EffectSurface {
    pub(crate) fn key(self) -> &'static str {
        match self {
            Self::Bar => "bar",
            Self::Popups => "popups",
            Self::Dock => "dock",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Bar => "Bar",
            Self::Popups => "Popups",
            Self::Dock => "Dock",
        }
    }
}

/// One connected display as captured from Rune's start-up display list.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DisplayInfo {
    pub(crate) name: Option<String>,
    pub(crate) primary: bool,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) scale: f32,
}

impl DisplayInfo {
    pub(crate) fn from_display(display: &rune::Display) -> Self {
        let scale = if display.scale > 0.0 {
            display.scale as f32
        } else {
            1.0
        };
        Self {
            name: display.name.clone(),
            primary: display.primary,
            width: (display.size.0 as f32 / scale).round() as u32,
            height: (display.size.1 as f32 / scale).round() as u32,
            scale,
        }
    }
}

/// One checklist row: a connected display or a stored name that is not currently attached.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MonitorRow {
    pub(crate) name: Option<String>,
    pub(crate) label: String,
    pub(crate) detail: String,
    pub(crate) primary: bool,
    pub(crate) connected: bool,
    pub(crate) unnamed: bool,
    pub(crate) checked: bool,
}

/// One choice in the language dropdown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LangChoice {
    pub(crate) code: String,
    pub(crate) label: String,
    pub(crate) available: bool,
    pub(crate) checked: bool,
}

/// Everything the settings window draws and edits.
pub(crate) struct App {
    pub(crate) page: Page,
    /// The start-up display list, in Rune's order; never refreshed while the window is open.
    pub(crate) displays: Vec<DisplayInfo>,
    /// The displayed monitor selection.
    pub(crate) monitors: Monitors,
    /// The displayed bar preferences.
    pub(crate) thick_borders: bool,
    pub(crate) language: String,
    /// Whether the language dropdown list is open.
    pub(crate) language_open: bool,
    /// The displayed dock preferences.
    pub(crate) dots: bool,
    pub(crate) tooltip: bool,
    /// The dock's palette mode: true selects `"theme": "light"`, false `"dark"`.
    pub(crate) light_theme: bool,
    /// The dock's effective glass style (`style.glass || style.blur`).
    pub(crate) glass: bool,
    /// The bar's palette mode: true selects `"theme": "light"`, false `"dark"`.
    pub(crate) bar_light_theme: bool,
    /// The bar's frosted glass style (`style.glass`, default true).
    pub(crate) bar_glass: bool,
    /// Portable effect settings for bar, popups and dock.
    pub(crate) effects: Effects,
    /// Named effect profile library.
    pub(crate) profiles: ProfileStore,
    /// The new-profile name field on the Effects page.
    pub(crate) profile_name: TextEdit,
    /// The Bluetooth downloads folder and opener drafts on the Bluetooth page.
    pub(crate) bluetooth_downloads: TextEdit,
    pub(crate) bluetooth_opener: TextEdit,
    /// Whether each Bluetooth draft has unsaved edits from the user.
    pub(crate) bluetooth_downloads_dirty: bool,
    pub(crate) bluetooth_opener_dirty: bool,
    /// Discovered catalog metadata (code and display name), in the bar's order.
    pub(crate) catalogs: Vec<CatalogMeta>,
    /// The optional colour overrides from `colors.jsonc`; empty keeps the built-in palette.
    pub(crate) palette: Palette,
    /// The last successfully saved values, restored when a save fails.
    pub(crate) saved_monitors: Monitors,
    pub(crate) saved_thick_borders: bool,
    pub(crate) saved_language: String,
    pub(crate) saved_dots: bool,
    pub(crate) saved_tooltip: bool,
    pub(crate) saved_light_theme: bool,
    pub(crate) saved_glass: bool,
    pub(crate) saved_bar_light_theme: bool,
    pub(crate) saved_bar_glass: bool,
    pub(crate) saved_effects: Effects,
    pub(crate) saved_profiles: ProfileStore,
    pub(crate) saved_bluetooth: BluetoothSettings,
    /// Inline save error, naming the failing path when there is one.
    pub(crate) error: Option<String>,
    /// Monotonic save generation; stale worker completions are ignored.
    pub(crate) generation: u64,
    /// The highest generation whose success was recorded in the saved fields.
    saved_generation: u64,
    /// The channel to the save worker, installed when the window starts.
    jobs: Option<Sender<Job>>,
    /// The generation counter shared with the watcher, bumped on every queued press.
    pub(crate) shared_generation: Arc<AtomicU64>,
}

impl App {
    /// Headless previews and tests construct the state directly.
    pub(crate) fn from_parts(
        displays: Vec<DisplayInfo>,
        monitors: Monitors,
        thick_borders: bool,
        language: String,
        catalogs: Vec<CatalogMeta>,
    ) -> Self {
        Self {
            page: Page::Dock,
            displays,
            saved_monitors: monitors.clone(),
            monitors,
            saved_thick_borders: thick_borders,
            thick_borders,
            saved_language: language.clone(),
            language,
            language_open: false,
            dots: true,
            tooltip: true,
            light_theme: false,
            glass: false,
            bar_light_theme: false,
            bar_glass: true,
            saved_dots: true,
            saved_tooltip: true,
            saved_light_theme: false,
            saved_glass: false,
            saved_bar_light_theme: false,
            saved_bar_glass: true,
            effects: Effects::default(),
            profiles: ProfileStore::default(),
            profile_name: TextEdit::default(),
            bluetooth_downloads: TextEdit::default(),
            bluetooth_opener: TextEdit::default(),
            bluetooth_downloads_dirty: false,
            bluetooth_opener_dirty: false,
            saved_effects: Effects::default(),
            saved_profiles: ProfileStore::default(),
            saved_bluetooth: BluetoothSettings::default(),
            catalogs,
            palette: Palette::default(),
            error: None,
            generation: 0,
            saved_generation: 0,
            jobs: None,
            shared_generation: Arc::new(AtomicU64::new(0)),
        }
    }

    /// Read the saved files and catalog metadata at start-up. This runs before the window exists,
    /// on the start-up path; the UI thread never calls it again.
    pub(crate) fn load(displays: Vec<DisplayInfo>) -> (Self, Vec<String>) {
        let (palette, palette_warnings) = crate::theme::load_palette();
        let (mut app, mut warnings) = Self::load_from_paths_with_profiles(
            displays,
            dock_config_path().as_deref(),
            bar_settings_path().as_deref(),
            profile_path().as_deref(),
            lang_dir(std::env::var_os("OMN_BAR_LANG")).as_deref(),
        );
        app.palette = palette;
        let mut all = palette_warnings;
        all.append(&mut warnings);
        (app, all)
    }

    /// [`Self::load`] over explicit paths, so tests can prove the dock→bar→default precedence
    /// without touching the process environment.
    #[allow(dead_code)]
    pub(crate) fn load_from_paths(
        displays: Vec<DisplayInfo>,
        dock_path: Option<&Path>,
        bar_path: Option<&Path>,
        catalog_dir: Option<&Path>,
    ) -> (Self, Vec<String>) {
        Self::load_from_paths_with_profiles(displays, dock_path, bar_path, None, catalog_dir)
    }

    pub(crate) fn load_from_paths_with_profiles(
        displays: Vec<DisplayInfo>,
        dock_path: Option<&Path>,
        bar_path: Option<&Path>,
        profiles_path: Option<&Path>,
        catalog_dir: Option<&Path>,
    ) -> (Self, Vec<String>) {
        let mut warnings = Vec::new();
        let disk = read_disk_from_paths_with_profiles(dock_path, bar_path, profiles_path);
        warnings.extend(disk.warnings.clone());
        let metas = catalogs(catalog_dir, &mut warnings);
        let mut app = Self::from_parts(
            displays,
            disk.monitors,
            disk.thick_borders,
            disk.language,
            metas,
        );
        app.dots = disk.dots;
        app.saved_dots = disk.dots;
        app.tooltip = disk.tooltip;
        app.saved_tooltip = disk.tooltip;
        app.light_theme = disk.light_theme;
        app.saved_light_theme = disk.light_theme;
        app.glass = disk.glass;
        app.saved_glass = disk.glass;
        app.bar_light_theme = disk.bar_light_theme;
        app.saved_bar_light_theme = disk.bar_light_theme;
        app.bar_glass = disk.bar_glass;
        app.saved_bar_glass = disk.bar_glass;
        app.effects = disk.effects;
        app.saved_effects = disk.effects;
        app.profiles = disk.profiles.clone();
        app.saved_profiles = disk.profiles;
        app.bluetooth_downloads = TextEdit::new(&disk.bluetooth.downloads_dir);
        app.bluetooth_opener = TextEdit::new(&disk.bluetooth.opener);
        app.saved_bluetooth = disk.bluetooth;
        (app, warnings)
    }

    /// Switch the visible page.
    pub(crate) fn set_page(&mut self, page: Page) {
        self.page = page;
        self.language_open = false;
    }

    /// Open the language dropdown.
    pub(crate) fn open_language(&mut self) {
        self.language_open = true;
    }

    /// Close the language dropdown without changing the saved value.
    pub(crate) fn close_language(&mut self) {
        self.language_open = false;
    }

    /// Open or close the language dropdown.
    pub(crate) fn toggle_language(&mut self) {
        self.language_open = !self.language_open;
    }

    /// Choose a language from the open dropdown and close it.
    pub(crate) fn select_language(&mut self, code: &str) {
        self.choose_language(code);
        self.close_language();
    }

    /// Choose all or selected monitors. Choosing `all` keeps the remembered list untouched.
    pub(crate) fn choose_monitor_mode(&mut self, mode: Mode) {
        if self.monitors.mode != mode {
            self.monitors.mode = mode;
            self.queue_job(JobKind::Monitors);
        }
    }

    /// Check or uncheck one connected or stored display name.
    pub(crate) fn toggle_monitor(&mut self, name: &str) {
        if name.trim().is_empty() {
            return;
        }
        if let Some(index) = self
            .monitors
            .selected
            .iter()
            .position(|selected| selected == name)
        {
            self.monitors.selected.remove(index);
        } else {
            self.monitors.selected.push(name.to_owned());
        }
        self.queue_job(JobKind::Monitors);
    }

    /// Flip the displayed popup border preference.
    pub(crate) fn toggle_thick_borders(&mut self) {
        self.thick_borders = !self.thick_borders;
        self.queue_job(JobKind::ThickBorders);
    }

    /// Flip the dock's running-app dots preference.
    pub(crate) fn toggle_dots(&mut self) {
        self.dots = !self.dots;
        self.queue_job(JobKind::Dots);
    }

    /// Flip the dock's hover-label preference.
    pub(crate) fn toggle_tooltip(&mut self) {
        self.tooltip = !self.tooltip;
        self.queue_job(JobKind::Tooltip);
    }

    /// Flip the dock's palette between dark and light.
    pub(crate) fn toggle_light_theme(&mut self) {
        self.light_theme = !self.light_theme;
        self.queue_job(JobKind::Theme);
    }

    /// Flip the dock's translucent glass shortcut: off sets opaque, on restores auto.
    pub(crate) fn toggle_glass(&mut self) {
        let on = !self.glass;
        self.glass = on;
        self.effects.dock.mode = if on {
            EffectMode::Auto
        } else {
            EffectMode::Opaque
        };
        self.queue_job(JobKind::Effects);
    }

    /// Flip the bar's palette between dark and light.
    pub(crate) fn toggle_bar_light_theme(&mut self) {
        self.bar_light_theme = !self.bar_light_theme;
        self.queue_job(JobKind::BarTheme);
    }

    /// Flip the bar's translucent glass shortcut: off sets opaque, on restores auto.
    pub(crate) fn toggle_bar_glass(&mut self) {
        let on = !self.bar_glass;
        self.bar_glass = on;
        self.effects.bar.mode = if on {
            EffectMode::Auto
        } else {
            EffectMode::Opaque
        };
        self.queue_job(JobKind::Effects);
    }

    /// The displayed effects of one surface.
    pub(crate) fn surface_effects(&self, surface: EffectSurface) -> SurfaceEffects {
        match surface {
            EffectSurface::Bar => self.effects.bar,
            EffectSurface::Popups => self.effects.popups,
            EffectSurface::Dock => self.effects.dock,
        }
    }

    /// Store one surface's displayed effects, clamp its values, mirror the glass switches and
    /// queue a save.
    pub(crate) fn set_surface_effects(&mut self, surface: EffectSurface, value: SurfaceEffects) {
        if !self.write_surface_effects(surface, value) {
            return;
        }
        self.queue_job(JobKind::Effects);
    }

    /// Update a slider's displayed value while it is being dragged without queuing a write yet.
    pub(crate) fn preview_surface_effects(&mut self, surface: EffectSurface, value: SurfaceEffects) {
        if self.write_surface_effects(surface, value) {
            self.next_generation();
        }
    }

    /// Commit the displayed effects after a drag gesture finishes.
    pub(crate) fn commit_effects(&mut self) {
        self.queue_job(JobKind::Effects);
    }

    fn write_surface_effects(&mut self, surface: EffectSurface, value: SurfaceEffects) -> bool {
        let value = clamp_surface(value);
        if self.surface_effects(surface) == value {
            return false;
        }
        match surface {
            EffectSurface::Bar => self.effects.bar = value,
            EffectSurface::Popups => self.effects.popups = value,
            EffectSurface::Dock => self.effects.dock = value,
        }
        self.sync_glass_flags();
        true
    }

    fn sync_glass_flags(&mut self) {
        self.bar_glass = self.effects.bar.mode != EffectMode::Opaque;
        self.glass = self.effects.dock.mode != EffectMode::Opaque;
    }

    pub(crate) fn save_profile(&mut self) {
        let raw = self.profile_name.text.clone();
        let effects = self.effects;
        match self.profiles.add_profile(&raw, effects) {
            Ok(name) => {
                self.error = None;
                self.profile_name = TextEdit::default();
                let generation = self.next_generation();
                self.send_job(Job::ProfileAdd {
                    generation,
                    name,
                    effects,
                });
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    pub(crate) fn update_profile(&mut self) {
        let Some(name) = self.profiles.active.clone() else {
            return;
        };
        let effects = self.effects;
        match self.profiles.update_profile(&name, effects) {
            Ok(()) => {
                self.error = None;
                let generation = self.next_generation();
                self.send_job(Job::ProfileUpdate {
                    generation,
                    name,
                    effects,
                });
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    pub(crate) fn apply_profile(&mut self, name: &str) {
        let Some(effects) = self.profiles.profile(name).copied() else {
            self.error = Some("profile not found".to_owned());
            return;
        };
        let current = self.effects;
        if self.profiles.active.is_none() {
            self.profiles.base = Some(current);
        }
        self.profiles.active = Some(name.to_owned());
        self.effects = clamp_effects(effects);
        self.sync_glass_flags();
        self.error = None;
        let generation = self.next_generation();
        self.send_job(Job::ProfileApply {
            generation,
            name: name.to_owned(),
        });
    }

    pub(crate) fn delete_profile(&mut self, name: &str) {
        match self.profiles.delete_profile(name) {
            Ok(()) => {
                self.error = None;
                let generation = self.next_generation();
                self.send_job(Job::ProfileDelete {
                    generation,
                    name: name.to_owned(),
                });
            }
            Err(err) => self.error = Some(err.to_string()),
        }
    }

    pub(crate) fn unapply_profile(&mut self) {
        if self.profiles.active.is_none() {
            return;
        }
        let Some(base) = self.profiles.unapply() else {
            return;
        };
        self.effects = clamp_effects(base);
        self.sync_glass_flags();
        self.error = None;
        let generation = self.next_generation();
        self.send_job(Job::ProfileUnapply { generation });
    }

    /// Choose one language catalog (or `auto`).
    pub(crate) fn choose_language(&mut self, code: &str) {
        if (code == "auto" || self.catalogs.iter().any(|meta| meta.code == code))
            && self.language != code
        {
            self.language = code.to_owned();
            self.queue_job(JobKind::Language);
        }
    }

    /// Mark the downloads draft as edited and return it for the text input callback.
    pub(crate) fn edit_bluetooth_downloads(&mut self) -> &mut TextEdit {
        self.bluetooth_downloads_dirty = true;
        &mut self.bluetooth_downloads
    }

    /// Mark the opener draft as edited and return it for the text input callback.
    pub(crate) fn edit_bluetooth_opener(&mut self) -> &mut TextEdit {
        self.bluetooth_opener_dirty = true;
        &mut self.bluetooth_opener
    }

    /// Validate both Bluetooth drafts and queue one atomic save job; invalid input keeps drafts.
    pub(crate) fn save_bluetooth(&mut self) {
        let downloads_dir = match validate_downloads_dir(&self.bluetooth_downloads.text) {
            Ok(value) => value,
            Err(why) => {
                self.error = Some(format!("Downloads folder {why}"));
                return;
            }
        };
        let opener = match validate_opener(&self.bluetooth_opener.text) {
            Ok(value) => value,
            Err(why) => {
                self.error = Some(format!("Opener {why}"));
                return;
            }
        };
        self.error = None;
        self.bluetooth_downloads_dirty = false;
        self.bluetooth_opener_dirty = false;
        let generation = self.next_generation();
        self.send_job(Job::Bluetooth {
            generation,
            value: BluetoothSettings {
                downloads_dir,
                opener,
            },
        });
    }

    /// Install the save worker channel once the window starts. Press paths only send on it.
    pub(crate) fn attach_worker(&mut self, sender: Sender<Job>) {
        self.jobs = Some(sender);
    }

    fn next_generation(&mut self) -> u64 {
        let generation = self.shared_generation.fetch_add(1, Ordering::SeqCst) + 1;
        self.generation = generation;
        generation
    }

    fn send_job(&self, job: Job) {
        let Some(sender) = &self.jobs else {
            return;
        };
        if sender.send(job).is_err() {
            eprintln!("omn-settings-app: the save worker is not running");
        }
    }

    /// Update the displayed value, bump the generation and queue one job. No file work here.
    fn queue_job(&mut self, kind: JobKind) {
        let generation = self.next_generation();
        let job = match kind {
            JobKind::Monitors => Job::Monitors {
                generation,
                value: self.monitors.clone(),
            },
            JobKind::ThickBorders => Job::ThickBorders {
                generation,
                value: self.thick_borders,
            },
            JobKind::Language => Job::Language {
                generation,
                value: self.language.clone(),
            },
            JobKind::Dots => Job::Dots {
                generation,
                value: self.dots,
            },
            JobKind::Tooltip => Job::Tooltip {
                generation,
                value: self.tooltip,
            },
            JobKind::Theme => Job::Theme {
                generation,
                value: self.light_theme,
            },
            JobKind::Glass => Job::Glass {
                generation,
                value: self.glass,
            },
            JobKind::BarTheme => Job::BarTheme {
                generation,
                value: self.bar_light_theme,
            },
            JobKind::BarGlass => Job::BarGlass {
                generation,
                value: self.bar_glass,
            },
            JobKind::Effects => Job::Effects {
                generation,
                effects: self.effects,
            },
            JobKind::Bluetooth
            | JobKind::ProfileAdd
            | JobKind::ProfileUpdate
            | JobKind::ProfileDelete
            | JobKind::ProfileApply
            | JobKind::ProfileUnapply => return,
        };
        self.send_job(job);
    }

    /// Record one worker completion. A stale completion never changes the displayed value or the
    /// inline error; a latest failure restores the last successfully saved value of its kind.
    pub(crate) fn apply_completion(&mut self, completion: Completion) -> bool {
        match completion.outcome {
            Outcome::Saved(saved) => {
                let saved_effects_value = match &saved {
                    Saved::Effects(value) => Some(*value),
                    _ => None,
                };
                let saved_profiles_value = match &saved {
                    Saved::Profiles(value) => Some(value.clone()),
                    _ => None,
                };
                let saved_bluetooth_value = match &saved {
                    Saved::Bluetooth(value) => Some(value.clone()),
                    _ => None,
                };
                let mut saved_changed = false;
                if completion.generation > self.saved_generation {
                    saved_changed = true;
                    match saved {
                        Saved::Monitors(value) => self.saved_monitors = value,
                        Saved::ThickBorders(value) => self.saved_thick_borders = value,
                        Saved::Language(value) => self.saved_language = value,
                        Saved::Dots(value) => self.saved_dots = value,
                        Saved::Tooltip(value) => self.saved_tooltip = value,
                        Saved::Theme(value) => self.saved_light_theme = value,
                        Saved::Glass(value) => self.saved_glass = value,
                        Saved::BarTheme(value) => self.saved_bar_light_theme = value,
                        Saved::BarGlass(value) => self.saved_bar_glass = value,
                        Saved::Effects(value) => {
                            self.saved_effects = value;
                            self.saved_bar_glass = value.bar.mode != EffectMode::Opaque;
                            self.saved_glass = value.dock.mode != EffectMode::Opaque;
                        }
                        Saved::Profiles(value) => self.saved_profiles = value,
                        Saved::Bluetooth(value) => self.saved_bluetooth = value,
                    }
                    self.saved_generation = completion.generation;
                }
                if completion.generation == self.generation {
                    let mut drafts_changed = false;
                    if let Some(value) = saved_effects_value {
                        self.effects = value;
                        self.sync_glass_flags();
                    }
                    if let Some(value) = saved_profiles_value {
                        self.profiles = value;
                    }
                    if let Some(value) = saved_bluetooth_value {
                        if !self.bluetooth_downloads_dirty
                            && self.bluetooth_downloads.text != value.downloads_dir
                        {
                            self.bluetooth_downloads = TextEdit::new(&value.downloads_dir);
                            drafts_changed = true;
                        }
                        if !self.bluetooth_opener_dirty
                            && self.bluetooth_opener.text != value.opener
                        {
                            self.bluetooth_opener = TextEdit::new(&value.opener);
                            drafts_changed = true;
                        }
                    }
                    return drafts_changed || saved_changed || self.error.take().is_some();
                }
                false
            }
            Outcome::Failed { kind, error } => {
                if completion.generation != self.generation {
                    return false;
                }
                match kind {
                    JobKind::Monitors => self.monitors = self.saved_monitors.clone(),
                    JobKind::ThickBorders => {
                        self.thick_borders = self.saved_thick_borders;
                    }
                    JobKind::Language => {
                        self.language = self.saved_language.clone();
                    }
                    JobKind::Dots => {
                        self.dots = self.saved_dots;
                    }
                    JobKind::Tooltip => {
                        self.tooltip = self.saved_tooltip;
                    }
                    JobKind::Theme => {
                        self.light_theme = self.saved_light_theme;
                    }
                    JobKind::Glass => {
                        self.glass = self.saved_glass;
                    }
                    JobKind::BarTheme => {
                        self.bar_light_theme = self.saved_bar_light_theme;
                    }
                    JobKind::BarGlass => {
                        self.bar_glass = self.saved_bar_glass;
                    }
                    JobKind::Bluetooth => {
                        self.bluetooth_downloads =
                            TextEdit::new(&self.saved_bluetooth.downloads_dir);
                        self.bluetooth_opener = TextEdit::new(&self.saved_bluetooth.opener);
                        self.bluetooth_downloads_dirty = false;
                        self.bluetooth_opener_dirty = false;
                    }
                    JobKind::Effects
                    | JobKind::ProfileAdd
                    | JobKind::ProfileUpdate
                    | JobKind::ProfileDelete
                    | JobKind::ProfileApply
                    | JobKind::ProfileUnapply => {
                        self.effects = self.saved_effects;
                        self.profiles = self.saved_profiles.clone();
                        self.sync_glass_flags();
                    }
                }
                self.error = Some(error);
                true
            }
        }
    }

    /// Apply a watcher read of external file changes, unless a newer local press has happened
    /// since the read began (`observed_generation` does not match). Valid external edits update
    /// both the displayed and the last-saved values and clear an old inline error.
    pub(crate) fn apply_external(&mut self, state: &DiskState, observed_generation: u64) -> bool {
        if observed_generation != self.generation {
            return false;
        }
        let mut changed = false;
        if self.monitors != state.monitors || self.saved_monitors != state.monitors {
            self.monitors = state.monitors.clone();
            self.saved_monitors = state.monitors.clone();
            changed = true;
        }
        if self.thick_borders != state.thick_borders
            || self.saved_thick_borders != state.thick_borders
        {
            self.thick_borders = state.thick_borders;
            self.saved_thick_borders = state.thick_borders;
            changed = true;
        }
        if self.language != state.language || self.saved_language != state.language {
            self.language = state.language.clone();
            self.saved_language = state.language.clone();
            changed = true;
        }
        if self.dots != state.dots || self.saved_dots != state.dots {
            self.dots = state.dots;
            self.saved_dots = state.dots;
            changed = true;
        }
        if self.tooltip != state.tooltip || self.saved_tooltip != state.tooltip {
            self.tooltip = state.tooltip;
            self.saved_tooltip = state.tooltip;
            changed = true;
        }
        if self.light_theme != state.light_theme || self.saved_light_theme != state.light_theme {
            self.light_theme = state.light_theme;
            self.saved_light_theme = state.light_theme;
            changed = true;
        }
        if self.glass != state.glass || self.saved_glass != state.glass {
            self.glass = state.glass;
            self.saved_glass = state.glass;
            changed = true;
        }
        if self.bar_light_theme != state.bar_light_theme
            || self.saved_bar_light_theme != state.bar_light_theme
        {
            self.bar_light_theme = state.bar_light_theme;
            self.saved_bar_light_theme = state.bar_light_theme;
            changed = true;
        }
        if self.bar_glass != state.bar_glass || self.saved_bar_glass != state.bar_glass {
            self.bar_glass = state.bar_glass;
            self.saved_bar_glass = state.bar_glass;
            changed = true;
        }
        if self.saved_bluetooth != state.bluetooth {
            self.saved_bluetooth = state.bluetooth.clone();
            changed = true;
        }
        if !self.bluetooth_downloads_dirty
            && self.bluetooth_downloads.text != state.bluetooth.downloads_dir
        {
            self.bluetooth_downloads = TextEdit::new(&state.bluetooth.downloads_dir);
            changed = true;
        }
        if !self.bluetooth_opener_dirty && self.bluetooth_opener.text != state.bluetooth.opener {
            self.bluetooth_opener = TextEdit::new(&state.bluetooth.opener);
            changed = true;
        }
        if self.effects != state.effects || self.saved_effects != state.effects {
            self.effects = state.effects;
            self.saved_effects = state.effects;
            changed = true;
        }
        if self.profiles != state.profiles || self.saved_profiles != state.profiles {
            self.profiles = state.profiles.clone();
            self.saved_profiles = state.profiles.clone();
            changed = true;
        }
        if changed {
            self.sync_glass_flags();
        }
        if changed && self.error.take().is_some() {
            changed = true;
        }
        changed
    }

    /// The connected displays plus any stored selected names that are not attached, in display
    /// order then stored order.
    pub(crate) fn monitor_rows(&self) -> Vec<MonitorRow> {
        let mut rows = Vec::new();
        let mut connected: Vec<&str> = Vec::new();
        for display in &self.displays {
            match &display.name {
                Some(name) => {
                    connected.push(name.as_str());
                    rows.push(MonitorRow {
                        name: Some(name.clone()),
                        label: name.clone(),
                        detail: format!(
                            "{}×{} · {:.1}×",
                            display.width, display.height, display.scale
                        ),
                        primary: display.primary,
                        connected: true,
                        unnamed: false,
                        checked: self.monitors.selected.iter().any(|s| s == name),
                    });
                }
                None => rows.push(MonitorRow {
                    name: None,
                    label: "Unnamed display".to_owned(),
                    detail: format!(
                        "{}×{} · {:.1}×",
                        display.width, display.height, display.scale
                    ),
                    primary: display.primary,
                    connected: true,
                    unnamed: true,
                    checked: false,
                }),
            }
        }
        for name in &self.monitors.selected {
            if name.trim().is_empty() || connected.contains(&name.as_str()) {
                continue;
            }
            if rows.iter().any(|row| row.name.as_deref() == Some(name.as_str())) {
                continue;
            }
            rows.push(MonitorRow {
                name: Some(name.clone()),
                label: name.clone(),
                detail: "Not connected".to_owned(),
                primary: false,
                connected: false,
                unnamed: false,
                checked: true,
            });
        }
        rows
    }

    /// Whether the Selected-monitors checklist is empty.
    pub(crate) fn nothing_selected(&self) -> bool {
        self.monitors.mode == Mode::Selected && self.monitors.selected.is_empty()
    }

    /// Whether stored names exist but none of them is currently attached.
    pub(crate) fn none_connected(&self) -> bool {
        self.monitors.mode == Mode::Selected
            && !self.monitors.selected.is_empty()
            && !self.displays.iter().any(|display| {
                display
                    .name
                    .as_deref()
                    .is_some_and(|name| self.monitors.selected.iter().any(|s| s == name))
            })
    }

    /// The language dropdown choices: `Automatic` first, then every catalog, and an unavailable
    /// row when the saved code names no catalog.
    pub(crate) fn language_choices(&self) -> Vec<LangChoice> {
        let mut rows = vec![LangChoice {
            code: "auto".to_owned(),
            label: "Automatic".to_owned(),
            available: true,
            checked: self.language == "auto",
        }];
        for meta in &self.catalogs {
            rows.push(LangChoice {
                code: meta.code.clone(),
                label: meta.name.clone(),
                available: true,
                checked: self.language == meta.code,
            });
        }
        if self.language != "auto"
            && !self.catalogs.iter().any(|meta| meta.code == self.language)
        {
            rows.push(LangChoice {
                code: self.language.clone(),
                label: format!("{} (unavailable)", self.language),
                available: false,
                checked: true,
            });
        }
        rows
    }

    /// The `(on, off)` words the switches show in the window's effective language. A saved code
    /// that names no catalog falls back to `auto`, matching the bar's resolution.
    pub(crate) fn switch_words(&self) -> (&'static str, &'static str) {
        let saved = if self.language == "auto"
            || self.catalogs.iter().any(|meta| meta.code == self.language)
        {
            self.language.as_str()
        } else {
            "auto"
        };
        let lc_all = rune::env::var("LC_ALL").unwrap_or_default();
        let lc_messages = rune::env::var("LC_MESSAGES").unwrap_or_default();
        let language = rune::env::var("LANGUAGE").unwrap_or_default();
        let lang = rune::env::var("LANG").unwrap_or_default();
        switch_words(
            saved,
            &[
                ("LC_ALL", lc_all.as_str()),
                ("LC_MESSAGES", lc_messages.as_str()),
                ("LANGUAGE", language.as_str()),
                ("LANG", lang.as_str()),
            ],
        )
    }
}

/// The switch's `(on, off)` words for a saved language. Spanish shows `SÍ`/`NO`; `auto` follows
/// the locale variables the way the bar resolves its catalogs; everything else shows `ON`/`OFF`.
pub(crate) fn switch_words(
    language: &str,
    env: &[(&str, &str)],
) -> (&'static str, &'static str) {
    let code = if language == "auto" {
        auto_language(env)
    } else {
        language.to_owned()
    };
    if code == "es" {
        ("SÍ", "NO")
    } else {
        ("ON", "OFF")
    }
}

/// The code `auto` resolves to from the locale variables, or `en` when none names a built-in.
fn auto_language(env: &[(&str, &str)]) -> String {
    const ORDER: [&str; 4] = ["LC_ALL", "LC_MESSAGES", "LANGUAGE", "LANG"];
    let Some(value) = ORDER.iter().find_map(|name| {
        env.iter()
            .find(|(key, value)| key == name && !value.is_empty())
            .map(|(_, value)| *value)
    }) else {
        return "en".to_owned();
    };
    for part in value.split(':') {
        let tag = part
            .split(['.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase();
        let prefix = tag.split('_').next().unwrap_or("");
        if prefix == "es" || prefix == "en" {
            return prefix.to_owned();
        }
    }
    "en".to_owned()
}

fn clamp_surface(mut value: SurfaceEffects) -> SurfaceEffects {
    value.opacity = value.opacity.clamp(0.05, 1.0);
    value.radius = value.radius.clamp(0.0, 64.0);
    value.border = value.border.clamp(0.0, 4.0);
    value.blur_sigma = value.blur_sigma.clamp(0.0, 80.0);
    value.frost = value.frost.clamp(0.0, 1.0);
    value
}

fn clamp_effects(effects: Effects) -> Effects {
    Effects {
        bar: clamp_surface(effects.bar),
        popups: clamp_surface(effects.popups),
        dock: clamp_surface(effects.dock),
    }
}

/// Escape closes the window; other keys are left to the focused control.
pub(crate) fn on_key(_state: &mut App, event: &KeyEvent, tx: &mut Tx) -> bool {
    if event.key == Key::Escape {
        tx.close_window();
        true
    } else {
        false
    }
}

/// The dock configuration path: `$OMN_DOCK_CONFIG`, else the suite's config folder.
pub(crate) fn dock_config_path() -> Option<PathBuf> {
    dock_path_from(std::env::var_os("OMN_DOCK_CONFIG"))
}

fn dock_path_from(env: Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = env.filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-dock")
            .join("dock.jsonc")
    })
}

/// The bar settings path: `$OMN_BAR_SETTINGS`, else the suite's config folder.
pub(crate) fn bar_settings_path() -> Option<PathBuf> {
    bar_path_from(std::env::var_os("OMN_BAR_SETTINGS"))
}

fn bar_path_from(env: Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = env.filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-bar")
            .join("settings.jsonc")
    })
}

/// The effect profile library path: `$OMN_SETTINGS_PROFILES`, else the suite's config folder.
pub(crate) fn profile_path() -> Option<PathBuf> {
    profile_path_from(std::env::var_os("OMN_SETTINGS_PROFILES"))
}

fn profile_path_from(env: Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = env.filter(|path| !path.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join("omn-settings")
            .join("effect-profiles.jsonc")
    })
}

/// One consistent read of the watched files, with parse warnings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct DiskState {
    pub(crate) monitors: Monitors,
    pub(crate) thick_borders: bool,
    pub(crate) language: String,
    pub(crate) dots: bool,
    pub(crate) tooltip: bool,
    pub(crate) light_theme: bool,
    pub(crate) glass: bool,
    pub(crate) bar_light_theme: bool,
    pub(crate) bar_glass: bool,
    pub(crate) effects: Effects,
    pub(crate) profiles: ProfileStore,
    pub(crate) bluetooth: BluetoothSettings,
    pub(crate) warnings: Vec<String>,
}

/// Read the what the settings window displays: the shared monitor selection with the precedence
/// dock → bar → default, the dock's dots/tooltip switches, and the bar's thick-borders and
/// language values. Malformed JSONC falls through for display and is warned.
#[allow(dead_code)]
pub(crate) fn read_disk_from_paths(dock_path: Option<&Path>, bar_path: Option<&Path>) -> DiskState {
    read_disk_from_paths_with_profiles(dock_path, bar_path, None)
}

pub(crate) fn read_disk_from_paths_with_profiles(
    dock_path: Option<&Path>,
    bar_path: Option<&Path>,
    profiles_path: Option<&Path>,
) -> DiskState {
    let mut warnings = Vec::new();
    let dock = read_dock_settings(dock_path, &mut warnings);
    let bar = read_bar_settings(bar_path, &mut warnings);
    let profiles = read_profiles(profiles_path, &mut warnings);
    DiskState {
        monitors: dock.monitors.or(bar.monitors).unwrap_or_default(),
        thick_borders: bar.thick,
        language: bar.language,
        dots: dock.dots,
        tooltip: dock.tooltip,
        light_theme: dock.light_theme,
        glass: dock.glass,
        bar_light_theme: bar.light_theme,
        bar_glass: bar.glass,
        effects: Effects {
            bar: bar.effects.bar,
            popups: bar.effects.popups,
            dock: dock.effects,
        },
        profiles,
        bluetooth: bar.bluetooth,
        warnings,
    }
}

fn read_profiles(path: Option<&Path>, warnings: &mut Vec<String>) -> ProfileStore {
    let Some(path) = path else {
        return ProfileStore::default();
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return ProfileStore::default(),
        Err(err) => {
            warnings.push(format!("{}: {err}", path.display()));
            return ProfileStore::default();
        }
    };
    match ProfileStore::parse(&text) {
        Ok(store) => store,
        Err(err) => {
            warnings.push(format!("{}: {err}", path.display()));
            ProfileStore::default()
        }
    }
}

struct DockSettings {
    monitors: Option<Monitors>,
    dots: bool,
    tooltip: bool,
    light_theme: bool,
    glass: bool,
    effects: SurfaceEffects,
}

/// Read the `monitors`, `dots.show` and `tooltip.enabled` values out of the dock file. Missing
/// values keep the documented defaults (monitors fall through to the bar; both switches true).
fn read_dock_settings(path: Option<&Path>, warnings: &mut Vec<String>) -> DockSettings {
    let defaults = || DockSettings {
        monitors: None,
        dots: true,
        tooltip: true,
        light_theme: false,
        glass: false,
        effects: SurfaceEffects::dock_defaults(),
    };
    let Some(path) = path else {
        return defaults();
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return defaults(),
        Err(err) => {
            warnings.push(format!("{}: {err}", path.display()));
            return defaults();
        }
    };
    let value: Value = match serde_json::from_str(&jsonc::normalize(&text)) {
        Ok(value) => value,
        Err(err) => {
            warnings.push(format!("{}: not valid JSON ({err})", path.display()));
            return defaults();
        }
    };
    let Some(object) = value.as_object() else {
        warnings.push(format!("{}: not a JSON object", path.display()));
        return defaults();
    };
    let mut settings = defaults();
    settings.monitors = object
        .get("monitors")
        .map(|value| Monitors::from_value(value, "monitors", warnings));
    settings.dots = nested_bool(object, "dots", "show", true, warnings);
    settings.tooltip = nested_bool(object, "tooltip", "enabled", true, warnings);
    settings.light_theme = match object.get("theme") {
        None => false,
        Some(Value::String(text)) if text == "light" => true,
        Some(Value::String(text)) if text == "dark" => false,
        Some(Value::String(text)) => {
            warnings.push(format!(
                "`theme`: `{text}` is not \"dark\" or \"light\"; keeping \"dark\""
            ));
            false
        }
        Some(_) => {
            warnings.push("`theme` is not a string; keeping \"dark\"".to_owned());
            false
        }
    };
    let (glass, blur) = match object.get("style") {
        None => (false, false),
        Some(Value::Object(style)) => (
            bool_field(style.get("glass"), "style.glass", false, warnings),
            bool_field(style.get("blur"), "style.blur", false, warnings),
        ),
        Some(_) => {
            warnings.push("`style` is not an object; keeping the default".to_owned());
            (false, false)
        }
    };
    // Blur behind an opaque pill would never show, so the dock parser turns glass on with it.
    let legacy_glass = glass || blur;
    let legacy_mode = if blur {
        EffectMode::Compositor
    } else if legacy_glass {
        EffectMode::Auto
    } else {
        EffectMode::Opaque
    };
    let defaults = Effects {
        dock: SurfaceEffects {
            mode: legacy_mode,
            ..SurfaceEffects::dock_defaults()
        },
        ..Effects::default()
    };
    settings.effects = parse_effects(object, defaults, warnings).dock;
    settings.glass = settings.effects.mode != EffectMode::Opaque;
    settings
}

fn bool_field(
    value: Option<&Value>,
    path: &str,
    default: bool,
    warnings: &mut Vec<String>,
) -> bool {
    match value {
        None => default,
        Some(Value::Bool(value)) => *value,
        Some(_) => {
            warnings.push(format!("`{path}` is not a boolean; keeping the default"));
            default
        }
    }
}

fn nested_bool(
    object: &serde_json::Map<String, Value>,
    section: &str,
    key: &str,
    default: bool,
    warnings: &mut Vec<String>,
) -> bool {
    let section_object = match object.get(section) {
        None => return default,
        Some(Value::Object(object)) => object,
        Some(_) => {
            warnings.push(format!("`{section}` is not an object; keeping the default"));
            return default;
        }
    };
    match section_object.get(key) {
        None => default,
        Some(Value::Bool(value)) => *value,
        Some(_) => {
            warnings.push(format!(
                "`{section}.{key}` is not a boolean; keeping the default"
            ));
            default
        }
    }
}

struct BarSettings {
    thick: bool,
    language: String,
    light_theme: bool,
    glass: bool,
    effects: Effects,
    monitors: Option<Monitors>,
    bluetooth: BluetoothSettings,
}

fn read_bar_settings(path: Option<&Path>, warnings: &mut Vec<String>) -> BarSettings {
    let defaults = || BarSettings {
        thick: true,
        language: "auto".to_owned(),
        light_theme: false,
        glass: true,
        effects: Effects::default(),
        monitors: None,
        bluetooth: BluetoothSettings::default(),
    };
    let Some(path) = path else {
        return defaults();
    };
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return defaults(),
        Err(err) => {
            warnings.push(format!("{}: {err}", path.display()));
            return defaults();
        }
    };
    let value: Value = match serde_json::from_str(&jsonc::normalize(&text)) {
        Ok(value) => value,
        Err(err) => {
            warnings.push(format!("{}: not valid JSON ({err})", path.display()));
            return defaults();
        }
    };
    let Some(object) = value.as_object() else {
        warnings.push(format!("{}: not a JSON object", path.display()));
        return defaults();
    };
    let mut settings = defaults();
    settings.thick = match object.get("thick_borders") {
        None => true,
        Some(Value::Bool(thick)) => *thick,
        Some(_) => {
            warnings.push("\"thick_borders\" is not a boolean; keeping the default".to_owned());
            true
        }
    };
    settings.language = match object.get("language") {
        None => "auto".to_owned(),
        Some(Value::String(code)) if !code.trim().is_empty() => code.trim().to_owned(),
        Some(_) => {
            warnings.push("\"language\" is not a non-empty string; using \"auto\"".to_owned());
            "auto".to_owned()
        }
    };
    settings.light_theme = match object.get("theme") {
        None => false,
        Some(Value::String(text)) if text == "light" => true,
        Some(Value::String(text)) if text == "dark" => false,
        Some(Value::String(text)) => {
            warnings.push(format!(
                "`theme`: `{text}` is not \"dark\" or \"light\"; keeping \"dark\""
            ));
            false
        }
        Some(_) => {
            warnings.push("`theme` is not a string; keeping \"dark\"".to_owned());
            false
        }
    };
    settings.glass = match object.get("style") {
        None => true,
        Some(Value::Object(style)) => match style.get("glass") {
            None => true,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                warnings.push("`style.glass` is not a boolean; keeping glass on".to_owned());
                true
            }
        },
        Some(_) => {
            warnings.push("`style` is not an object; keeping glass on".to_owned());
            true
        }
    };
    let legacy_mode = legacy_mode(Some(settings.glass), None, EffectMode::Auto);
    let effect_defaults = Effects {
        bar: SurfaceEffects {
            mode: legacy_mode,
            ..SurfaceEffects::bar_defaults()
        },
        popups: SurfaceEffects {
            mode: legacy_mode,
            ..SurfaceEffects::popups_defaults()
        },
        ..Effects::default()
    };
    settings.effects = parse_effects(object, effect_defaults, warnings);
    settings.glass = settings.effects.bar.mode != EffectMode::Opaque;
    if let Some(value) = object.get("monitors") {
        settings.monitors = Some(Monitors::from_value(value, "monitors", warnings));
    }
    settings.bluetooth = parse_bluetooth(object, warnings);
    settings
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use omn_config::{EffectMode, Mode, SurfaceEffects};
    use rune::{Key, KeyEvent, Mods, TextEdit};

    fn catalog(code: &str, name: &str) -> CatalogMeta {
        CatalogMeta {
            code: code.to_owned(),
            name: name.to_owned(),
        }
    }

    fn displays() -> Vec<DisplayInfo> {
        vec![
            DisplayInfo {
                name: Some("DP-1".to_owned()),
                primary: true,
                width: 2560,
                height: 1440,
                scale: 1.0,
            },
            DisplayInfo {
                name: Some("HDMI-A-1".to_owned()),
                primary: false,
                width: 1920,
                height: 1080,
                scale: 1.5,
            },
            DisplayInfo {
                name: None,
                primary: false,
                width: 1280,
                height: 720,
                scale: 1.0,
            },
        ]
    }

    fn app() -> App {
        App::from_parts(
            displays(),
            Monitors::default(),
            true,
            "auto".to_owned(),
            vec![catalog("en", "English"), catalog("es", "Español")],
        )
    }

    #[test]
    fn starts_on_the_dock_page_with_dock_first() {
        let state = app();
        assert_eq!(state.page, Page::Dock);
        assert_eq!(Page::default(), Page::Dock);
    }

    #[test]
    fn choosing_all_keeps_the_remembered_selected_list() {
        let mut state = app();
        state.choose_monitor_mode(Mode::Selected);
        state.toggle_monitor("DP-1");
        state.toggle_monitor("DP-9");
        state.choose_monitor_mode(Mode::All);
        assert_eq!(state.monitors.mode, Mode::All);
        assert_eq!(state.monitors.selected, vec!["DP-1", "DP-9"]);
        state.choose_monitor_mode(Mode::Selected);
        assert_eq!(state.monitors.selected, vec!["DP-1", "DP-9"]);
    }

    #[test]
    fn checklist_rows_keep_disconnected_names_and_order() {
        let mut state = app();
        state.choose_monitor_mode(Mode::Selected);
        state.monitors.selected = vec!["DP-1".to_owned(), "DP-9".to_owned()];
        let rows = state.monitor_rows();
        assert_eq!(rows.len(), 4, "{rows:?}");
        assert_eq!(rows[0].label, "DP-1");
        assert!(rows[0].primary && rows[0].connected && rows[0].checked);
        assert_eq!(rows[1].label, "HDMI-A-1");
        assert!(!rows[1].checked && rows[1].connected);
        assert_eq!(rows[2].label, "Unnamed display");
        assert!(rows[2].unnamed && !rows[2].checked);
        assert_eq!(rows[3].label, "DP-9");
        assert!(!rows[3].connected && rows[3].checked);
        assert_eq!(rows[3].detail, "Not connected");
        // Unchecking the missing name removes it; checking other names adds them.
        state.toggle_monitor("DP-9");
        assert_eq!(state.monitors.selected, vec!["DP-1"]);
        state.toggle_monitor("HDMI-A-1");
        assert_eq!(state.monitors.selected, vec!["DP-1", "HDMI-A-1"]);
    }

    #[test]
    fn empty_and_disconnected_hints_follow_the_selection() {
        let mut state = app();
        assert!(!state.nothing_selected());
        state.choose_monitor_mode(Mode::Selected);
        assert!(state.nothing_selected());
        assert!(!state.none_connected());
        state.toggle_monitor("DP-9");
        assert!(!state.nothing_selected());
        assert!(state.none_connected());
        state.toggle_monitor("DP-1");
        assert!(!state.none_connected());
    }

    #[test]
    fn the_unavailable_saved_language_stays_as_its_own_choice() {
        let state = App::from_parts(
            displays(),
            Monitors::default(),
            true,
            "fr".to_owned(),
            vec![catalog("en", "English"), catalog("es", "Español")],
        );
        let choices = state.language_choices();
        assert_eq!(choices.len(), 4);
        assert_eq!(choices[0].label, "Automatic");
        assert!(choices.iter().any(|c| c.code == "en" && c.label == "English"));
        let unavailable = choices
            .iter()
            .find(|choice| choice.code == "fr")
            .expect("the saved code is shown");
        assert!(!unavailable.available);
        assert!(unavailable.checked);
        assert!(unavailable.label.contains("unavailable"));
        assert_eq!(state.language, "fr", "opening never silently changes it");
    }

    #[test]
    fn choosing_language_only_accepts_known_catalogs_or_auto() {
        let mut state = app();
        state.choose_language("es");
        assert_eq!(state.language, "es");
        state.choose_language("fr");
        assert_eq!(state.language, "es");
        state.choose_language("auto");
        assert_eq!(state.language, "auto");
    }

    #[test]
    fn language_list_starts_closed_and_toggles_without_rewriting() {
        let mut state = app();
        assert!(!state.language_open);
        state.toggle_language();
        assert!(state.language_open);
        assert_eq!(state.language, "auto");
        assert_eq!(state.saved_language, "auto");
        state.toggle_language();
        assert!(!state.language_open);
        assert_eq!(state.language, "auto");
    }

    #[test]
    fn closing_the_language_list_keeps_the_value() {
        let mut state = app();
        state.language = "es".to_owned();
        state.open_language();
        assert!(state.language_open);
        state.close_language();
        assert!(!state.language_open);
        assert_eq!(state.language, "es");
        assert_eq!(state.saved_language, "auto");
    }

    #[test]
    fn selecting_a_language_closes_the_list_and_ignores_unknown_codes() {
        let mut state = app();
        state.open_language();
        state.select_language("es");
        assert_eq!(state.language, "es");
        assert!(!state.language_open);
        state.open_language();
        state.select_language("fr");
        assert_eq!(state.language, "es", "an unavailable code is never applied");
    }

    #[test]
    fn switching_pages_closes_the_language_list() {
        let mut state = app();
        state.page = Page::Bar;
        state.open_language();
        state.set_page(Page::Bar);
        assert!(!state.language_open);
        state.open_language();
        state.set_page(Page::Dock);
        assert_eq!(state.page, Page::Dock);
        assert!(!state.language_open);
    }

    #[test]
    fn theme_and_glass_toggle_independently_and_queue_their_jobs() {
        let mut state = app();
        assert!(!state.light_theme && !state.glass);
        assert!(!state.saved_light_theme && !state.saved_glass);
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        state.toggle_light_theme();
        assert!(state.light_theme);
        assert!(!state.glass, "theme does not touch glass");
        state.toggle_glass();
        assert!(state.glass);
        assert_eq!(state.effects.dock.mode, EffectMode::Auto);
        assert!(state.light_theme, "glass does not touch theme");
        assert!(!state.saved_light_theme && !state.saved_glass);
        let jobs: Vec<Job> = receiver.try_iter().collect();
        assert_eq!(jobs.len(), 2);
        assert!(matches!(jobs[0], Job::Theme { value: true, generation: 1 }));
        assert!(matches!(
            jobs[1],
            Job::Effects { generation: 2, effects } if effects.dock.mode == EffectMode::Auto
        ));

        state.apply_completion(Completion {
            generation: 1,
            outcome: Outcome::Saved(Saved::Theme(true)),
        });
        let saved_effects = state.effects;
        state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Saved(Saved::Effects(saved_effects)),
        });
        assert!(state.saved_light_theme && state.saved_glass);
    }

    #[test]
    fn dock_theme_and_glass_are_read_with_defaults_and_warnings() {
        let dir = temp_dir("docktheme");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(
            &dock,
            r#"{"theme":"light","style":{"glass":true,"blur":false}}"#,
        )
        .unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(state.light_theme && state.glass);

        // Blur implies glass, matching the dock parser.
        std::fs::write(
            &dock,
            r#"{"theme":"dark","style":{"glass":false,"blur":true}}"#,
        )
        .unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!state.light_theme);
        assert!(state.glass, "blur turns glass on");

        std::fs::write(
            &dock,
            r#"{"theme":"sepia","style":{"glass":"yes","blur":3}}"#,
        )
        .unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(!state.light_theme, "an unknown theme keeps dark");
        assert!(!state.glass, "invalid style booleans keep solid");
        assert_eq!(warnings.len(), 3, "{warnings:?}");

        std::fs::remove_file(&dock).unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!state.light_theme && !state.glass, "a missing file keeps dark/solid");
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn failing_theme_or_glass_restores_only_that_field() {
        let mut state = app();
        state.toggle_light_theme();
        state.toggle_glass();
        assert!(state.light_theme && state.glass);
        assert!(state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Failed {
                kind: JobKind::Effects,
                error: "/tmp/dock.jsonc: could not edit `effects.dock`".to_owned(),
            },
        }));
        assert!(state.light_theme, "theme stays as chosen");
        assert!(!state.glass, "only the effect switch restores");
        assert_eq!(state.effects.dock.mode, EffectMode::Opaque);
        assert!(state.error.is_some());
    }

    #[test]
    fn dock_dots_and_tooltip_are_read_with_defaults_and_warnings() {
        let dir = temp_dir("dockprefs");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(
            &dock,
            r#"{"dots":{"show":false},"tooltip":{"enabled":false},"monitors":{"mode":"all","selected":[]}}"#,
        )
        .unwrap();
        let (state, warnings) =
            App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!state.dots);
        assert!(!state.tooltip);

        std::fs::write(&dock, r#"{"dots":{"show":"yes"},"tooltip":3}"#).unwrap();
        let (state, warnings) =
            App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(state.dots, "an invalid dots value keeps the default");
        assert!(state.tooltip, "a non-object tooltip keeps the default");
        assert_eq!(warnings.len(), 2, "{warnings:?}");

        std::fs::remove_file(&dock).unwrap();
        let (state, warnings) =
            App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(state.dots && state.tooltip, "a missing file keeps both defaults");
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn switch_words_resolve_spanish_from_the_setting_or_locale() {
        assert_eq!(switch_words("es", &[]), ("SÍ", "NO"));
        assert_eq!(switch_words("en", &[("LANG", "es_ES.UTF-8")]), ("ON", "OFF"));
        assert_eq!(switch_words("auto", &[("LANG", "en_US.UTF-8")]), ("ON", "OFF"));
        assert_eq!(switch_words("auto", &[("LANG", "es_ES.UTF-8")]), ("SÍ", "NO"));
        assert_eq!(
            switch_words("auto", &[("LC_ALL", "es_MX.UTF-8"), ("LANG", "en_US.UTF-8")]),
            ("SÍ", "NO")
        );
        assert_eq!(switch_words("auto", &[("LANGUAGE", "fr:es")]), ("SÍ", "NO"));
        assert_eq!(switch_words("auto", &[("LANG", "C")]), ("ON", "OFF"));
        assert_eq!(switch_words("auto", &[]), ("ON", "OFF"));
    }

    #[test]
    fn escape_closes_and_other_keys_pass_through() {
        let mut state = app();
        let mut tx = Tx::default();
        let escape = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(on_key(&mut state, &escape, &mut tx));
        let tab = KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        };
        assert!(!on_key(&mut state, &tab, &mut tx));
    }

    #[test]
    fn path_helpers_follow_the_component_overrides() {
        assert!(dock_path_from(Some(OsString::from("/tmp/dock.jsonc")))
            .unwrap()
            .ends_with("dock.jsonc"));
        let fallback = dock_path_from(Some(OsString::new())).expect("a config folder");
        assert!(fallback.ends_with("omynix/apps/omn-dock/dock.jsonc"));
        assert!(bar_path_from(Some(OsString::from("/tmp/settings.jsonc")))
            .unwrap()
            .ends_with("settings.jsonc"));
        let fallback = bar_path_from(Some(OsString::new())).expect("a config folder");
        assert!(fallback.ends_with("omynix/apps/omn-bar/settings.jsonc"));
        assert!(profile_path_from(Some(OsString::from("/tmp/effect-profiles.jsonc")))
            .unwrap()
            .ends_with("effect-profiles.jsonc"));
        let fallback = profile_path_from(Some(OsString::new())).expect("a config folder");
        assert!(fallback.ends_with("omynix/apps/omn-settings/effect-profiles.jsonc"));
    }

    #[test]
    fn bar_settings_parse_defaults_thick_language_and_monitors() {
        let mut warnings = Vec::new();
        let ok = parse_bar_for_test(
            r##"{"thick_borders": false, "language": "es", "monitors": {"mode": "selected", "selected": ["DP-1"]}}"##,
            &mut warnings,
        );
        assert!(warnings.is_empty());
        assert!(!ok.thick);
        assert_eq!(ok.language, "es");
        assert_eq!(ok.monitors.unwrap().selected, vec!["DP-1"]);

        let mut warnings = Vec::new();
        let bad = parse_bar_for_test(r#"{"thick_borders": 1, "language": 3}"#, &mut warnings);
        assert!(bad.thick);
        assert_eq!(bad.language, "auto");
        assert!(bad.monitors.is_none());
        assert_eq!(warnings.len(), 2);
    }

    /// Parse a JSON string through the same rules as a bar settings file.
    fn parse_bar_for_test(text: &str, warnings: &mut Vec<String>) -> BarSettings {
        let value: Value = serde_json::from_str(&jsonc::normalize(text)).expect("test JSON");
        let object = value.as_object().expect("test object");
        let mut settings = BarSettings {
            thick: true,
            language: "auto".to_owned(),
            light_theme: false,
            glass: true,
            effects: Effects::default(),
            monitors: None,
            bluetooth: BluetoothSettings::default(),
        };
        settings.thick = match object.get("thick_borders") {
            None => true,
            Some(Value::Bool(thick)) => *thick,
            Some(_) => {
                warnings.push("\"thick_borders\" is not a boolean; keeping the default".to_owned());
                true
            }
        };
        settings.language = match object.get("language") {
            None => "auto".to_owned(),
            Some(Value::String(code)) if !code.trim().is_empty() => code.trim().to_owned(),
            Some(_) => {
                warnings.push("\"language\" is not a non-empty string; using \"auto\"".to_owned());
                "auto".to_owned()
            }
        };
        if let Some(value) = object.get("monitors") {
            settings.monitors = Some(Monitors::from_value(value, "monitors", warnings));
        }
        settings
    }
    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "omn-settings-app-{name}-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).unwrap_or(());
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn dock_monitors_win_then_bar_then_default_fallthrough() {
        let dir = temp_dir("precedence");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let displays_value = displays();
        std::fs::write(
            &dock,
            r#"{"monitors":{"mode":"selected","selected":["DP-1"]}}"#,
        )
        .unwrap();
        std::fs::write(
            &bar,
            r#"{"thick_borders":false,"language":"es","monitors":{"mode":"selected","selected":["HDMI-A-1"]}}"#,
        )
        .unwrap();
        let (state, warnings) =
            App::load_from_paths(displays_value.clone(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(state.monitors.selected, vec!["DP-1"]);
        assert!(!state.thick_borders);
        assert_eq!(state.language, "es");

        // A dock without the key falls through to the bar value.
        std::fs::write(&dock, r#"{"pinnedApps":[]}"#).unwrap();
        let (state, warnings) =
            App::load_from_paths(displays_value.clone(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(state.monitors.selected, vec!["HDMI-A-1"]);

        // A malformed dock falls through for display and is reported.
        std::fs::write(&dock, "{ broken").unwrap();
        let (state, warnings) =
            App::load_from_paths(displays_value.clone(), Some(&dock), Some(&bar), None);
        assert_eq!(state.monitors.selected, vec!["HDMI-A-1"]);
        assert!(
            warnings
                .iter()
                .any(|warning| warning.contains(&dock.display().to_string())),
            "{warnings:?}"
        );

        // Both missing or malformed falls back to the default.
        std::fs::write(&bar, "{ broken").unwrap();
        let (state, _warnings) =
            App::load_from_paths(displays_value, Some(&dock), Some(&bar), None);
        assert_eq!(state.monitors, Monitors::default());
        assert!(state.thick_borders);
        assert_eq!(state.language, "auto");
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn bar_theme_and_glass_toggle_independently_and_queue_their_jobs() {
        let mut state = app();
        assert!(!state.bar_light_theme && state.bar_glass);
        assert!(!state.saved_bar_light_theme && state.saved_bar_glass);
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        state.toggle_bar_light_theme();
        assert!(state.bar_light_theme);
        assert!(state.bar_glass, "bar theme does not touch bar glass");
        state.toggle_bar_glass();
        assert!(!state.bar_glass);
        assert_eq!(state.effects.bar.mode, EffectMode::Opaque);
        assert!(state.bar_light_theme, "bar glass does not touch bar theme");
        assert!(!state.saved_bar_light_theme && state.saved_bar_glass);
        let jobs: Vec<Job> = receiver.try_iter().collect();
        assert_eq!(jobs.len(), 2);
        assert!(matches!(jobs[0], Job::BarTheme { value: true, generation: 1 }));
        assert!(matches!(
            jobs[1],
            Job::Effects { generation: 2, effects } if effects.bar.mode == EffectMode::Opaque
        ));
        state.apply_completion(Completion {
            generation: 1,
            outcome: Outcome::Saved(Saved::BarTheme(true)),
        });
        let saved_effects = state.effects;
        state.apply_completion(Completion {
            generation: 2,
            outcome: Outcome::Saved(Saved::Effects(saved_effects)),
        });
        assert!(state.saved_bar_light_theme && !state.saved_bar_glass);
    }

    #[test]
    fn bar_theme_and_glass_are_read_with_defaults_and_warnings() {
        let dir = temp_dir("bartheme");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        std::fs::write(&bar, r#"{"theme":"light","style":{"glass":false}}"#).unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(state.bar_light_theme && !state.bar_glass);
        assert!(state.bar_light_theme, "bar theme is independent of dock");
        assert!(!state.light_theme && !state.glass, "dock defaults stay dark/solid");

        std::fs::write(&bar, r#"{"theme":"sepia","style":{"glass":"yes"}}"#).unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(!state.bar_light_theme);
        assert!(state.bar_glass, "bar glass defaults on");
        assert!(warnings.iter().any(|w| w.contains("theme")), "{warnings:?}");
        assert!(
            warnings.iter().any(|w| w.contains("style.glass")),
            "{warnings:?}"
        );

        std::fs::remove_file(&bar).unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!state.bar_light_theme && state.bar_glass);
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn failing_bar_theme_or_glass_restores_only_that_field() {
        let mut state = app();
        state.toggle_bar_light_theme();
        state.toggle_bar_glass();
        assert!(state.bar_light_theme && !state.bar_glass);
        state.apply_completion(Completion {
            generation: state.generation,
            outcome: Outcome::Failed {
                kind: JobKind::Effects,
                error: "settings.jsonc: malformed".to_owned(),
            },
        });
        assert!(state.bar_light_theme, "bar theme stays as chosen");
        assert!(state.bar_glass, "bar glass restores its last saved value");
        state.toggle_bar_light_theme();
        state.apply_completion(Completion {
            generation: state.generation,
            outcome: Outcome::Failed {
                kind: JobKind::BarTheme,
                error: "settings.jsonc: malformed".to_owned(),
            },
        });
        assert!(!state.bar_light_theme);
    }

    #[test]
    fn effects_surface_accessors_clamp_and_queue_effects_jobs() {
        let mut state = app();
        assert_eq!(
            state.surface_effects(EffectSurface::Bar),
            SurfaceEffects::bar_defaults()
        );
        assert_eq!(
            state.surface_effects(EffectSurface::Popups),
            SurfaceEffects::popups_defaults()
        );
        assert_eq!(
            state.surface_effects(EffectSurface::Dock),
            SurfaceEffects::dock_defaults()
        );
        assert!(state.bar_glass);
        assert!(!state.glass);

        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        let mut simulated = SurfaceEffects::bar_defaults();
        simulated.mode = EffectMode::Simulated;
        simulated.opacity = 0.31;
        state.set_surface_effects(EffectSurface::Bar, simulated);
        assert_eq!(state.effects.bar, simulated);
        assert!(state.bar_glass, "simulated is still non-opaque");
        match receiver.try_recv().expect("effect job") {
            Job::Effects { generation, effects } => {
                assert_eq!(generation, 1);
                assert_eq!(effects.bar, simulated);
            }
            other => panic!("unexpected job: {other:?}"),
        }
        state.set_surface_effects(EffectSurface::Bar, simulated);
        assert!(receiver.try_recv().is_err(), "unchanged effects queue nothing");

        let mut opaque = simulated;
        opaque.mode = EffectMode::Opaque;
        state.set_surface_effects(EffectSurface::Bar, opaque);
        assert!(!state.bar_glass, "opaque turns the bar glass switch off");
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::Effects { generation: 2, .. }
        ));

        let mut dock = state.surface_effects(EffectSurface::Dock);
        dock.mode = EffectMode::Compositor;
        state.set_surface_effects(EffectSurface::Dock, dock);
        assert!(state.glass, "compositor turns the dock glass switch on");
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::Effects { generation: 3, effects } if effects.dock.mode == EffectMode::Compositor
        ));

        let mut wild = SurfaceEffects::popups_defaults();
        wild.opacity = 0.0;
        wild.border = 99.0;
        wild.blur_sigma = 1000.0;
        wild.frost = 2.0;
        state.set_surface_effects(EffectSurface::Popups, wild);
        let clamped = state.surface_effects(EffectSurface::Popups);
        assert_eq!(clamped.opacity, 0.05);
        assert_eq!(clamped.border, 4.0);
        assert_eq!(clamped.blur_sigma, 80.0);
        assert_eq!(clamped.frost, 1.0);
    }

    #[test]
    fn glass_switches_update_effect_modes_and_queue_effects_jobs() {
        let mut state = app();
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        state.toggle_glass();
        assert!(state.glass);
        assert_eq!(state.effects.dock.mode, EffectMode::Auto);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::Effects { generation: 1, effects } if effects.dock.mode == EffectMode::Auto
        ));
        state.toggle_glass();
        assert!(!state.glass);
        assert_eq!(state.effects.dock.mode, EffectMode::Opaque);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::Effects { generation: 2, effects } if effects.dock.mode == EffectMode::Opaque
        ));

        state.toggle_bar_glass();
        assert!(!state.bar_glass);
        assert_eq!(state.effects.bar.mode, EffectMode::Opaque);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::Effects { generation: 3, effects } if effects.bar.mode == EffectMode::Opaque
        ));
        state.toggle_bar_glass();
        assert!(state.bar_glass);
        assert_eq!(state.effects.bar.mode, EffectMode::Auto);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::Effects { generation: 4, effects } if effects.bar.mode == EffectMode::Auto
        ));
    }

    #[test]
    fn profile_actions_queue_jobs_update_display_and_reject_invalid_names() {
        let initial = Effects::default();
        let mut night = initial;
        night.bar.mode = EffectMode::Simulated;
        night.bar.opacity = 0.66;
        night.popups.mode = EffectMode::Simulated;
        night.dock.mode = EffectMode::Compositor;
        night.dock.opacity = 0.72;

        let mut state = app();
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);

        state.profile_name = TextEdit::new("   ");
        state.save_profile();
        assert!(state.profiles.profiles.is_empty());
        assert!(
            state
                .error
                .as_deref()
                .is_some_and(|error| error.contains("empty")),
            "empty name reports inline: {:?}",
            state.error
        );
        assert!(receiver.try_recv().is_err(), "an invalid name queues no write");

        state.error = None;
        state.effects = night;
        state.bar_glass = true;
        state.glass = true;
        state.profile_name = TextEdit::new("  Night  ");
        state.save_profile();
        assert!(state.error.is_none(), "{:?}", state.error);
        assert_eq!(state.profiles.profiles.len(), 1);
        assert_eq!(state.profiles.profiles[0].name, "Night");
        assert_eq!(state.profiles.profile("Night"), Some(&night));
        match receiver.try_recv().expect("profile add job") {
            Job::ProfileAdd {
                generation,
                name,
                effects,
            } => {
                assert_eq!(generation, 1);
                assert_eq!(name, "Night");
                assert_eq!(effects, night);
            }
            other => panic!("unexpected job: {other:?}"),
        }

        state.profile_name = TextEdit::new("Night");
        state.save_profile();
        assert!(
            state
                .error
                .as_deref()
                .is_some_and(|error| error.contains("already exists")),
            "duplicate name reports inline: {:?}",
            state.error
        );
        assert!(receiver.try_recv().is_err());

        state.error = None;
        state.effects = initial;
        state.bar_glass = true;
        state.glass = false;
        state.apply_profile("Night");
        assert_eq!(state.profiles.active.as_deref(), Some("Night"));
        assert_eq!(state.profiles.base, Some(initial));
        assert_eq!(state.effects, night);
        assert!(state.bar_glass && state.glass, "apply mirrors glass switches");
        match receiver.try_recv().expect("profile apply job") {
            Job::ProfileApply { generation, name } => {
                assert_eq!(generation, 2);
                assert_eq!(name, "Night");
            }
            other => panic!("unexpected job: {other:?}"),
        }

        let mut updated = night;
        updated.bar.opacity = 0.81;
        updated.popups.mode = EffectMode::Opaque;
        state.effects = updated;
        state.update_profile();
        assert!(state.error.is_none(), "{:?}", state.error);
        assert_eq!(state.profiles.profile("Night"), Some(&updated));
        assert_eq!(state.profiles.base, Some(initial), "update keeps the base");
        match receiver.try_recv().expect("profile update job") {
            Job::ProfileUpdate {
                generation,
                name,
                effects,
            } => {
                assert_eq!(generation, 3);
                assert_eq!(name, "Night");
                assert_eq!(effects, updated);
            }
            other => panic!("unexpected job: {other:?}"),
        }

        let mut day = updated;
        day.dock.mode = EffectMode::Opaque;
        day.dock.opacity = 0.9;
        state.effects = day;
        state.glass = false;
        state.profile_name = TextEdit::new("Day");
        state.save_profile();
        assert_eq!(state.profiles.profiles.len(), 2);
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::ProfileAdd { generation: 4, name, .. } if name == "Day"
        ));

        state.error = None;
        state.delete_profile("Night");
        assert_eq!(
            state.error.as_deref(),
            Some("unapply the active profile before deleting it")
        );
        assert!(receiver.try_recv().is_err());
        assert!(state.profiles.profile("Night").is_some());

        state.error = None;
        state.delete_profile("Day");
        assert!(state.error.is_none(), "{:?}", state.error);
        assert!(state.profiles.profile("Day").is_none());
        assert!(matches!(
            receiver.try_recv().unwrap(),
            Job::ProfileDelete { generation: 5, name } if name == "Day"
        ));

        state.unapply_profile();
        assert_eq!(state.effects, initial);
        assert_eq!(state.profiles.active, None);
        assert_eq!(state.profiles.base, None);
        assert!(state.bar_glass);
        assert!(!state.glass);
        assert_eq!(receiver.try_recv().unwrap(), Job::ProfileUnapply { generation: 6 });

        state.unapply_profile();
        assert!(receiver.try_recv().is_err(), "unapply without active is a no-op");
    }

    #[test]
    fn failing_effect_or_profile_action_restores_display_and_flags() {
        let mut initial = Effects::default();
        initial.bar.opacity = 0.33;
        let mut night = initial;
        night.bar.mode = EffectMode::Simulated;
        night.dock.mode = EffectMode::Compositor;

        let mut state = app();
        state.effects = initial;
        state.saved_effects = initial;
        state.bar_glass = true;
        state.glass = false;
        state.profiles.add_profile("Night", night).unwrap();
        state.saved_profiles = state.profiles.clone();

        state.apply_profile("Night");
        assert_eq!(state.effects, night);
        assert_eq!(state.profiles.active.as_deref(), Some("Night"));
        assert!(state.bar_glass && state.glass);
        assert!(state.apply_completion(Completion {
            generation: state.generation,
            outcome: Outcome::Failed {
                kind: JobKind::ProfileApply,
                error: "/tmp/effect-profiles.jsonc: permission denied".to_owned(),
            },
        }));
        assert_eq!(state.effects, initial);
        assert_eq!(state.profiles, state.saved_profiles);
        assert_eq!(state.profiles.active, None);
        assert!(state.bar_glass);
        assert!(!state.glass);
        assert!(
            state
                .error
                .as_deref()
                .is_some_and(|error| error.contains("effect-profiles.jsonc"))
        );

        let mut changed = initial;
        changed.bar.mode = EffectMode::Opaque;
        changed.dock.mode = EffectMode::Auto;
        state.set_surface_effects(EffectSurface::Bar, changed.bar);
        state.set_surface_effects(EffectSurface::Dock, changed.dock);
        assert!(!state.bar_glass && state.glass);
        assert!(state.apply_completion(Completion {
            generation: state.generation,
            outcome: Outcome::Failed {
                kind: JobKind::Effects,
                error: "settings.jsonc: disk full".to_owned(),
            },
        }));
        assert_eq!(state.effects, initial);
        assert!(state.bar_glass);
        assert!(!state.glass);
        assert!(state.error.is_some());
    }


    #[test]
    fn bluetooth_settings_are_read_with_defaults_and_warnings() {
        let dir = temp_dir("bluetoothread");
        let dock = dir.join("dock.jsonc");
        let bar = dir.join("settings.jsonc");
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(state.saved_bluetooth, omn_config::BluetoothSettings::default());
        assert_eq!(state.bluetooth_downloads.text, "~/Downloads/bluetooth");
        assert_eq!(state.bluetooth_opener.text, "nautilus");
        assert!(!state.bluetooth_downloads_dirty && !state.bluetooth_opener_dirty);

        std::fs::write(
            &bar,
            r#"{"bluetooth":{"downloads_dir":"/tmp/in","opener":"nautilus --new-window"}}"#,
        )
        .unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(state.saved_bluetooth.downloads_dir, "/tmp/in");
        assert_eq!(state.saved_bluetooth.opener, "nautilus --new-window");
        assert_eq!(state.bluetooth_downloads.text, "/tmp/in");
        assert_eq!(state.bluetooth_opener.text, "nautilus --new-window");

        std::fs::write(
            &bar,
            r#"{"bluetooth":{"downloads_dir":"relative","opener":"nautilus '"}}"#,
        )
        .unwrap();
        let (state, warnings) = App::load_from_paths(displays(), Some(&dock), Some(&bar), None);
        assert_eq!(state.saved_bluetooth, omn_config::BluetoothSettings::default());
        assert_eq!(state.bluetooth_downloads.text, "~/Downloads/bluetooth");
        assert_eq!(state.bluetooth_opener.text, "nautilus");
        assert!(warnings.iter().any(|w| w.contains("bluetooth.downloads_dir")), "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("bluetooth.opener")), "{warnings:?}");
        std::fs::remove_dir_all(&dir).unwrap_or(());
    }

    #[test]
    fn saving_bluetooth_validates_both_fields_and_queues_one_job() {
        let mut state = app();
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        for (downloads, opener) in [
            ("", "nautilus"),
            ("Downloads/bluetooth", "nautilus"),
            ("~bob/x", "nautilus"),
            ("/tmp/x", ""),
            ("/tmp/x", "nautilus --new-window '"),
        ] {
            state.bluetooth_downloads = TextEdit::new(downloads);
            state.bluetooth_opener = TextEdit::new(opener);
            state.bluetooth_downloads_dirty = true;
            state.bluetooth_opener_dirty = true;
            state.save_bluetooth();
            assert!(state.error.is_some(), "{downloads:?} / {opener:?}");
            assert!(state.bluetooth_downloads_dirty && state.bluetooth_opener_dirty);
            assert!(receiver.try_recv().is_err(), "invalid input queues no job");
        }

        state.bluetooth_downloads = TextEdit::new("  /tmp/in  ");
        state.bluetooth_opener = TextEdit::new("  nautilus --new-window  ");
        state.bluetooth_downloads_dirty = true;
        state.bluetooth_opener_dirty = true;
        state.save_bluetooth();
        assert!(state.error.is_none(), "{:?}", state.error);
        let job = receiver.try_recv().expect("one job");
        assert!(receiver.try_recv().is_err());
        match job {
            Job::Bluetooth { generation, value } => {
                assert_eq!(generation, 1);
                assert_eq!(
                    value,
                    omn_config::BluetoothSettings {
                        downloads_dir: "/tmp/in".to_owned(),
                        opener: "nautilus --new-window".to_owned(),
                    }
                );
            }
            other => panic!("unexpected job: {other:?}"),
        }
        assert!(!state.bluetooth_downloads_dirty && !state.bluetooth_opener_dirty);
    }

    #[test]
    fn bluetooth_completion_updates_clean_drafts_and_failure_restores_saved_values() {
        let mut state = app();
        let (sender, receiver) = mpsc::channel();
        state.attach_worker(sender);
        state.edit_bluetooth_downloads().text = "  /tmp/in  ".to_owned();
        state.edit_bluetooth_opener().text = "  nautilus --new-window  ".to_owned();
        assert!(state.bluetooth_downloads_dirty && state.bluetooth_opener_dirty);
        state.save_bluetooth();
        assert!(!state.bluetooth_downloads_dirty && !state.bluetooth_opener_dirty);
        let Job::Bluetooth { generation, .. } = receiver.try_recv().unwrap() else {
            panic!("expected bluetooth job");
        };
        assert_eq!(generation, 1);
        assert!(state.apply_completion(Completion {
            generation: 1,
            outcome: Outcome::Saved(Saved::Bluetooth(omn_config::BluetoothSettings {
                downloads_dir: "/tmp/in".to_owned(),
                opener: "nautilus --new-window".to_owned(),
            })),
        }));
        assert_eq!(state.saved_bluetooth.downloads_dir, "/tmp/in");
        assert_eq!(state.bluetooth_downloads.text, "/tmp/in");
        assert_eq!(state.bluetooth_opener.text, "nautilus --new-window");

        state.bluetooth_downloads = TextEdit::new("/tmp/next");
        state.save_bluetooth();
        let Job::Bluetooth { generation: job_2, .. } = receiver.try_recv().unwrap() else {
            panic!("expected bluetooth job");
        };
        assert_eq!(job_2, 2);
        state.edit_bluetooth_opener().text = "dolphin".to_owned();
        assert!(state.apply_completion(Completion {
            generation: job_2,
            outcome: Outcome::Saved(Saved::Bluetooth(omn_config::BluetoothSettings {
                downloads_dir: "/tmp/next".to_owned(),
                opener: "nautilus".to_owned(),
            })),
        }));
        assert_eq!(state.saved_bluetooth.downloads_dir, "/tmp/next");
        assert_eq!(state.bluetooth_downloads.text, "/tmp/next");
        assert_eq!(state.bluetooth_opener.text, "dolphin", "dirty draft survives");
        assert!(state.bluetooth_opener_dirty);

        state.bluetooth_downloads = TextEdit::new("/tmp/fail");
        state.bluetooth_opener = TextEdit::new("nautilus");
        state.save_bluetooth();
        let Job::Bluetooth { generation: job_3, .. } = receiver.try_recv().unwrap() else {
            panic!("expected bluetooth job");
        };
        assert_eq!(job_3, 3);
        assert!(state.apply_completion(Completion {
            generation: job_3,
            outcome: Outcome::Failed {
                kind: JobKind::Bluetooth,
                error: "/tmp/settings.jsonc: permission denied".to_owned(),
            },
        }));
        assert_eq!(state.bluetooth_downloads.text, "/tmp/next");
        assert_eq!(state.bluetooth_opener.text, "nautilus");
        assert!(!state.bluetooth_downloads_dirty && !state.bluetooth_opener_dirty);
        assert!(
            state
                .error
                .as_deref()
                .is_some_and(|error| error.contains("settings.jsonc"))
        );
    }

    #[test]
    fn external_refresh_updates_clean_bluetooth_drafts_but_not_dirty_ones() {
        let mut state = app();
        state.saved_bluetooth = omn_config::BluetoothSettings::default();
        state.bluetooth_downloads = TextEdit::new("~/Downloads/bluetooth");
        state.bluetooth_opener = TextEdit::new("nautilus");
        state.edit_bluetooth_opener().text = "dolphin".to_owned();
        let external_bluetooth = omn_config::BluetoothSettings {
            downloads_dir: "/tmp/ext".to_owned(),
            opener: "thunar".to_owned(),
        };
        let external = DiskState {
            monitors: Monitors::default(),
            thick_borders: true,
            language: "auto".to_owned(),
            dots: true,
            tooltip: true,
            light_theme: false,
            glass: false,
            bar_light_theme: false,
            bar_glass: true,
            effects: Effects::default(),
            profiles: omn_config::ProfileStore::default(),
            bluetooth: external_bluetooth.clone(),
            warnings: Vec::new(),
        };
        assert!(state.apply_external(&external, 0));
        assert_eq!(state.saved_bluetooth, external_bluetooth);
        assert_eq!(state.bluetooth_downloads.text, "/tmp/ext");
        assert_eq!(state.bluetooth_opener.text, "dolphin", "dirty opener stays");
        assert!(state.bluetooth_opener_dirty);

        state.bluetooth_opener_dirty = false;
        assert!(state.apply_external(&external, 0));
        assert_eq!(state.bluetooth_opener.text, "thunar");
    }
}
