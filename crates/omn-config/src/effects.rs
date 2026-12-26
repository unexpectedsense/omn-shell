//! Portable effect settings shared by the bar, dock and settings window.
//!
//! The values describe *how* a surface asks for glass, not its colours: colours stay in the
//! component themes and palettes. Parsing is pure and never touches files.

use serde_json::{Map, Value};

/// How a surface gets its glass effect.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EffectMode {
    /// Use compositor blur when the compositor supports it, otherwise the dense fallback.
    #[default]
    Auto,
    /// Always request compositor blur/material; the compositor may ignore it.
    Compositor,
    /// Rune-only in-surface simulated glass; never blurs the desktop.
    Simulated,
    /// Dense solid tint with no blur or material.
    Opaque,
}

impl EffectMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Compositor => "compositor",
            Self::Simulated => "simulated",
            Self::Opaque => "opaque",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "compositor" => Some(Self::Compositor),
            "simulated" => Some(Self::Simulated),
            "opaque" => Some(Self::Opaque),
            _ => None,
        }
    }
}

/// One surface's effect parameters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceEffects {
    pub mode: EffectMode,
    /// Tint alpha, 0.05..=1.0.
    pub opacity: f32,
    /// Visual corner radius in points, 0..=64.
    pub radius: f32,
    /// Hairline width in points, 0..=4.
    pub border: f32,
    /// Backdrop blur sigma in points for the simulated mode, 0..=80.
    pub blur_sigma: f32,
    /// Frost amount 0..=1 for simulated/preview rendering.
    pub frost: f32,
}

impl SurfaceEffects {
    pub fn bar_defaults() -> Self {
        Self {
            mode: EffectMode::Auto,
            opacity: 0.42,
            radius: 0.0,
            border: 1.0,
            blur_sigma: 18.0,
            frost: 0.55,
        }
    }

    pub fn popups_defaults() -> Self {
        Self {
            mode: EffectMode::Auto,
            opacity: 0.42,
            radius: 12.0,
            border: 1.0,
            blur_sigma: 18.0,
            frost: 0.55,
        }
    }

    pub fn dock_defaults() -> Self {
        Self {
            mode: EffectMode::Opaque,
            opacity: 0.86,
            radius: 5.0,
            border: 1.0,
            blur_sigma: 18.0,
            frost: 0.55,
        }
    }
}

/// The three surfaces' effect settings.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effects {
    pub bar: SurfaceEffects,
    pub popups: SurfaceEffects,
    pub dock: SurfaceEffects,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            bar: SurfaceEffects::bar_defaults(),
            popups: SurfaceEffects::popups_defaults(),
            dock: SurfaceEffects::dock_defaults(),
        }
    }
}

/// Maps the legacy `style.glass` / `style.blur` booleans to a mode when no `effects` block exists.
pub fn legacy_mode(glass: Option<bool>, blur: Option<bool>, default: EffectMode) -> EffectMode {
    if blur == Some(true) {
        EffectMode::Compositor
    } else if glass == Some(false) {
        EffectMode::Opaque
    } else {
        default
    }
}

fn number(
    object: &Map<String, Value>,
    key: &str,
    default: f32,
    min: f32,
    max: f32,
    path: &str,
    warnings: &mut Vec<String>,
) -> f32 {
    let Some(value) = object.get(key) else {
        return default;
    };
    match value.as_f64() {
        Some(v) if v.is_finite() => (v as f32).clamp(min, max),
        _ => {
            warnings.push(format!("`{path}.{key}` is not a number; keeping {default}"));
            default
        }
    }
}

/// Parses one `effects.<surface>` object, warning and keeping defaults for bad values.
pub fn parse_surface(
    value: &Value,
    default: SurfaceEffects,
    path: &str,
    warnings: &mut Vec<String>,
) -> SurfaceEffects {
    let Some(object) = value.as_object() else {
        warnings.push(format!("`{path}` is not an object; keeping defaults"));
        return default;
    };
    let mut out = default;
    if let Some(value) = object.get("mode") {
        match value.as_str().and_then(EffectMode::parse) {
            Some(mode) => out.mode = mode,
            None => {
                warnings.push(format!(
                    "`{path}.mode` is not auto, compositor, simulated or opaque; keeping {}",
                    default.mode.as_str()
                ));
            }
        }
    }
    out.opacity = number(object, "opacity", default.opacity, 0.05, 1.0, path, warnings);
    out.radius = number(object, "radius", default.radius, 0.0, 64.0, path, warnings);
    out.border = number(object, "border", default.border, 0.0, 4.0, path, warnings);
    out.blur_sigma = number(
        object,
        "blur_sigma",
        default.blur_sigma,
        0.0,
        80.0,
        path,
        warnings,
    );
    out.frost = number(object, "frost", default.frost, 0.0, 1.0, path, warnings);
    out
}

/// Parses the top-level `effects` block from a component config, keeping per-surface defaults.
pub fn parse_effects(
    object: &Map<String, Value>,
    defaults: Effects,
    warnings: &mut Vec<String>,
) -> Effects {
    let Some(value) = object.get("effects") else {
        return defaults;
    };
    let Some(section) = value.as_object() else {
        warnings.push("`effects` is not an object; keeping defaults".to_owned());
        return defaults;
    };
    let mut out = defaults;
    if let Some(value) = section.get("bar") {
        out.bar = parse_surface(value, defaults.bar, "effects.bar", warnings);
    }
    if let Some(value) = section.get("popups") {
        out.popups = parse_surface(value, defaults.popups, "effects.popups", warnings);
    }
    if let Some(value) = section.get("dock") {
        out.dock = parse_surface(value, defaults.dock, "effects.dock", warnings);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse(value: serde_json::Value, defaults: Effects) -> (Effects, Vec<String>) {
        let mut warnings = Vec::new();
        let effects = parse_effects(
            value.as_object().expect("test config object"),
            defaults,
            &mut warnings,
        );
        (effects, warnings)
    }

    #[test]
    fn missing_effects_keeps_component_defaults() {
        let (effects, warnings) = parse(json!({ "theme": "dark" }), Effects::default());
        assert_eq!(effects, Effects::default());
        assert!(warnings.is_empty(), "{warnings:?}");
    }

    #[test]
    fn parses_all_fields_per_surface() {
        let (effects, warnings) = parse(
            json!({
                "effects": {
                    "bar": { "mode": "compositor", "opacity": 0.4, "radius": 8, "border": 2, "blur_sigma": 12, "frost": 0.3 },
                    "popups": { "mode": "simulated", "opacity": 0.7, "radius": 18, "border": 0, "blur_sigma": 26, "frost": 0.9 },
                    "dock": { "mode": "auto", "opacity": 0.52, "radius": 5, "border": 1, "blur_sigma": 18, "frost": 0.55 }
                }
            }),
            Effects::default(),
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(effects.bar.mode, EffectMode::Compositor);
        assert_eq!(effects.bar.opacity, 0.4);
        assert_eq!(effects.bar.radius, 8.0);
        assert_eq!(effects.bar.border, 2.0);
        assert_eq!(effects.bar.blur_sigma, 12.0);
        assert_eq!(effects.bar.frost, 0.3);
        assert_eq!(effects.popups.mode, EffectMode::Simulated);
        assert_eq!(effects.popups.radius, 18.0);
        assert_eq!(effects.popups.border, 0.0);
        assert_eq!(effects.popups.blur_sigma, 26.0);
        assert_eq!(effects.popups.frost, 0.9);
        assert_eq!(effects.dock.mode, EffectMode::Auto);
        assert_eq!(effects.dock.opacity, 0.52);
    }

    #[test]
    fn missing_sections_keep_their_own_defaults() {
        let defaults = Effects::default();
        let (effects, warnings) = parse(
            json!({ "effects": { "bar": { "mode": "opaque" } } }),
            defaults,
        );
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(effects.bar.mode, EffectMode::Opaque);
        assert_eq!(effects.bar.opacity, defaults.bar.opacity);
        assert_eq!(effects.popups, defaults.popups);
        assert_eq!(effects.dock, defaults.dock);
    }

    #[test]
    fn clamps_out_of_range_numbers() {
        let (effects, warnings) = parse(
            json!({
                "effects": {
                    "bar": { "opacity": 0.0, "radius": -4, "border": 99, "blur_sigma": 1000, "frost": 2 },
                    "popups": { "opacity": 5, "radius": 100, "border": -1, "blur_sigma": -2, "frost": -1 }
                }
            }),
            Effects::default(),
        );
        assert_eq!(effects.bar.opacity, 0.05);
        assert_eq!(effects.bar.radius, 0.0);
        assert_eq!(effects.bar.border, 4.0);
        assert_eq!(effects.bar.blur_sigma, 80.0);
        assert_eq!(effects.bar.frost, 1.0);
        assert_eq!(effects.popups.opacity, 1.0);
        assert_eq!(effects.popups.radius, 64.0);
        assert_eq!(effects.popups.border, 0.0);
        assert_eq!(effects.popups.blur_sigma, 0.0);
        assert_eq!(effects.popups.frost, 0.0);
        assert!(warnings.is_empty(), "clamping is not a warning: {warnings:?}");
    }

    #[test]
    fn invalid_values_warn_and_keep_defaults() {
        let defaults = Effects::default();
        let (effects, warnings) = parse(
            json!({
                "effects": {
                    "bar": { "mode": "plasma", "opacity": "bright", "radius": true },
                    "dock": "many"
                }
            }),
            defaults,
        );
        assert_eq!(effects.bar.mode, defaults.bar.mode);
        assert_eq!(effects.bar.opacity, defaults.bar.opacity);
        assert_eq!(effects.bar.radius, defaults.bar.radius);
        assert_eq!(effects.dock, defaults.dock);
        assert!(
            warnings.iter().any(|w| w.contains("effects.bar.mode")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("effects.bar.opacity")),
            "{warnings:?}"
        );
        assert!(
            warnings.iter().any(|w| w.contains("effects.dock")),
            "{warnings:?}"
        );
    }

    #[test]
    fn invalid_effects_section_warns_and_keeps_defaults() {
        let defaults = Effects::default();
        let (effects, warnings) = parse(json!({ "effects": [] }), defaults);
        assert_eq!(effects, defaults);
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("effects"), "{warnings:?}");
    }

    #[test]
    fn mode_round_trips_through_as_str_and_parse() {
        for mode in [
            EffectMode::Auto,
            EffectMode::Compositor,
            EffectMode::Simulated,
            EffectMode::Opaque,
        ] {
            assert_eq!(EffectMode::parse(mode.as_str()), Some(mode));
        }
        assert_eq!(EffectMode::parse("AUTO"), None);
        assert_eq!(EffectMode::default(), EffectMode::Auto);
    }

    #[test]
    fn legacy_mapping_matches_the_spec() {
        assert_eq!(
            legacy_mode(Some(false), Some(false), EffectMode::Auto),
            EffectMode::Opaque
        );
        assert_eq!(
            legacy_mode(Some(false), Some(true), EffectMode::Auto),
            EffectMode::Compositor
        );
        assert_eq!(
            legacy_mode(Some(true), Some(true), EffectMode::Auto),
            EffectMode::Compositor
        );
        assert_eq!(
            legacy_mode(Some(true), Some(false), EffectMode::Simulated),
            EffectMode::Simulated
        );
        assert_eq!(
            legacy_mode(None, None, EffectMode::Simulated),
            EffectMode::Simulated
        );
    }
}
