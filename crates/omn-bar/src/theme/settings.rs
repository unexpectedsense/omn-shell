//! The bar's own preferences: `~/.config/omynix/apps/omn-bar/settings.jsonc`, or
//! `$OMN_BAR_SETTINGS`.
//!
//! The file holds the popup border weight (the control card's `Thick borders` switch), the
//! language (`"auto"` or a catalog code), the bar's theme and glass style, and the monitor
//! selection:
//!
//! ```jsonc
//! {
//!   // Popup cards: a 2 pt border when true, the 1 pt one when false.
//!   "thick_borders": true,
//!   // "auto" follows the system locale; any code in lang/ selects that catalog.
//!   "language": "auto",
//!   // The bar's appearance: "dark" (the default slate) or "light".
//!   "theme": "dark",
//!   // The frosted glass treatment. true draws the translucent tint and asks the compositor for
//!   // behind-window blur when available; false skips the blur material and uses a dense solid
//!   // tint. Applies live to the bar and its Wi-Fi, sound and control-centre cards.
//!   "style": {
//!     "glass": true
//!   },
//!   // Which displays draw the bar. "all" draws every display; "selected" draws only the listed
//!   // connector names (Display.name, e.g. "DP-1"). A newly connected display needs a restart.
//!   "monitors": {
//!     "mode": "all",
//!     "selected": []
//!   }
//! }
//! ```
//!
//! The file is read at start-up, written with the documented defaults on the first run, and
//! saved by the switch or the selector with a targeted JSONC edit that keeps comments, key order
//! and unknown keys. Deleting it brings back the defaults. One [`Borders`] handle is shared by
//! every display and both popup cards, so a flip shows everywhere at once without a channel;
//! [`Language`] shares the same file and the same value, and the monitor selection is shared the
//! same way.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use omn_config::{
    BluetoothSettings, EffectMode, Effects, Monitors, SurfaceEffects, DEFAULT_OPENER, defaults,
    legacy_mode, parse_bluetooth, parse_command, parse_effects, read_or_default,
    resolve_downloads_dir, set_path, write_atomic,
};
use serde_json::Value;

use crate::theme::jsonc;

use super::effects;

/// The border a popup card draws when the switch is on, and the thinner one when it is off.
pub const THICK_WIDTH: f32 = 2.0;
pub const THIN_WIDTH: f32 = 1.0;

/// The value a missing, unreadable or malformed file falls back to.
const DEFAULT_THICK: bool = true;
/// Following the system locale is the default language setting.
pub const DEFAULT_LANGUAGE: &str = "auto";
/// The default appearance is dark, matching the dock and the shipped snapshots.
pub const DEFAULT_LIGHT_THEME: bool = false;
/// The default keeps the bar's frosted glass treatment.
pub const DEFAULT_GLASS: bool = true;

/// The values read from `settings.jsonc`.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved {
    pub(crate) thick: bool,
    pub(crate) language: String,
    pub(crate) light_theme: bool,
    pub(crate) glass: bool,
    pub(crate) bar_effects: SurfaceEffects,
    pub(crate) popups_effects: SurfaceEffects,
    pub(crate) monitors: Monitors,
    pub(crate) bluetooth: BluetoothSettings,
}

type AppearanceHook = Arc<dyn Fn() + Send + Sync>;

/// The runtime's repaint callback for live appearance changes, installed once at start-up.
static APPEARANCE_HOOK: Mutex<Option<AppearanceHook>> = Mutex::new(None);

/// Registers the callback the theme and glass setters use to repaint every bar surface.
pub fn on_appearance_change(hook: AppearanceHook) {
    if let Ok(mut guard) = APPEARANCE_HOOK.lock() {
        *guard = Some(hook);
    }
}

fn notify_appearance() {
    if let Ok(guard) = APPEARANCE_HOOK.lock()
        && let Some(hook) = guard.as_ref()
    {
        hook();
    }
}

fn effects_from_glass(glass: bool) -> Effects {
    let mut effects = Effects::default();
    let mode = legacy_mode(Some(glass), None, EffectMode::Auto);
    effects.bar.mode = mode;
    effects.popups.mode = mode;
    effects
}

/// The shared border preference: one value for every display and both popup cards.
#[derive(Clone)]
pub struct Borders {
    thick: Arc<AtomicBool>,
    /// The language setting shared with [`Borders::language`].
    language: Arc<RwLock<String>>,
    /// The monitor selection shared with the runtime's per-display mask.
    monitors: Arc<RwLock<Monitors>>,
    /// Whether the light theme is selected.
    light: Arc<AtomicBool>,
    /// Whether the frosted glass treatment is on.
    glass: Arc<AtomicBool>,
    /// Portable effect settings for the bar and its popup cards.
    effects: Arc<RwLock<Effects>>,
    /// Bluetooth file-transfer settings shared with the panel and OBEX receiver.
    bluetooth: Arc<RwLock<BluetoothSettings>>,
    /// Where [`Borders::flip`] and [`Language::set`] save; `None` for previews and tests.
    path: Option<PathBuf>,
}

impl Borders {
    /// A handle with no file behind it, for previews and tests.
    pub fn detached(thick: bool) -> Borders {
        Borders::with_state(
            None,
            thick,
            DEFAULT_LANGUAGE,
            Monitors::default(),
            DEFAULT_LIGHT_THEME,
            DEFAULT_GLASS,
            effects_from_glass(DEFAULT_GLASS),
            BluetoothSettings::default(),
        )
    }

    /// A detached handle with explicit appearance values, for preview scenes and tests.
    pub fn detached_with(thick: bool, light_theme: bool, glass: bool) -> Borders {
        Borders::with_state(
            None,
            thick,
            DEFAULT_LANGUAGE,
            Monitors::default(),
            light_theme,
            glass,
            effects_from_glass(glass),
            BluetoothSettings::default(),
        )
    }

    /// A detached handle for headless popup-card previews: pins the popups to `compositor` and
    /// their dense legacy alpha because headless runs report no backdrop support, while the
    /// captures keep the material and tint the previous glass look drew. The live default stays
    /// `auto`.
    pub fn detached_compositor_with(thick: bool, light_theme: bool) -> Borders {
        let dense = if light_theme { 0.86 } else { 0.78 };
        let mut effects = effects_from_glass(true);
        effects.popups.mode = EffectMode::Compositor;
        effects.popups.opacity = dense;
        Borders::with_state(
            None,
            thick,
            DEFAULT_LANGUAGE,
            Monitors::default(),
            light_theme,
            true,
            effects,
            BluetoothSettings::default(),
        )
    }

    /// [`Self::detached_compositor_with`] in the dark theme.
    pub fn detached_compositor(thick: bool) -> Borders {
        Self::detached_compositor_with(thick, false)
    }

    #[cfg(test)]
    fn with_path(path: Option<PathBuf>, thick: bool, language: &str) -> Borders {
        Borders::with_state(
            path,
            thick,
            language,
            Monitors::default(),
            DEFAULT_LIGHT_THEME,
            DEFAULT_GLASS,
            effects_from_glass(DEFAULT_GLASS),
            BluetoothSettings::default(),
        )
    }

    fn with_state(
        path: Option<PathBuf>,
        thick: bool,
        language: &str,
        monitors: Monitors,
        light_theme: bool,
        glass: bool,
        effects: Effects,
        bluetooth: BluetoothSettings,
    ) -> Borders {
        Borders {
            thick: Arc::new(AtomicBool::new(thick)),
            language: Arc::new(RwLock::new(language.to_owned())),
            monitors: Arc::new(RwLock::new(monitors)),
            light: Arc::new(AtomicBool::new(light_theme)),
            glass: Arc::new(AtomicBool::new(glass)),
            effects: Arc::new(RwLock::new(effects)),
            bluetooth: Arc::new(RwLock::new(bluetooth)),
            path,
        }
    }

    /// The language setting, sharing this handle's saved value.
    pub fn language(&self) -> Language {
        Language {
            setting: Arc::clone(&self.language),
            path: self.path.clone(),
        }
    }

    /// The monitor selection last read from the file.
    pub fn monitors(&self) -> Monitors {
        self.monitors
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    /// Whether the cards draw the thick border.
    pub fn thick(&self) -> bool {
        self.thick.load(Ordering::Relaxed)
    }

    /// Whether the dark theme is selected.
    pub fn dark(&self) -> bool {
        !self.light.load(Ordering::Relaxed)
    }

    /// Whether the light theme is selected.
    pub fn light(&self) -> bool {
        self.light.load(Ordering::Relaxed)
    }

    /// Whether the frosted glass treatment is on.
    pub fn glass(&self) -> bool {
        self.glass.load(Ordering::Relaxed)
    }

    pub fn bar_effects(&self) -> SurfaceEffects {
        self.effects
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .bar
    }

    pub fn popups_effects(&self) -> SurfaceEffects {
        self.effects
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .popups
    }

    /// Updates the bar surface effect settings, saves the effects block when attached, and
    /// repaints.
    #[allow(dead_code)]
    pub fn set_bar_effects(&self, next: SurfaceEffects) {
        let (bar, popups, glass) = {
            let mut guard = self.effects.write().unwrap_or_else(|err| err.into_inner());
            guard.bar = next;
            (guard.bar, guard.popups, effects::is_glass(guard.bar))
        };
        self.glass.store(glass, Ordering::Relaxed);
        if let Some(path) = &self.path
            && let Err(err) = self.save_effects(path, bar, popups, glass)
        {
            eprintln!("omn-bar: settings: {}: {err}", path.display());
        }
        notify_appearance();
    }

    /// Updates the popup surface effect settings, saves the effects block when attached, and
    /// repaints.
    #[allow(dead_code)]
    pub fn set_popups_effects(&self, next: SurfaceEffects) {
        let (bar, popups, glass) = {
            let mut guard = self.effects.write().unwrap_or_else(|err| err.into_inner());
            guard.popups = next;
            (guard.bar, guard.popups, effects::is_glass(guard.bar))
        };
        if let Some(path) = &self.path
            && let Err(err) = self.save_effects(path, bar, popups, glass)
        {
            eprintln!("omn-bar: settings: {}: {err}", path.display());
        }
        notify_appearance();
    }

    /// Select light or dark, save the leaf when attached, and repaint every surface.
    pub fn set_light(&self, light: bool) {
        if self.light.load(Ordering::Relaxed) == light {
            return;
        }
        self.light.store(light, Ordering::Relaxed);
        let text = if light { "light" } else { "dark" };
        self.save("theme", &Value::String(text.to_owned()));
        notify_appearance();
    }

    /// Turn the frosted glass treatment on or off, save the leaf when attached, and repaint.
    pub fn set_glass(&self, glass: bool) {
        if self.glass.load(Ordering::Relaxed) == glass {
            return;
        }
        self.glass.store(glass, Ordering::Relaxed);
        let mode = if glass {
            EffectMode::Auto
        } else {
            EffectMode::Opaque
        };
        let (bar, popups) = {
            let mut guard = self.effects.write().unwrap_or_else(|err| err.into_inner());
            guard.bar.mode = mode;
            guard.popups.mode = mode;
            (guard.bar, guard.popups)
        };
        if let Some(path) = &self.path {
            if let Err(err) = self.save_effects(path, bar, popups, glass) {
                eprintln!("omn-bar: settings: {}: {err}", path.display());
            }
        } else {
            self.save("style.glass", &Value::Bool(glass));
        }
        notify_appearance();
    }

    fn save_effects(
        &self,
        path: &Path,
        bar: SurfaceEffects,
        popups: SurfaceEffects,
        legacy_glass: bool,
    ) -> io::Result<()> {
        let text = read_or_default(path, defaults::BAR_SETTINGS)?;
        let mut edited = set_path(&text, "style.glass", &Value::Bool(legacy_glass))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "could not edit style.glass"))?;
        edited = set_path(&edited, "effects.bar", &effects::surface_value(bar))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "could not edit effects.bar"))?;
        edited = set_path(&edited, "effects.popups", &effects::surface_value(popups))
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "could not edit effects.popups"))?;
        effects::validate(&edited).map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))?;
        parse(&edited).map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))?;
        write_atomic(path, &edited)
    }

    fn save(&self, key: &str, value: &Value) {
        if let Some(path) = &self.path
            && let Err(err) = edit_file(path, key, value)
        {
            eprintln!("omn-bar: settings: {}: {err}", path.display());
        }
    }

    /// Takes light/dark read from disk; returns whether it changed and repaints on a change.
    pub fn remember_light(&self, light: bool) -> bool {
        if self.light.swap(light, Ordering::Relaxed) != light {
            notify_appearance();
            true
        } else {
            false
        }
    }

    /// Takes the glass flag read from disk; returns whether it changed and repaints on a change.
    #[allow(dead_code)]
    pub fn remember_glass(&self, glass: bool) -> bool {
        let changed = self.glass.swap(glass, Ordering::Relaxed) != glass;
        {
            let mut guard = self.effects.write().unwrap_or_else(|err| err.into_inner());
            let mode = if glass {
                EffectMode::Auto
            } else {
                EffectMode::Opaque
            };
            guard.bar.mode = mode;
            guard.popups.mode = mode;
        }
        if changed {
            notify_appearance();
        }
        changed
    }

    /// Takes effect settings read from disk; returns whether the bar or popup settings changed.
    pub fn remember_effects(&self, next: Effects) -> bool {
        let changed = {
            let mut guard = self.effects.write().unwrap_or_else(|err| err.into_inner());
            let changed = guard.bar != next.bar || guard.popups != next.popups;
            guard.bar = next.bar;
            guard.popups = next.popups;
            changed
        };
        self.glass
            .store(effects::is_glass(next.bar), Ordering::Relaxed);
        if changed {
            notify_appearance();
        }
        changed
    }

    /// The card border width this preference asks for.
    pub fn width(&self) -> f32 {
        if self.thick() {
            THICK_WIDTH
        } else {
            THIN_WIDTH
        }
    }

    /// The live Bluetooth transfer settings.
    pub fn bluetooth(&self) -> BluetoothSettings {
        self.bluetooth
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    /// Resolves the live downloads folder with `home` as the `~` expansion target.
    fn downloads_dir_with(&self, home: Option<&Path>) -> PathBuf {
        resolve_downloads_dir(&self.bluetooth(), home)
    }

    /// Resolves the live downloads folder, warning once when `HOME` is missing for a `~` path.
    pub fn downloads_dir(&self) -> PathBuf {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        if home.is_none() && self.bluetooth().downloads_dir.starts_with('~') {
            static WARNED: std::sync::Once = std::sync::Once::new();
            WARNED.call_once(|| {
                eprintln!("omn-bar: bluetooth: HOME is not set; resolving the downloads folder relative to the working directory");
            });
        }
        self.downloads_dir_with(home.as_deref())
    }

    /// Splits the live opener command into program and arguments.
    pub fn opener_command(&self) -> (String, Vec<String>) {
        let opener = self.bluetooth().opener;
        parse_command(&opener).unwrap_or_else(|_| (DEFAULT_OPENER.to_owned(), Vec::new()))
    }

    /// Takes Bluetooth settings read from the file without writing them or repainting.
    pub fn remember_bluetooth(&self, next: BluetoothSettings) -> bool {
        let mut guard = self
            .bluetooth
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if *guard == next {
            return false;
        }
        *guard = next;
        true
    }

    /// Takes a border value read from the file without writing it back, so an external edit
    /// shows in every popup card.
    pub fn remember(&self, thick: bool) {
        self.thick.store(thick, Ordering::Relaxed);
    }

    /// Takes a monitor selection read from the file without writing it back. Returns whether it
    /// differs from the previous value, so the watcher knows to reapply the display mask.
    pub fn remember_monitors(&self, monitors: Monitors) -> bool {
        let mut guard = self
            .monitors
            .write()
            .unwrap_or_else(|err| err.into_inner());
        if *guard == monitors {
            return false;
        }
        *guard = monitors;
        true
    }

    /// Flips the preference, saving it when the handle has a file; returns the new value.
    pub fn flip(&self) -> bool {
        let next = !self.thick();
        self.thick.store(next, Ordering::Relaxed);
        if let Some(path) = &self.path
            && let Err(err) = edit_file(path, "thick_borders", &Value::Bool(next))
        {
            eprintln!("omn-bar: settings: {}: {err}", path.display());
        }
        next
    }
}

/// The saved language: `"auto"` follows the locale, any other code names a catalog.
#[derive(Clone)]
pub struct Language {
    setting: Arc<RwLock<String>>,
    path: Option<PathBuf>,
}

impl Language {
    /// A handle with no file behind it, for tests.
    #[cfg(test)]
    pub fn detached(setting: &str) -> Language {
        Language {
            setting: Arc::new(RwLock::new(setting.to_owned())),
            path: None,
        }
    }

    /// The saved setting: `"auto"` or a catalog code.
    pub fn setting(&self) -> String {
        self.setting
            .read()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    /// Saves a new setting with a targeted edit of the shared file.
    pub fn set(&self, code: &str) {
        *self
            .setting
            .write()
            .unwrap_or_else(|err| err.into_inner()) = code.to_owned();
        if let Some(path) = &self.path
            && let Err(err) = edit_file(path, "language", &Value::String(code.to_owned()))
        {
            eprintln!("omn-bar: settings: {}: {err}", path.display());
        }
    }

    /// Takes a value read from the file without writing it back, so an external edit shows.
    pub fn remember(&self, code: &str) {
        *self
            .setting
            .write()
            .unwrap_or_else(|err| err.into_inner()) = code.to_owned();
    }
}

/// The file's path: `$OMN_BAR_SETTINGS` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/omn-bar/settings.jsonc`.
pub fn path() -> Option<PathBuf> {
    path_from(std::env::var_os("OMN_BAR_SETTINGS"))
}

/// [`path`] with the environment override injected, so it is testable without mutating the
/// process environment.
fn path_from(env: Option<OsString>) -> Option<PathBuf> {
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

/// Reads the preference at start-up, writing the default file first when there is none.
pub fn load() -> (Borders, Vec<String>) {
    let Some(path) = path() else {
        return (Borders::detached(DEFAULT_THICK), Vec::new());
    };
    match read_from(&path) {
        Ok((saved, warnings)) => (
            Borders::with_state(
                Some(path),
                saved.thick,
                &saved.language,
                saved.monitors,
                saved.light_theme,
                saved.glass,
                Effects {
                    bar: saved.bar_effects,
                    popups: saved.popups_effects,
                    ..Effects::default()
                },
                saved.bluetooth,
            ),
            warnings,
        ),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let borders = Borders::with_state(
                Some(path.clone()),
                DEFAULT_THICK,
                DEFAULT_LANGUAGE,
                Monitors::default(),
                DEFAULT_LIGHT_THEME,
                DEFAULT_GLASS,
                effects_from_glass(DEFAULT_GLASS),
                BluetoothSettings::default(),
            );
            match write_default(&path) {
                Ok(()) => (
                    borders,
                    vec![format!("wrote the default settings to {}", path.display())],
                ),
                Err(err) => (borders, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (
            Borders::with_state(
                Some(path),
                DEFAULT_THICK,
                DEFAULT_LANGUAGE,
                Monitors::default(),
                DEFAULT_LIGHT_THEME,
                DEFAULT_GLASS,
                effects_from_glass(DEFAULT_GLASS),
                BluetoothSettings::default(),
            ),
            vec![err.to_string()],
        ),
    }
}

/// The saved values read without writing anything, with their parse warnings; `None` when there
/// is no readable file.
pub(crate) fn read_saved() -> Option<(Saved, Vec<String>)> {
    let path = path()?;
    read_from(&path).ok()
}

/// The saved language, read without writing anything; `None` when there is no file yet.
#[allow(dead_code)]
pub fn read_language() -> Option<String> {
    read_saved().map(|(saved, _)| saved.language)
}

/// Reads the setting, without writing anything.
fn read_from(path: &Path) -> io::Result<(Saved, Vec<String>)> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    parse(&text).map_err(|why| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

/// The file's body with `thick` and `language` as the saved values, starting from the shared
/// documented default so comments and the monitors block stay intact.
#[cfg(test)]
fn file_text(thick: bool, language: &str) -> String {
    let with_thick = set_path(
        defaults::BAR_SETTINGS,
        "thick_borders",
        &Value::Bool(thick),
    )
    .unwrap_or_else(|| defaults::BAR_SETTINGS.to_owned());
    set_path(
        &with_thick,
        "language",
        &Value::String(language.to_owned()),
    )
    .unwrap_or(with_thick)
}

fn write_default(path: &Path) -> io::Result<()> {
    write_atomic(path, defaults::BAR_SETTINGS)
}

/// Apply one targeted edit to the file: read the existing bytes or the documented default when
/// the file is missing, replace only the one leaf, validate the result and write it atomically.
/// A malformed file is left untouched and reported.
fn edit_file(path: &Path, key: &str, value: &Value) -> io::Result<()> {
    let text = read_or_default(path, defaults::BAR_SETTINGS)?;
    let edited = set_path(&text, key, value).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            "not valid JSONC or not a JSON object; leaving the file unchanged",
        )
    })?;
    parse(&edited).map_err(|why| io::Error::new(io::ErrorKind::InvalidData, why))?;
    write_atomic(path, &edited)
}

/// Every key read, unknown ones ignored so a richer settings file still loads.
fn parse(text: &str) -> Result<(Saved, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping the settings"))?;
    let Some(object) = value.as_object() else {
        return Err("not a JSON object; keeping the settings".to_owned());
    };
    let mut warnings = Vec::new();
    let thick = match object.get("thick_borders") {
        None => DEFAULT_THICK,
        Some(Value::Bool(thick)) => *thick,
        Some(_) => {
            warnings.push("\"thick_borders\" is not a boolean; keeping the default".to_owned());
            DEFAULT_THICK
        }
    };
    let language = match object.get("language") {
        None => DEFAULT_LANGUAGE.to_owned(),
        Some(Value::String(code)) if !code.trim().is_empty() => code.trim().to_owned(),
        Some(_) => {
            warnings.push(format!(
                "\"language\" is not a non-empty string; using \"{DEFAULT_LANGUAGE}\""
            ));
            DEFAULT_LANGUAGE.to_owned()
        }
    };
    let light_theme = match object.get("theme") {
        None => DEFAULT_LIGHT_THEME,
        Some(Value::String(text)) if text == "light" => true,
        Some(Value::String(text)) if text == "dark" => false,
        Some(Value::String(text)) => {
            warnings.push(format!(
                "`theme`: `{text}` is not \"dark\" or \"light\"; keeping \"dark\""
            ));
            DEFAULT_LIGHT_THEME
        }
        Some(_) => {
            warnings.push("`theme` is not a string; keeping \"dark\"".to_owned());
            DEFAULT_LIGHT_THEME
        }
    };
    let glass = match object.get("style") {
        None => DEFAULT_GLASS,
        Some(Value::Object(style)) => match style.get("glass") {
            None => DEFAULT_GLASS,
            Some(Value::Bool(value)) => *value,
            Some(_) => {
                warnings.push("`style.glass` is not a boolean; keeping glass on".to_owned());
                DEFAULT_GLASS
            }
        },
        Some(_) => {
            warnings.push("`style` is not an object; keeping glass on".to_owned());
            DEFAULT_GLASS
        }
    };
    let defaults_effects = effects_from_glass(glass);
    let parsed = parse_effects(object, defaults_effects, &mut warnings);
    let bar_effects = parsed.bar;
    let popups_effects = parsed.popups;
    let glass = effects::is_glass(bar_effects);
    let monitors = Monitors::from_object(object, &mut warnings);
    let bluetooth = parse_bluetooth(object, &mut warnings);
    Ok((
        Saved {
            thick,
            language,
            light_theme,
            glass,
            bar_effects,
            popups_effects,
            monitors,
            bluetooth,
        },
        warnings,
    ))
}

#[cfg(test)]
fn from_json(text: &str) -> Result<(bool, String, Vec<String>), String> {
    parse(text).map(|(saved, warnings)| (saved.thick, saved.language, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_file_matches_the_shared_template() {
        assert_eq!(
            file_text(DEFAULT_THICK, DEFAULT_LANGUAGE),
            defaults::BAR_SETTINGS
        );
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (thick, language, warnings) =
            from_json(&file_text(true, DEFAULT_LANGUAGE)).expect("the default file is valid");
        assert!(warnings.is_empty());
        assert!(thick);
        assert_eq!(language, DEFAULT_LANGUAGE);
    }

    #[test]
    fn a_saved_false_round_trips() {
        let (thick, _language, warnings) =
            from_json(&file_text(false, DEFAULT_LANGUAGE)).expect("a valid file");
        assert!(warnings.is_empty());
        assert!(!thick);
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let (thick, language, warnings) =
            from_json("{ // the cards\n  \"thick_borders\": false,\n}").expect("JSONC");
        assert!(warnings.is_empty());
        assert!(!thick);
        assert_eq!(language, DEFAULT_LANGUAGE);
    }

    #[test]
    fn a_missing_key_keeps_thick_borders() {
        assert_eq!(
            from_json("{}"),
            Ok((true, DEFAULT_LANGUAGE.to_owned(), Vec::new()))
        );
    }

    #[test]
    fn a_non_boolean_keeps_the_default_and_warns() {
        let (thick, _language, warnings) =
            from_json("{ \"thick_borders\": \"yes\" }").expect("valid JSON");
        assert!(thick);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("not a boolean"), "{}", warnings[0]);
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_json("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn monitors_default_to_all_and_parse_with_warnings() {
        let (saved, warnings) = parse("{}").expect("valid JSON");
        assert_eq!(saved.monitors, Monitors::default());
        assert!(warnings.is_empty());

        let (saved, warnings) = parse(
            r##"{"monitors":{"mode":"selected","selected":["DP-1"]}}"##,
        )
        .expect("valid JSON");
        assert_eq!(saved.monitors.mode, omn_config::Mode::Selected);
        assert_eq!(saved.monitors.selected, vec!["DP-1"]);
        assert!(warnings.is_empty());

        let (_saved, warnings) =
            parse(r#"{"monitors":{"mode":"sometimes"}}"#).expect("valid JSON");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("monitors.mode"), "{warnings:?}");
    }

    #[test]
    fn the_width_follows_the_handle() {
        assert_eq!(Borders::detached(true).width(), THICK_WIDTH);
        assert_eq!(Borders::detached(false).width(), THIN_WIDTH);
    }

    #[test]
    fn remember_updates_the_value_without_touching_the_file() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-remember-{}.jsonc",
            std::process::id()
        ));
        let original = file_text(true, DEFAULT_LANGUAGE);
        std::fs::write(&path, &original).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        borders.remember(false);
        assert!(!borders.thick());
        assert_eq!(borders.width(), THIN_WIDTH);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn remember_monitors_reports_only_a_change() {
        let borders = Borders::detached(true);
        let selected = Monitors {
            mode: omn_config::Mode::Selected,
            selected: vec!["DP-1".to_owned()],
        };
        assert!(borders.remember_monitors(selected.clone()));
        assert_eq!(borders.monitors(), selected);
        assert!(!borders.remember_monitors(selected));
    }

    #[test]
    fn flipping_a_detached_handle_only_stores_the_value() {
        let borders = Borders::detached(true);
        assert!(!borders.flip());
        assert!(!borders.thick());
        assert!(borders.flip());
        assert!(borders.thick());
    }

    #[test]
    fn flipping_a_handle_with_a_path_writes_it() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, file_text(true, DEFAULT_LANGUAGE)).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        assert!(!borders.flip());
        let text = std::fs::read_to_string(&path).expect("the saved file");
        assert!(text.contains("\"thick_borders\": false"), "{text}");
        assert!(!read_from(&path).expect("the saved file parses").0.thick);
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn targeted_edits_preserve_comments_unknown_keys_and_key_order() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-comments-{}.jsonc",
            std::process::id()
        ));
        let original = r##"{
  // keep me at the top
  "future_key": { "anything": [1, 2, 3] },
  "thick_borders": true, // the border comment
  "language": "auto",
  // monitors stay put
  "monitors": { "mode": "all", "selected": [] },
  "helper": "has \"language\": false inside a string"
}
"##;
        std::fs::write(&path, original).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        assert!(!borders.flip());
        let after_flip = std::fs::read_to_string(&path).expect("the saved file");
        assert_eq!(
            after_flip,
            original.replacen("\"thick_borders\": true", "\"thick_borders\": false", 1)
        );
        borders.language().set("es");
        let after_language = std::fs::read_to_string(&path).expect("the saved file");
        assert_eq!(
            after_language,
            after_flip.replacen("\"language\": \"auto\"", "\"language\": \"es\"", 1)
        );
        assert!(after_language.contains("// keep me at the top"));
        assert!(after_language.contains("\"future_key\": { \"anything\": [1, 2, 3] }"));
        assert!(after_language.contains("\"monitors\": { \"mode\": \"all\", \"selected\": [] }"));
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn a_malformed_file_is_left_untouched_and_the_error_is_reported() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-malformed-{}.jsonc",
            std::process::id()
        ));
        let broken = "{ not json";
        std::fs::write(&path, broken).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        assert!(!borders.flip());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), broken);
        assert!(edit_file(&path, "language", &Value::String("es".to_owned())).is_err());
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn a_missing_file_on_save_starts_from_the_documented_default() {
        let dir = std::env::temp_dir().join(format!(
            "omn-bar-settings-missing-{}",
            std::process::id()
        ));
        std::fs::remove_dir_all(&dir).unwrap_or(());
        let path = dir.join("settings.jsonc");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        assert!(!borders.flip());
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            file_text(false, DEFAULT_LANGUAGE)
        );
        drop(std::fs::remove_dir_all(&dir));
    }

    #[test]
    fn the_default_language_is_auto() {
        assert_eq!(
            from_json("{}"),
            Ok((true, DEFAULT_LANGUAGE.to_owned(), Vec::new()))
        );
    }

    #[test]
    fn a_saved_language_round_trips() {
        let (thick, language, warnings) =
            from_json(&file_text(true, "es")).expect("a valid file");
        assert!(thick);
        assert_eq!(language, "es");
        assert!(warnings.is_empty());
    }

    #[test]
    fn a_non_string_language_keeps_auto_and_warns() {
        let (_thick, language, warnings) =
            from_json("{ \"language\": 3 }").expect("valid JSON");
        assert_eq!(language, DEFAULT_LANGUAGE);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("language"), "{}", warnings[0]);
    }

    #[test]
    fn flipping_borders_keeps_the_saved_language() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-lang-flip-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, file_text(true, "es")).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, "es");
        assert!(!borders.flip());
        let (saved, _warnings) = read_from(&path).expect("the saved file parses");
        assert!(!saved.thick);
        assert_eq!(saved.language, "es");
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn changing_the_language_keeps_thick_borders() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-lang-set-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, file_text(false, DEFAULT_LANGUAGE)).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), false, DEFAULT_LANGUAGE);
        let language = borders.language();
        assert_eq!(language.setting(), DEFAULT_LANGUAGE);
        language.set("es");
        assert_eq!(language.setting(), "es");
        let (saved, _warnings) = read_from(&path).expect("the saved file parses");
        assert!(!saved.thick, "the language must not reset the border weight");
        assert_eq!(saved.language, "es");
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn a_detached_language_only_stores_the_value() {
        let language = Language::detached(DEFAULT_LANGUAGE);
        language.set("es");
        assert_eq!(language.setting(), "es");
    }

    #[test]
    fn the_env_override_wins_when_not_empty() {
        use std::ffi::OsString;

        assert_eq!(
            path_from(Some(OsString::from("/tmp/settings.jsonc"))),
            Some(PathBuf::from("/tmp/settings.jsonc"))
        );
        let fallback = path_from(Some(OsString::new())).expect("a config folder");
        assert!(
            fallback.ends_with("omynix/apps/omn-bar/settings.jsonc"),
            "{}",
            fallback.display()
        );
    }
    #[test]
    fn theme_and_glass_default_to_dark_and_glass_on() {
        let (saved, warnings) = parse("{}").expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(!saved.light_theme);
        assert!(saved.glass);
        let (saved, warnings) =
            parse(r##"{"theme":"light","style":{"glass":false}}"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(saved.light_theme);
        assert!(!saved.glass);
    }

    #[test]
    fn invalid_theme_and_glass_warn_and_keep_the_defaults() {
        let (saved, warnings) =
            parse(r##"{"theme":"sepia","style":{"glass":"yes"}}"##).expect("valid JSON");
        assert!(!saved.light_theme);
        assert!(saved.glass);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("theme")));
        assert!(warnings.iter().any(|w| w.contains("style.glass")));
        let (saved, warnings) = parse(r##"{"theme":3,"style":"glass"}"##).expect("valid JSON");
        assert!(!saved.light_theme && saved.glass);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn setting_theme_and_glass_writes_only_their_leaves_and_preserves_comments() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-appearance-{}.jsonc",
            std::process::id()
        ));
        let original = r##"{
  // keep this comment
  "future_key": { "anything": [1] },
  "thick_borders": true,
  "language": "auto"
}
"##;
        std::fs::write(&path, original).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        assert!(borders.dark() && borders.glass());
        borders.set_light(true);
        borders.set_glass(false);
        assert!(borders.light() && !borders.dark() && !borders.glass());
        let text = std::fs::read_to_string(&path).expect("saved");
        assert!(text.contains("// keep this comment"), "{text}");
        assert!(text.contains("\"future_key\""), "{text}");
        let (saved, warnings) = read_from(&path).expect("saved parses");
        assert!(warnings.is_empty());
        assert!(saved.light_theme && !saved.glass && saved.thick);
        borders.set_light(false);
        borders.set_glass(true);
        let (saved, _) = read_from(&path).expect("saved parses");
        assert!(!saved.light_theme && saved.glass);
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn remember_light_and_glass_update_without_touching_the_file() {
        let borders = Borders::detached(true);
        assert!(!borders.light() && borders.glass());
        assert!(borders.remember_light(true));
        assert!(!borders.remember_light(true), "a repeat reports no change");
        assert!(borders.remember_glass(false));
        assert!(!borders.remember_glass(false));
        assert!(borders.light() && !borders.glass());
    }

    #[test]
    fn effects_override_legacy_style_and_legacy_style_maps_modes() {
        let (saved, warnings) = parse(r##"{"style":{"glass":false}}"##).expect("valid");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!saved.glass);
        assert_eq!(saved.bar_effects.mode, omn_config::EffectMode::Opaque);
        assert_eq!(saved.popups_effects.mode, omn_config::EffectMode::Opaque);

        let (saved, warnings) = parse(
            r##"{"style":{"glass":false},"effects":{"bar":{"mode":"simulated","opacity":0.7},"popups":{"mode":"compositor"}}}"##,
        )
        .expect("valid");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(saved.glass);
        assert_eq!(saved.bar_effects.mode, omn_config::EffectMode::Simulated);
        assert_eq!(saved.bar_effects.opacity, 0.7);
        assert_eq!(
            saved.popups_effects.mode,
            omn_config::EffectMode::Compositor
        );
    }

    #[test]
    fn set_glass_writes_legacy_leaf_and_effects_together() {
        let path = std::env::temp_dir().join(format!(
            "omn-bar-settings-effects-{}.jsonc",
            std::process::id()
        ));
        let original = r##"{
  // keep this comment
  "thick_borders": true,
  "language": "auto",
  "style": { "glass": true }
}
"##;
        std::fs::write(&path, original).expect("a temporary file");
        let borders = Borders::with_path(Some(path.clone()), true, DEFAULT_LANGUAGE);
        borders.set_glass(false);
        let text = std::fs::read_to_string(&path).expect("saved");
        assert!(text.contains("// keep this comment"), "{text}");
        let (saved, warnings) = read_from(&path).expect("saved parses");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(!saved.glass);
        assert_eq!(saved.bar_effects.mode, omn_config::EffectMode::Opaque);
        assert_eq!(saved.popups_effects.mode, omn_config::EffectMode::Opaque);
        borders.set_glass(true);
        let (saved, _) = read_from(&path).expect("saved parses");
        assert!(saved.glass);
        assert_eq!(saved.bar_effects.mode, omn_config::EffectMode::Auto);
        assert_eq!(saved.popups_effects.mode, omn_config::EffectMode::Auto);
        drop(std::fs::remove_file(&path));
    }

    #[test]
    fn bluetooth_defaults_and_custom_values_load_with_warnings_on_bad_values() {
        let (saved, warnings) = parse("{}").expect("valid JSON");
        assert_eq!(saved.bluetooth, omn_config::BluetoothSettings::default());
        assert!(warnings.is_empty());

        let (saved, warnings) = parse(
            r##"{
              // keep this comment
              "bluetooth": {
                "downloads_dir": "/tmp/incoming",
                "opener": "nautilus --new-window"
              }
            }"##,
        )
        .expect("valid JSON");
        assert_eq!(saved.bluetooth.downloads_dir, "/tmp/incoming");
        assert_eq!(saved.bluetooth.opener, "nautilus --new-window");
        assert!(warnings.is_empty(), "{warnings:?}");

        let (saved, warnings) =
            parse(r##"{"bluetooth":{"downloads_dir":"relative","opener":"nautilus '"}}"##)
                .expect("valid JSON");
        assert_eq!(saved.bluetooth, omn_config::BluetoothSettings::default());
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings.iter().any(|w| w.contains("bluetooth.downloads_dir")));
        assert!(warnings.iter().any(|w| w.contains("bluetooth.opener")));
    }

    #[test]
    fn remember_bluetooth_updates_only_the_live_value() {
        let borders = Borders::detached(true);
        assert_eq!(borders.bluetooth(), omn_config::BluetoothSettings::default());
        let next = omn_config::BluetoothSettings {
            downloads_dir: "/tmp/bluetooth".to_owned(),
            opener: "dolphin --new-window".to_owned(),
        };
        assert!(borders.remember_bluetooth(next.clone()));
        assert_eq!(borders.bluetooth(), next);
        assert!(!borders.remember_bluetooth(next.clone()));
        assert_eq!(borders.opener_command(), ("dolphin".to_owned(), vec!["--new-window".to_owned()]));
        assert_eq!(
            borders.downloads_dir_with(Some(Path::new("/home/me"))),
            PathBuf::from("/tmp/bluetooth")
        );
    }

    #[test]
    fn downloads_dir_expands_home_and_opener_falls_back() {
        let borders = Borders::detached(true);
        assert_eq!(
            borders.downloads_dir_with(Some(Path::new("/home/me"))),
            PathBuf::from("/home/me/Downloads/bluetooth")
        );
        assert_eq!(
            borders.downloads_dir_with(None),
            PathBuf::from("Downloads/bluetooth")
        );
        assert_eq!(
            borders.opener_command(),
            ("nautilus".to_owned(), Vec::new())
        );
        let custom = omn_config::BluetoothSettings {
            downloads_dir: "~/Incoming".to_owned(),
            opener: "nautilus --new-window".to_owned(),
        };
        borders.remember_bluetooth(custom);
        assert_eq!(
            borders.opener_command(),
            ("nautilus".to_owned(), vec!["--new-window".to_owned()])
        );
    }

    #[test]
    fn remember_effects_updates_modes_and_glass() {
        let borders = Borders::detached(true);
        let mut next = omn_config::Effects::default();
        next.bar.mode = omn_config::EffectMode::Opaque;
        next.bar.opacity = 0.8;
        next.popups.mode = omn_config::EffectMode::Simulated;
        assert!(borders.remember_effects(next));
        assert!(!borders.remember_effects(next));
        assert!(!borders.glass());
        assert_eq!(borders.bar_effects(), next.bar);
        assert_eq!(borders.popups_effects(), next.popups);
    }
}
