//! `dock.jsonc`: the dock's settings file.
//!
//! `$OMN_DOCK_CONFIG`, else `~/.config/omynix/apps/omn-dock/dock.jsonc`. JSONC, the same contract
//! as the bar's files: comments and trailing commas are accepted, the first run writes a
//! documented default, and a bad value warns once and keeps the default while an out-of-range one
//! clamps. A missing file is not an error.
//!
//! The file is read off the frame and press paths: at start-up, and by the watcher thread. A
//! handler that only moves a `Live` never touches it.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use omn_theme::jsonc;
use serde_json::{Map, Value};

use super::layout::{self, Geometry};
use super::theme::Theme;
use omn_config::{EffectMode, Effects, SurfaceEffects, parse_effects};

use super::{Anchor, Dock, Magnify, Style, Timing};
use crate::apps::{self, Pin};

/// Dock auto-hide: wait after the pointer leaves before collapsing, in seconds internally.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct AutoHide {
    pub enabled: bool,
    pub delay: f32,
}

impl Default for AutoHide {
    fn default() -> Self {
        Self {
            enabled: false,
            delay: 0.5,
        }
    }
}

/// The separator's message when no unpinned app is running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Separator {
    pub label: String,
}

impl Default for Separator {
    fn default() -> Self {
        Self {
            label: String::new(),
        }
    }
}

/// The dock's settings.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Config {
    /// The icon size in points, 16..=96.
    pub(crate) icon_size: f32,
    /// Which displays draw the dock.
    pub(crate) monitors: omn_config::Monitors,
    /// The apps in the dock, left to right. The dock hides only with no pins and no open window.
    pub(crate) pinned: Vec<Pin>,
    /// Per-app icon overrides, matched on the id or the `StartupWMClass`.
    pub(crate) special: BTreeMap<String, String>,
    /// One dot under each entry that has a window.
    pub(crate) dots: bool,
    /// The hover label's name above the row, and the 36 pt it reserves.
    pub(crate) tooltip: bool,
    /// Full magnification or in-place scaling.
    pub(crate) mode: Magnify,
    /// The row anchor, read at start-up because the surface is sized for it.
    pub(crate) anchor: Anchor,
    /// The three exit timings.
    pub(crate) timing: Timing,
    /// The white glass fill instead of the dark panel.
    pub(crate) glass: bool,
    /// The compositor backdrop; implies `glass`.
    pub(crate) blur: bool,
    /// Portable effect settings for the dock pill.
    pub(crate) effects: SurfaceEffects,
    /// The pill and fallback colours.
    pub(crate) theme: Theme,
    /// Auto-hide after the pointer leaves the dock band.
    pub(crate) auto_hide: AutoHide,
    /// The separator between pinned and unpinned apps.
    pub(crate) separator: Separator,
    /// The internal 60 fps measurement sweep, read at start-up.
    pub(crate) sweep: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            icon_size: layout::ICON_DEFAULT,
            monitors: omn_config::Monitors::default(),
            pinned: Vec::new(),
            special: BTreeMap::new(),
            dots: true,
            tooltip: true,
            mode: Magnify::Full,
            anchor: Anchor::Center,
            timing: Timing::DEFAULT,
            glass: false,
            blur: false,
            effects: SurfaceEffects::dock_defaults(),
            theme: Theme::Dark,
            auto_hide: AutoHide::default(),
            separator: Separator::default(),
            sweep: false,
        }
    }
}

fn path_from(env: Option<OsString>) -> Option<PathBuf> {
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

fn load_at(path: &Path) -> (Config, Vec<String>) {
    match read_at(path) {
        Ok(result) => result,
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            let config = Config::default();
            match write_default(path) {
                Ok(()) => (
                    config,
                    vec![format!(
                        "wrote the default dock settings to {}",
                        path.display()
                    )],
                ),
                Err(err) => (config, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (Config::default(), vec![err.to_string()]),
    }
}

fn read_at(path: &Path) -> io::Result<(Config, Vec<String>)> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    Config::from_jsonc(&text).map_err(|why| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

fn write_default(path: &Path) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, Config::default().render())
}

impl Config {
    /// `$OMN_DOCK_CONFIG` when set (a test or an experiment), else the suite's
    /// `~/.config/omynix/apps/omn-dock/dock.jsonc`.
    pub(crate) fn path() -> Option<PathBuf> {
        path_from(std::env::var_os("OMN_DOCK_CONFIG"))
    }

    /// Reads the settings at start-up, writing the default file first when there is none.
    pub(crate) fn load() -> (Self, Vec<String>) {
        let Some(path) = Self::path() else {
            return (Self::default(), Vec::new());
        };
        load_at(&path)
    }

    /// Reads the settings, without writing anything. A missing file is `NotFound`, so the
    /// caller decides whether that means "write the defaults" (start-up) or "use the built-in
    /// settings" (the watcher, which never recreates a file the user removed).
    pub(crate) fn read() -> io::Result<(Self, Vec<String>)> {
        let Some(path) = Self::path() else {
            return Ok((Self::default(), Vec::new()));
        };
        read_at(&path)
    }

    /// What the watcher compares to notice a write: the file's modification time and length, or
    /// `None` while it is missing.
    pub(crate) fn stamp(path: Option<&Path>) -> Option<(SystemTime, u64)> {
        let meta = std::fs::metadata(path?).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    }

    /// Parses the file, ignoring unknown keys so a richer file still loads.
    pub(crate) fn from_jsonc(text: &str) -> Result<(Self, Vec<String>), String> {
        let normalized = jsonc::normalize(text);
        let value: Value =
            serde_json::from_str(&normalized).map_err(|err| format!("not valid JSON ({err})"))?;
        let Some(object) = value.as_object() else {
            return Err("the top level is not an object".to_owned());
        };

        let mut config = Self::default();
        let mut warnings = Vec::new();

        if let Some(section) = section(object, "magnify", &mut warnings) {
            if let Some(value) = section.get("icon_size") {
                config.icon_size = icon_size(value, &mut warnings);
            }
            if let Some(value) = section.get("mode") {
                config.mode = mode(value, &mut warnings);
            }
            if let Some(value) = section.get("anchor") {
                config.anchor = anchor(value, &mut warnings);
            }
        }

        if let Some(value) = object.get("monitors") {
            config.monitors =
                omn_config::Monitors::from_value(value, "monitors", &mut warnings);
        }
        if let Some(section) = section(object, "autoHide", &mut warnings) {
            if let Some(value) = section.get("enabled") {
                config.auto_hide.enabled = boolean(
                    value,
                    "autoHide.enabled",
                    config.auto_hide.enabled,
                    &mut warnings,
                );
            }
            if let Some(value) = section.get("delay") {
                config.auto_hide.delay = millis(
                    value,
                    "autoHide.delay",
                    config.auto_hide.delay,
                    0.0,
                    5000.0,
                    &mut warnings,
                );
            }
        }
        if let Some(section) = section(object, "separator", &mut warnings)
            && let Some(value) = section.get("label")
        {
            config.separator.label = separator_label(value, &mut warnings);
        }
        if let Some(value) = object.get("pinnedApps") {
            config.pinned = pinned_from(value, &mut warnings);
        }
        if let Some(value) = object.get("specialIcon") {
            config.special = special_from(value, &mut warnings);
        }
        if let Some(section) = section(object, "dots", &mut warnings)
            && let Some(value) = section.get("show")
        {
            config.dots = boolean(value, "dots.show", config.dots, &mut warnings);
        }
        if let Some(section) = section(object, "tooltip", &mut warnings)
            && let Some(value) = section.get("enabled")
        {
            config.tooltip = boolean(value, "tooltip.enabled", config.tooltip, &mut warnings);
        }
        if object.contains_key("items") {
            warnings.push("`items` was replaced by `pinnedApps`; ignoring it".to_owned());
        }

        if let Some(section) = section(object, "timing", &mut warnings) {
            if let Some(value) = section.get("exit_delay") {
                config.timing.exit_delay = millis(
                    value,
                    "timing.exit_delay",
                    config.timing.exit_delay,
                    0.0,
                    1000.0,
                    &mut warnings,
                );
            }
            if let Some(value) = section.get("out") {
                config.timing.out = millis(
                    value,
                    "timing.out",
                    config.timing.out,
                    20.0,
                    2000.0,
                    &mut warnings,
                );
            }
            if let Some(value) = section.get("base_out") {
                config.timing.base_out = millis(
                    value,
                    "timing.base_out",
                    config.timing.base_out,
                    20.0,
                    2000.0,
                    &mut warnings,
                );
            }
        }

        if let Some(section) = section(object, "style", &mut warnings) {
            if let Some(value) = section.get("glass") {
                config.glass = boolean(value, "style.glass", config.glass, &mut warnings);
            }
            if let Some(value) = section.get("blur") {
                config.blur = boolean(value, "style.blur", config.blur, &mut warnings);
            }
        }
        if config.blur {
            // Blur behind an opaque pill would never show, so it asks for the glass fill.
            config.glass = true;
        }
        let legacy_mode = if config.blur {
            EffectMode::Compositor
        } else if config.glass {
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
        config.effects = parse_effects(object, defaults, &mut warnings).dock;
        config.blur = matches!(
            config.effects.mode,
            EffectMode::Auto | EffectMode::Compositor
        );
        config.glass = config.effects.mode != EffectMode::Opaque;

        if let Some(value) = object.get("theme") {
            config.theme = theme(value, &mut warnings);
        }
        if let Some(value) = object.get("sweep") {
            config.sweep = boolean(value, "sweep", config.sweep, &mut warnings);
        }

        Ok((config, warnings))
    }

    /// The number of entries the row draws.
    pub(crate) fn items(&self) -> usize {
        self.pinned.len()
    }

    /// The documented settings file: the first run writes it, and `--migrate-ags` writes it with
    /// the migrated lists. Every value comes from `self`, so a migration keeps the keys the user
    /// already had.
    pub(crate) fn render(&self) -> String {
        let mode = match self.mode {
            Magnify::Full => "full",
            Magnify::InPlace => "in-place",
        };
        let anchor = match self.anchor {
            Anchor::Center => "center",
            Anchor::Pointer => "pointer",
        };
        let theme = match self.theme {
            Theme::Dark => "dark",
            Theme::Light => "light",
        };
        let effect_mode = self.effects.mode.as_str();
        let pinned: Vec<String> = self.pinned.iter().map(pin_json).collect();
        let special = special_json(&self.special);
        let monitor_mode = self.monitors.mode.as_str();
        let selected: Vec<String> = self
            .monitors
            .selected
            .iter()
            .map(|name| Value::String(name.clone()).to_string())
            .collect();
        let separator_label = Value::String(self.separator.label.clone()).to_string();

        format!(
            r#"{{
  // The row's magnification. The icon size is in logical points; the row clamps it to
  // 16..=96 and warns. The curve's factors (a 2.2 peak, the shared 1.12 growth and a 0.12
  // rise) are built in until a later step exposes them.
  "magnify": {{
    // The square each item occupies at rest.
    "icon_size": {icon},

    // "full" spreads the row and widens the pill; "in-place" keeps every item on its rest
    // slot and only scales it.
    "mode": "{mode}",

    // "center" keeps the magnified row centred on the display; "pointer" keeps the rest
    // point under the pointer. Read at start-up: it sizes the surface and decides whether
    // the overlay registers a poll, so a change needs a restart.
    "anchor": "{anchor}"
  }},

  // Which displays draw the dock. "all" draws every display; "selected" draws only the listed
  // connector names (Display.name, e.g. "DP-1"). A newly connected display needs a restart.
  "monitors": {{
    "mode": "{monitor_mode}",
    "selected": [{selected}]
  }},

  // The apps in the dock, left to right. Each entry is a `.desktop` id, for example
  // {{ "id": "org.example.App" }}; the optional "cmd" is the command to launch, which a press
  // that pins an app writes here. The dock hides only with no pins and no open window, and at
  // most 60 entries are kept.
  "pinnedApps": [{pinned}],

  // Per-app icon overrides: an app's `.desktop` id (or its StartupWMClass) mapped to an
  // icon-theme name. It is used only when the icon theme has that icon.
  "specialIcon": {special},

  // One 3 pt dot under each entry that has a window.
  "dots": {{
    "show": {dots}
  }},

  // The name label above the hovered icon. On, the surface reserves 36 pt above the pill.
  "tooltip": {{
    "enabled": {tooltip}
  }},

  // Milliseconds. The entry is fixed at 150 ms; these three run the exit.
  "timing": {{
    // Grace after the pointer leaves before the row starts back (0..=1000).
    "exit_delay": {exit_delay},

    // The row's return to rest (20..=2000).
    "out": {out},

    // The shared 1.12 growth's return to rest (20..=2000).
    "base_out": {base_out}
  }},

  // Hide the dock after the pointer leaves it and reveal it when the pointer enters the bottom
  // strip. Manual `omn-dock hide` is separate and only `show`/`toggle` undoes it.
  "autoHide": {{
    "enabled": {auto_enabled},
    "delay": {auto_delay}
  }},

  // The pill. "glass" paints the white 18 % fill and its white hairline; "blur" also asks
  // the compositor for a blurred backdrop, which needs a layer rule, and implies "glass".
  "style": {{
    "glass": {glass},
    "blur": {blur}
  }},

  // Portable glass effects. "mode" is auto, compositor, simulated or opaque; colors still come
  // from the dock theme. opacity is 0.05..=1, radius 0..=64 pt, border 0..=4 pt, blur_sigma
  // 0..=80 pt (simulated mode) and frost 0..=1.
  "effects": {{
    "dock": {{
      "mode": "{effect_mode}",
      "opacity": {effect_opacity},
      "radius": {effect_radius},
      "border": {effect_border},
      "blur_sigma": {effect_blur_sigma},
      "frost": {effect_frost}
    }}
  }},

  // The dock's colours: "dark" (the default slate) or "light".
  "theme": "{theme}",

  // The vertical rule between pinned apps and unpinned running apps. When no unpinned app is
  // running, this optional text sits to the right of the settings icon. Empty text (the default)
  // hides the message and keeps only the rule and icon.
  "separator": {{
    "label": {separator_label}
  }},

  // The internal 60 fps measurement pass, not a user setting. Read at start-up; leave it
  // false so the resting dock draws nothing.
  "sweep": {sweep}
}}
"#,
            icon = number_text(self.icon_size),
            mode = mode,
            anchor = anchor,
            monitor_mode = monitor_mode,
            selected = selected.join(", "),
            pinned = pinned.join(", "),
            special = special,
            dots = self.dots,
            tooltip = self.tooltip,
            exit_delay = ms_text(self.timing.exit_delay),
            out = ms_text(self.timing.out),
            base_out = ms_text(self.timing.base_out),
            auto_enabled = self.auto_hide.enabled,
            auto_delay = ms_text(self.auto_hide.delay),
            glass = self.glass,
            blur = self.blur,
            effect_mode = effect_mode,
            effect_opacity = number_text(self.effects.opacity),
            effect_radius = number_text(self.effects.radius),
            effect_border = number_text(self.effects.border),
            effect_blur_sigma = number_text(self.effects.blur_sigma),
            effect_frost = number_text(self.effects.frost),
            theme = theme,
            separator_label = separator_label,
            sweep = self.sweep,
        )
    }

    /// The geometry these settings describe, with the ambient growth the anchor asks for and the
    /// hover label's headroom when the label is on.
    pub(crate) fn geometry(&self) -> Geometry {
        let items = self.items().max(layout::ITEMS_MIN);
        Geometry::from_icon_size(self.icon_size, self.anchor.ambient())
            .with_items(items)
            .with_pinned(self.pinned.len().min(items))
            .with_message(&self.separator.label)
            .with_tooltip(self.tooltip)
    }

    /// A fresh dock for these settings.
    pub(crate) fn dock(&self) -> Dock {
        let mut dock = Dock::new(self.geometry(), self.mode)
            .with_anchor(self.anchor)
            .with_timing(self.timing)
            .with_style(Style {
                glass: self.glass,
                effects: self.effects,
            })
            .with_theme(self.theme)
            .with_separator_label(&self.separator.label);
        dock.sweep = self.sweep;
        dock.dots = self.dots;
        dock
    }
}

/// One object-valued key, or one warning when the file put something else there.
fn section<'a>(
    object: &'a Map<String, Value>,
    key: &str,
    warnings: &mut Vec<String>,
) -> Option<&'a Map<String, Value>> {
    match object.get(key) {
        None => None,
        Some(Value::Object(section)) => Some(section),
        Some(_) => {
            warnings.push(format!("`{key}` is not an object; keeping its defaults"));
            None
        }
    }
}

/// A finite number from the file, or `None` when the value is not one.
fn number(value: &Value) -> Option<f32> {
    value
        .as_f64()
        .map(|value| value as f32)
        .filter(|value| value.is_finite())
}

fn icon_size(value: &Value, warnings: &mut Vec<String>) -> f32 {
    let Some(size) = number(value) else {
        warnings.push(format!(
            "`magnify.icon_size` is not a finite number; keeping {}",
            layout::ICON_DEFAULT
        ));
        return layout::ICON_DEFAULT;
    };
    let clamped = size.clamp(layout::ICON_MIN, layout::ICON_MAX);
    if clamped != size {
        warnings.push(format!(
            "`magnify.icon_size`: {size} is outside {}..={}; using {clamped}",
            layout::ICON_MIN,
            layout::ICON_MAX
        ));
    }
    clamped
}

/// The `pinnedApps` list, in order. Malformed entries warn and are skipped; duplicates that
/// differ only by case or a `.desktop` suffix keep the first; the tail past
/// [`layout::ITEMS_MAX`] is dropped with one warning.
pub(crate) fn pinned_from(value: &Value, warnings: &mut Vec<String>) -> Vec<Pin> {
    let Some(items) = value.as_array() else {
        warnings.push("`pinnedApps` is not an array; keeping the default".to_owned());
        return Vec::new();
    };

    let mut pins: Vec<Pin> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Some(object) = item.as_object() else {
            warnings.push(format!(
                "`pinnedApps[{index}]` is not an object; skipping it"
            ));
            continue;
        };
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty());
        let Some(id) = id else {
            warnings.push(format!(
                "`pinnedApps[{index}].id` is not a non-empty string; skipping it"
            ));
            continue;
        };
        let cmd = match object.get("cmd") {
            None | Some(Value::Null) => None,
            Some(Value::String(cmd)) if !cmd.trim().is_empty() => Some(cmd.trim().to_owned()),
            Some(_) => {
                warnings.push(format!(
                    "`pinnedApps[{index}].cmd` is not a string; ignoring it"
                ));
                None
            }
        };
        pins.push(Pin {
            id: id.to_owned(),
            cmd,
        });
    }

    let mut kept: Vec<Pin> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for pin in pins {
        let key = apps::normalise(&pin.id);
        if seen.contains(&key) {
            warnings.push(format!(
                "`pinnedApps` lists `{}` more than once; keeping the first",
                pin.id
            ));
            continue;
        }
        seen.push(key);
        kept.push(pin);
    }
    let mut pins = kept;

    if pins.len() > layout::ITEMS_MAX {
        pins.truncate(layout::ITEMS_MAX);
        warnings.push(format!(
            "`pinnedApps` has more than {} entries; keeping the first {}",
            layout::ITEMS_MAX,
            layout::ITEMS_MAX
        ));
    }

    pins
}

/// The `specialIcon` map. Non-string values warn and are dropped.
pub(crate) fn special_from(value: &Value, warnings: &mut Vec<String>) -> BTreeMap<String, String> {
    let Some(object) = value.as_object() else {
        warnings.push("`specialIcon` is not an object; keeping the default".to_owned());
        return BTreeMap::new();
    };

    let mut special = BTreeMap::new();
    for (key, value) in object {
        match value.as_str() {
            Some(icon) if !icon.trim().is_empty() => {
                special.insert(key.clone(), icon.trim().to_owned());
            }
            Some(_) => warnings.push(format!(
                "`specialIcon.{key}` is not a non-empty string; ignoring it"
            )),
            None => warnings.push(format!("`specialIcon.{key}` is not a string; ignoring it")),
        }
    }
    special
}

/// One `pinnedApps` entry as JSON, without spaces.
fn pin_json(pin: &Pin) -> String {
    let mut object = Map::new();
    object.insert("id".to_owned(), Value::String(pin.id.clone()));
    if let Some(cmd) = &pin.cmd {
        object.insert("cmd".to_owned(), Value::String(cmd.clone()));
    }
    Value::Object(object).to_string()
}

/// The `specialIcon` map as JSON; `BTreeMap` keeps the keys sorted.
fn special_json(special: &BTreeMap<String, String>) -> String {
    let object: Map<String, Value> = special
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect();
    Value::Object(object).to_string()
}

/// A number for the settings file: an integer when it has no fraction.
fn number_text(value: f32) -> String {
    if value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// A duration in seconds as whole milliseconds when it is one.
fn ms_text(seconds: f32) -> String {
    let ms = seconds * 1000.0;
    let rounded = ms.round();
    if (ms - rounded).abs() < 0.01 {
        format!("{}", rounded as i64)
    } else {
        format!("{ms}")
    }
}

/// A duration in milliseconds, clamped to `min_ms..=max_ms` and returned in seconds.
fn millis(
    value: &Value,
    key: &str,
    default: f32,
    min_ms: f32,
    max_ms: f32,
    warnings: &mut Vec<String>,
) -> f32 {
    let Some(ms) = number(value) else {
        warnings.push(format!(
            "`{key}` is not a finite number; keeping {} ms",
            default * 1000.0
        ));
        return default;
    };
    let clamped = ms.clamp(min_ms, max_ms);
    if clamped != ms {
        warnings.push(format!(
            "`{key}`: {ms} is outside {min_ms}..={max_ms} ms; using {clamped} ms"
        ));
    }
    clamped / 1000.0
}

fn boolean(value: &Value, key: &str, default: bool, warnings: &mut Vec<String>) -> bool {
    match value.as_bool() {
        Some(flag) => flag,
        None => {
            warnings.push(format!("`{key}` is not true or false; keeping {default}"));
            default
        }
    }
}

/// The separator message: trimmed, capped at 24 Unicode scalar values, empty allowed.
fn separator_label(value: &Value, warnings: &mut Vec<String>) -> String {
    let Some(text) = value.as_str() else {
        warnings.push(
            "`separator.label` is not a string; keeping the empty message".to_owned(),
        );
        return Separator::default().label;
    };
    let trimmed = text.trim();
    if trimmed.chars().count() > 24 {
        warnings.push(
            "`separator.label` is longer than 24 characters; truncating".to_owned(),
        );
        trimmed.chars().take(24).collect()
    } else {
        trimmed.to_owned()
    }
}

fn mode(value: &Value, warnings: &mut Vec<String>) -> Magnify {
    let Some(text) = value.as_str() else {
        warnings.push("`magnify.mode` is not a string; keeping \"full\"".to_owned());
        return Magnify::Full;
    };
    match text.trim().to_ascii_lowercase().as_str() {
        "full" => Magnify::Full,
        "in-place" => Magnify::InPlace,
        _ => {
            warnings.push(format!(
                "`magnify.mode`: `{text}` is not \"full\" or \"in-place\"; keeping \"full\""
            ));
            Magnify::Full
        }
    }
}

fn anchor(value: &Value, warnings: &mut Vec<String>) -> Anchor {
    let Some(text) = value.as_str() else {
        warnings.push("`magnify.anchor` is not a string; keeping \"center\"".to_owned());
        return Anchor::Center;
    };
    match text.trim().to_ascii_lowercase().as_str() {
        "center" => Anchor::Center,
        "pointer" => Anchor::Pointer,
        _ => {
            warnings.push(format!(
                "`magnify.anchor`: `{text}` is not \"center\" or \"pointer\"; keeping \"center\""
            ));
            Anchor::Center
        }
    }
}

fn theme(value: &Value, warnings: &mut Vec<String>) -> Theme {
    let Some(text) = value.as_str() else {
        warnings.push("`theme` is not a string; keeping \"dark\"".to_owned());
        return Theme::Dark;
    };
    match text.trim().to_ascii_lowercase().as_str() {
        "dark" => Theme::Dark,
        "light" => Theme::Light,
        _ => {
            warnings.push(format!(
                "`theme`: `{text}` is not \"dark\" or \"light\"; keeping \"dark\""
            ));
            Theme::Dark
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floats from milliseconds and points, compared as the code stores them.
    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    /// `n` invented pins, enough for the geometry tests.
    fn pins(n: usize) -> Vec<Pin> {
        (0..n)
            .map(|index| Pin {
                id: format!("fixture-{index}"),
                cmd: None,
            })
            .collect()
    }

    #[test]
    fn the_default_file_documents_the_pinned_list() {
        let text = Config::default().render();
        assert!(text.contains("\"pinnedApps\": []"), "{text}");
        assert!(text.contains("\"specialIcon\": {}"), "{text}");
        assert!(text.contains("\"show\": true"), "{text}");
        assert!(text.contains("\"enabled\": true"), "{text}");
        assert!(!text.contains("\"items\""), "{text}");
        let (parsed, warnings) = Config::from_jsonc(&text).expect("the documented default parses");
        assert_eq!(parsed, Config::default());
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn every_key_is_read() {
        let text = r##"{
            "magnify": { "icon_size": 32, "mode": "in-place", "anchor": "pointer" },
            "pinnedApps": [
                { "id": "org.example.one" },
                { "id": "org.example.two", "cmd": "fixture --new" }
            ],
            "specialIcon": { "org.example.one": "fixture-icon" },
            "dots": { "show": false },
            "tooltip": { "enabled": false },
            "timing": { "exit_delay": 90, "out": 140, "base_out": 180 },
            "style": { "glass": true, "blur": true },
            "theme": "light",
            "sweep": true
        }"##;
        let (config, warnings) = Config::from_jsonc(text).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.icon_size, 32.0);
        assert_eq!(config.pinned.len(), 2);
        assert_eq!(config.pinned[1].cmd.as_deref(), Some("fixture --new"));
        assert_eq!(
            config.special.get("org.example.one").map(String::as_str),
            Some("fixture-icon")
        );
        assert!(!config.dots);
        assert!(!config.tooltip);
        assert_eq!(config.mode, Magnify::InPlace);
        assert_eq!(config.anchor, Anchor::Pointer);
        assert!(close(config.timing.exit_delay, 0.090));
        assert!(close(config.timing.out, 0.140));
        assert!(close(config.timing.base_out, 0.180));
        assert!(config.glass);
        assert!(config.blur);
        assert_eq!(config.theme, Theme::Light);
        assert!(config.sweep);
    }

    #[test]
    fn comments_and_trailing_commas_are_accepted() {
        let text = r##"{
            // the row
            "pinnedApps": [{ "id": "org.example.one" }],
            /* the size */
            "magnify": { "icon_size": 20, },
        }"##;
        let (config, warnings) = Config::from_jsonc(text).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.items(), 1);
        assert_eq!(config.icon_size, 20.0);
    }

    #[test]
    fn an_invalid_icon_size_keeps_the_default_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "magnify": { "icon_size": "big" } }"##).expect("valid JSON");
        assert_eq!(config.icon_size, layout::ICON_DEFAULT);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("magnify.icon_size"), "{warnings:?}");
    }

    #[test]
    fn an_out_of_range_icon_size_clamps() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "magnify": { "icon_size": 200 } }"##).expect("valid JSON");
        assert_eq!(config.icon_size, layout::ICON_MAX);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("magnify.icon_size"), "{warnings:?}");
    }

    #[test]
    fn pinned_apps_keep_order_and_read_cmd() {
        let text = r#"{"pinnedApps": [{"id": "org.example.one"}, {"id": "org.example.two", "cmd": "fixture --new"}]}"#;
        let (config, warnings) = Config::from_jsonc(text).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(
            config.pinned,
            vec![
                Pin {
                    id: "org.example.one".to_owned(),
                    cmd: None,
                },
                Pin {
                    id: "org.example.two".to_owned(),
                    cmd: Some("fixture --new".to_owned()),
                },
            ]
        );
        assert_eq!(config.items(), 2);
    }

    #[test]
    fn a_bad_pin_warns_and_skips() {
        let text = r#"{"pinnedApps": ["x", 7, {}, {"id": 3}, {"id": ""}]}"#;
        let (config, warnings) = Config::from_jsonc(text).expect("valid JSONC");
        assert!(config.pinned.is_empty());
        assert_eq!(warnings.len(), 5, "{warnings:?}");
        for warning in &warnings {
            assert!(warning.contains("pinnedApps"), "{warnings:?}");
        }
    }

    #[test]
    fn a_bad_cmd_warns_and_keeps_the_entry() {
        let (config, warnings) =
            Config::from_jsonc(r#"{"pinnedApps": [{"id": "org.example.one", "cmd": 7}]}"#)
                .expect("valid JSONC");
        assert_eq!(config.pinned.len(), 1);
        assert_eq!(config.pinned[0].cmd, None);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("cmd"), "{warnings:?}");
    }

    #[test]
    fn duplicate_ids_keep_the_first() {
        let (config, warnings) = Config::from_jsonc(
            r#"{"pinnedApps": [{"id": "org.example.Editor"}, {"id": "org.example.editor"}, {"id": "org.example.Editor.desktop"}]}"#,
        )
        .expect("valid JSONC");
        assert_eq!(config.pinned.len(), 1);
        assert_eq!(config.pinned[0].id, "org.example.Editor");
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(
            warnings
                .iter()
                .all(|warning| warning.contains("more than once")),
            "{warnings:?}"
        );
    }

    #[test]
    fn more_than_sixty_pins_drop_the_tail() {
        let pins: Vec<String> = (0..61)
            .map(|index| format!(r#"{{"id":"fixture-{index}"}}"#))
            .collect();
        let text = format!(r#"{{"pinnedApps":[{}]}}"#, pins.join(","));
        let (config, warnings) = Config::from_jsonc(&text).expect("valid JSONC");
        assert_eq!(config.pinned.len(), 60);
        assert_eq!(config.pinned[59].id, "fixture-59");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("60"), "{warnings:?}");
    }

    #[test]
    fn special_icon_reads_string_values_and_drops_others() {
        let (config, warnings) = Config::from_jsonc(
            r#"{"specialIcon": {"fixture-a": "one", "fixture-b": 9, "fixture-c": ""}}"#,
        )
        .expect("valid JSONC");
        assert_eq!(config.special.len(), 1);
        assert_eq!(
            config.special.get("fixture-a").map(String::as_str),
            Some("one")
        );
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn a_non_object_list_or_map_keeps_its_default() {
        let (config, warnings) =
            Config::from_jsonc(r#"{"pinnedApps": 3, "specialIcon": []}"#).expect("valid JSONC");
        assert!(config.pinned.is_empty() && config.special.is_empty());
        assert_eq!(
            warnings,
            vec![
                "`pinnedApps` is not an array; keeping the default".to_owned(),
                "`specialIcon` is not an object; keeping the default".to_owned(),
            ]
        );
    }

    #[test]
    fn the_removed_items_key_warns_once() {
        let (_, warnings) = Config::from_jsonc(r#"{"items": 9}"#).expect("valid JSONC");
        assert_eq!(
            warnings,
            vec!["`items` was replaced by `pinnedApps`; ignoring it".to_owned()]
        );
    }

    #[test]
    fn the_rendered_file_round_trips_custom_values() {
        let config = Config {
            icon_size: 32.5,
            monitors: omn_config::Monitors::default(),
            pinned: vec![Pin {
                id: "org.example.one".to_owned(),
                cmd: Some("fixture --new".to_owned()),
            }],
            special: [(("org.example.one").to_owned(), "one".to_owned())]
                .into_iter()
                .collect(),
            dots: false,
            tooltip: false,
            mode: Magnify::InPlace,
            anchor: Anchor::Pointer,
            timing: Timing {
                exit_delay: 90.0 / 1000.0,
                out: 140.0 / 1000.0,
                base_out: 180.0 / 1000.0,
            },
            glass: true,
            blur: false,
            effects: SurfaceEffects {
                mode: EffectMode::Simulated,
                ..SurfaceEffects::dock_defaults()
            },
            theme: Theme::Light,
            auto_hide: AutoHide::default(),
            separator: Separator::default(),
            sweep: false,
        };
        let text = config.render();
        let (parsed, warnings) = Config::from_jsonc(&text).expect("the rendered file parses");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(parsed, config);
    }

    #[test]
    fn an_unknown_mode_keeps_the_default_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "magnify": { "mode": "sideways" } }"##).expect("valid JSON");
        assert_eq!(config.mode, Magnify::Full);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("magnify.mode"), "{warnings:?}");
    }

    #[test]
    fn an_unknown_anchor_keeps_the_default_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "magnify": { "anchor": "edge" } }"##).expect("valid JSON");
        assert_eq!(config.anchor, Anchor::Center);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("magnify.anchor"), "{warnings:?}");
    }

    #[test]
    fn the_mode_and_anchor_parse_their_names_case_insensitively() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "magnify": { "mode": "IN-PLACE", "anchor": " Pointer " } }"##)
                .expect("valid JSON");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.mode, Magnify::InPlace);
        assert_eq!(config.anchor, Anchor::Pointer);
    }

    #[test]
    fn an_invalid_duration_keeps_the_default_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "timing": { "out": "quick" } }"##).expect("valid JSON");
        assert_eq!(config.timing.out, Timing::DEFAULT.out);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("timing.out"), "{warnings:?}");

        let (config, warnings) =
            Config::from_jsonc(r##"{ "timing": { "base_out": [] } }"##).expect("valid JSON");
        assert_eq!(config.timing.base_out, Timing::DEFAULT.base_out);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("timing.base_out"), "{warnings:?}");
    }

    #[test]
    fn an_out_of_range_duration_clamps() {
        let (config, warnings) = Config::from_jsonc(
            r##"{ "timing": { "exit_delay": 5000, "out": 3, "base_out": -1 } }"##,
        )
        .expect("valid JSON");
        assert_eq!(config.timing.exit_delay, 1.0);
        assert_eq!(config.timing.out, 0.020);
        assert_eq!(config.timing.base_out, 0.020);
        assert_eq!(warnings.len(), 3, "{warnings:?}");
    }

    #[test]
    fn a_non_boolean_switch_keeps_the_default_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "style": { "glass": "yes" }, "sweep": 1 }"##)
                .expect("valid JSON");
        assert!(!config.glass);
        assert!(!config.sweep);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("style.glass"), "{warnings:?}");
        assert!(warnings[1].contains("sweep"), "{warnings:?}");
    }

    #[test]
    fn blur_implies_glass() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "style": { "blur": true } }"##).expect("valid JSON");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert!(config.glass);
        assert!(config.blur);
        assert_eq!(config.effects.mode, omn_config::EffectMode::Compositor);
    }

    #[test]
    fn effects_dock_defaults_and_legacy_style_map_modes() {
        let defaults = Config::default();
        assert_eq!(
            defaults.effects,
            omn_config::SurfaceEffects::dock_defaults()
        );
        assert!(!defaults.glass && !defaults.blur);

        let (config, warnings) = Config::from_jsonc("{}").expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(config.effects.mode, omn_config::EffectMode::Opaque);

        let (config, warnings) =
            Config::from_jsonc(r##"{ "style": { "glass": true } }"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(config.glass && config.blur);
        assert_eq!(config.effects.mode, omn_config::EffectMode::Auto);

        let (config, warnings) =
            Config::from_jsonc(r##"{ "style": { "blur": true } }"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(config.effects.mode, omn_config::EffectMode::Compositor);
    }

    #[test]
    fn effects_dock_overrides_legacy_style_and_updates_flags() {
        let (config, warnings) = Config::from_jsonc(
            r##"{
                "style": { "blur": true },
                "effects": { "dock": { "mode": "simulated", "opacity": 0.7, "radius": 8, "border": 2, "blur_sigma": 24, "frost": 0.8 } }
            }"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.effects.mode, omn_config::EffectMode::Simulated);
        assert_eq!(config.effects.opacity, 0.7);
        assert_eq!(config.effects.radius, 8.0);
        assert_eq!(config.effects.border, 2.0);
        assert_eq!(config.effects.blur_sigma, 24.0);
        assert_eq!(config.effects.frost, 0.8);
        assert!(config.glass);
        assert!(!config.blur, "simulated mode never requests the compositor backdrop");

        let (config, warnings) = Config::from_jsonc(
            r##"{ "style": { "glass": true }, "effects": { "dock": { "mode": "opaque" } } }"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(config.effects.mode, omn_config::EffectMode::Opaque);
        assert!(!config.glass && !config.blur);
    }

    #[test]
    fn an_unknown_theme_keeps_the_default_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r##"{ "theme": "sepia" }"##).expect("valid JSON");
        assert_eq!(config.theme, Theme::Dark);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("theme"), "{warnings:?}");
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let (_, warnings) = Config::from_jsonc(
            r##"{ "wat": 1, "magnify": { "nope": 2 }, "style": { "maybe": true } }"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn a_section_that_is_not_an_object_warns() {
        let (config, warnings) = Config::from_jsonc(r##"{ "magnify": 3 }"##).expect("valid JSON");
        assert_eq!(config, Config::default());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("magnify"), "{warnings:?}");
    }

    #[test]
    fn a_top_level_that_is_not_an_object_is_an_error() {
        let why = Config::from_jsonc("[1, 2]").expect_err("not an object");
        assert!(why.contains("top level"), "{why}");
    }

    #[test]
    fn broken_json_is_one_error() {
        let why = Config::from_jsonc("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn the_path_override_wins_and_the_fallback_sits_under_the_dock() {
        let overridden = path_from(Some(OsString::from("/tmp/dock.jsonc")));
        assert_eq!(overridden, Some(PathBuf::from("/tmp/dock.jsonc")));

        let fallback = path_from(None).expect("a config folder");
        assert!(
            fallback.ends_with("omynix/apps/omn-dock/dock.jsonc"),
            "{}",
            fallback.display()
        );
        let empty = path_from(Some(OsString::new())).expect("a config folder");
        assert_eq!(empty, fallback);
    }

    #[test]
    fn a_fresh_home_gets_the_documented_file() {
        let dir = std::env::temp_dir().join(format!("omn-dock-config-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create the fixture folder");
        let path = dir.join("dock.jsonc");
        drop(std::fs::remove_file(&path));

        let (config, warnings) = load_at(&path);
        assert_eq!(config, Config::default());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("wrote the default"), "{warnings:?}");

        let text = std::fs::read_to_string(&path).expect("the first run wrote the file");
        assert!(text.contains("icon_size"), "{text}");
        let (written, warnings) = Config::from_jsonc(&text).expect("the shipped file is valid");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(written, Config::default());

        std::fs::remove_dir_all(&dir).expect("clean the fixture");
    }

    #[test]
    fn the_dock_follows_the_config() {
        let config = Config {
            icon_size: 30.0,
            monitors: omn_config::Monitors::default(),
            pinned: pins(5),
            special: BTreeMap::new(),
            dots: false,
            tooltip: true,
            mode: Magnify::InPlace,
            anchor: Anchor::Pointer,
            timing: Timing {
                exit_delay: 0.050,
                out: 0.100,
                base_out: 0.150,
            },
            glass: true,
            blur: true,
            effects: SurfaceEffects {
                mode: EffectMode::Compositor,
                ..SurfaceEffects::dock_defaults()
            },
            theme: Theme::Light,
            auto_hide: AutoHide::default(),
            separator: Separator::default(),
            sweep: true,
        };
        let dock = config.dock();
        assert_eq!(dock.geometry.icon, 30.0);
        assert_eq!(dock.geometry.items, 5);
        assert_eq!(dock.geometry.expansion, Anchor::Pointer.ambient());
        assert_eq!(dock.mode, Magnify::InPlace);
        assert_eq!(dock.anchor, Anchor::Pointer);
        assert_eq!(dock.timing, config.timing);
        assert!(dock.style.glass);
        assert_eq!(dock.theme, Theme::Light);
        assert!(dock.sweep);
        assert!(!dock.dots);
        assert!(dock.tooltip, "the label's allowance reaches the dock");
        assert!(
            close(dock.geometry.tooltip, layout::TOOLTIP_HEADROOM),
            "the geometry carries the headroom"
        );
    }

    #[test]
    fn the_interaction_keys_parse_warn_and_default() {
        let (config, warnings) =
            Config::from_jsonc(r#"{"dots":{"show":false},"tooltip":{"enabled":false}}"#)
                .expect("valid JSONC");
        assert!(!config.dots && !config.tooltip);
        assert!(warnings.is_empty());
        assert_eq!(config.geometry().tooltip, 0.0, "no headroom");

        let (config, warnings) =
            Config::from_jsonc(r#"{"dots":{"show":"yes"},"tooltip":{"enabled":1}}"#)
                .expect("valid JSONC");
        assert!(config.dots && config.tooltip);
        assert_eq!(warnings.len(), 2);
    }

    #[test]
    fn set_config_applies_the_parsed_keys() {
        let mut dock = Dock::default();
        let config = Config {
            icon_size: 28.0,
            monitors: omn_config::Monitors::default(),
            pinned: pins(9),
            special: BTreeMap::new(),
            dots: false,
            tooltip: true,
            mode: Magnify::Full,
            anchor: Anchor::Center,
            timing: Timing {
                exit_delay: 0.050,
                out: 0.100,
                base_out: 0.150,
            },
            glass: true,
            blur: false,
            effects: SurfaceEffects {
                mode: EffectMode::Auto,
                ..SurfaceEffects::dock_defaults()
            },
            theme: Theme::Light,
            auto_hide: AutoHide::default(),
            separator: Separator::default(),
            sweep: false,
        };
        assert!(dock.set_config(&config));
        assert_eq!(dock.timing, config.timing);
        assert!(dock.style.glass);
        assert_eq!(dock.theme, Theme::Light);
        assert!(!dock.dots);
        assert_eq!(
            dock.geometry,
            Geometry::default(),
            "the geometry and the row wait for the row hub's push"
        );
        assert!(
            !dock.set_config(&config),
            "a second identical application commits nothing"
        );
    }

    #[test]
    fn a_removed_file_never_comes_back_from_the_watcher() {
        let path = std::env::temp_dir().join(format!(
            "omn-dock-config-missing-{}.jsonc",
            std::process::id()
        ));
        drop(std::fs::remove_file(&path));
        let err = read_at(&path).expect_err("no file");
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
        assert!(!path.exists(), "a read must never recreate the file");
    }

    #[test]
    fn a_broken_file_is_invalid_data() {
        let path = std::env::temp_dir().join(format!(
            "omn-dock-config-broken-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, "{ \"pinnedApps\": ").expect("write the fixture");
        let err = read_at(&path).expect_err("not JSON");
        std::fs::remove_file(&path).expect("clean the fixture");
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("not valid JSON"), "{err}");
    }

    #[test]
    fn the_stamp_changes_when_the_file_does() {
        let path = std::env::temp_dir().join(format!(
            "omn-dock-config-stamp-{}.jsonc",
            std::process::id()
        ));
        std::fs::write(&path, "{}").expect("write the fixture");
        let before = Config::stamp(Some(&path));
        std::thread::sleep(std::time::Duration::from_millis(10));
        std::fs::write(&path, "{ }").expect("rewrite the fixture");
        let after = Config::stamp(Some(&path));
        std::fs::remove_file(&path).expect("clean the fixture");
        assert!(before.is_some() && after.is_some());
        assert_ne!(before, after);
    }

    #[test]
    fn a_missing_file_has_no_stamp() {
        let path = std::env::temp_dir().join("omn-dock-does-not-exist.jsonc");
        drop(std::fs::remove_file(&path));
        assert_eq!(Config::stamp(Some(&path)), None);
        assert_eq!(Config::stamp(None), None);
    }

    #[test]
    fn modern_defaults_for_monitors_auto_hide_and_separator() {
        let config = Config::default();
        assert_eq!(config.monitors, omn_config::Monitors::default());
        assert!(!config.auto_hide.enabled);
        assert!(close(config.auto_hide.delay, 0.5));
        assert_eq!(config.separator.label, "");
        assert_eq!(config.render(), omn_config::defaults::DOCK);
    }

    #[test]
    fn parses_monitors_auto_hide_and_separator() {
        let text = r##"{
            "monitors": { "mode": "selected", "selected": ["DP-1"] },
            "autoHide": { "enabled": true, "delay": 1200 },
            "separator": { "label": "  tools  " }
        }"##;
        let (config, warnings) = Config::from_jsonc(text).expect("valid JSONC");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(config.monitors.mode, omn_config::Mode::Selected);
        assert_eq!(config.monitors.selected, vec!["DP-1"]);
        assert!(config.auto_hide.enabled);
        assert!(close(config.auto_hide.delay, 1.2));
        assert_eq!(config.separator.label, "tools");
    }

    #[test]
    fn auto_hide_delay_clamps_and_warns() {
        let (config, warnings) =
            Config::from_jsonc(r#"{"autoHide":{"delay":-5}}"#).expect("valid JSONC");
        assert!(close(config.auto_hide.delay, 0.0));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let (config, warnings) =
            Config::from_jsonc(r#"{"autoHide":{"delay":9000}}"#).expect("valid JSONC");
        assert!(close(config.auto_hide.delay, 5.0));
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let (config, warnings) =
            Config::from_jsonc(r#"{"autoHide":{"delay":"fast","enabled":7}}"#)
                .expect("valid JSONC");
        assert!(close(config.auto_hide.delay, 0.5));
        assert!(!config.auto_hide.enabled);
        assert_eq!(warnings.len(), 2, "{warnings:?}");
    }

    #[test]
    fn separator_label_trims_caps_and_keeps_empty() {
        let (config, _) =
            Config::from_jsonc(r#"{"separator":{"label":"  hello world  "}}"#).expect("valid JSONC");
        assert_eq!(config.separator.label, "hello world");
        let (config, warnings) =
            Config::from_jsonc(r#"{"separator":{"label":"   "}}"#).expect("valid JSONC");
        assert_eq!(config.separator.label, "");
        assert!(warnings.is_empty());
        let long = "é".repeat(30);
        let text = format!(r#"{{"separator":{{"label":"{long}"}}}}"#);
        let (config, warnings) = Config::from_jsonc(&text).expect("valid JSONC");
        assert_eq!(config.separator.label.chars().count(), 24);
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        let (config, warnings) =
            Config::from_jsonc(r#"{"separator":{"label":3}}"#).expect("valid JSONC");
        assert_eq!(config.separator.label, "");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("empty message"), "{warnings:?}");
    }

    #[test]
    fn monitors_warnings_propagate_through_dock_config() {
        let (config, warnings) =
            Config::from_jsonc(r#"{"monitors":{"mode":"sometimes"}}"#).expect("valid JSONC");
        assert_eq!(config.monitors, omn_config::Monitors::default());
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].contains("monitors.mode"), "{warnings:?}");
    }
}
