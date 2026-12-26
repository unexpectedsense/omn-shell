//! Presentation helpers for the portable effect modes.

use omn_config::{EffectMode, SurfaceEffects};
use rune::{Color, El, SystemMaterial, el, tok};

use crate::theme::{jsonc, palette};

/// The effect backend actually used by a view for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Backend {
    Compositor,
    Simulated,
    Opaque,
}

/// Resolves a configured mode against the compositor's reported blur capability.
pub(crate) fn resolve(mode: EffectMode, supported: bool) -> Backend {
    match mode {
        EffectMode::Auto if supported => Backend::Compositor,
        EffectMode::Auto => Backend::Opaque,
        EffectMode::Compositor => Backend::Compositor,
        EffectMode::Simulated => Backend::Simulated,
        EffectMode::Opaque => Backend::Opaque,
    }
}

pub(crate) fn is_glass(effects: SurfaceEffects) -> bool {
    effects.mode != EffectMode::Opaque
}

/// The panel tint for this backend. The legacy palette alpha applies until the user overrides the
/// opacity away from the default; both dark and light keep their existing palette values by
/// default.
pub(crate) fn tint(
    palette: &palette::Palette,
    dark: bool,
    effects: SurfaceEffects,
    backend: Backend,
) -> Color {
    let blur = matches!(backend, Backend::Compositor | Backend::Simulated);
    let mut color = palette.tint_with_glass(dark, is_glass(effects), blur);
    if (effects.opacity - SurfaceEffects::bar_defaults().opacity).abs() > 1e-5 {
        color.a = effects.opacity;
    }
    color
}

/// Border width: a custom value replaces the legacy thick/thin toggle; the default keeps it.
pub(crate) fn border_width(effects: SurfaceEffects, legacy: f32) -> f32 {
    if (effects.border - SurfaceEffects::popups_defaults().border).abs() > 1e-5 {
        effects.border
    } else {
        legacy
    }
}

/// Corner radius: a custom value replaces the component's built-in radius; the default keeps it.
pub(crate) fn radius(effects: SurfaceEffects, legacy: f32) -> f32 {
    if (effects.radius - SurfaceEffects::popups_defaults().radius).abs() > 1e-5 {
        effects.radius
    } else {
        legacy
    }
}

/// Applies the resolved backend to a rounded card: compositor material, in-surface blur/sheen or
/// nothing for the opaque fallback.
pub(crate) fn apply_card(
    mut card: El,
    effects: SurfaceEffects,
    dark: bool,
    supported: bool,
    legacy_radius: f32,
) -> El {
    let custom_radius = radius(effects, legacy_radius);
    if (custom_radius - legacy_radius).abs() > 1e-5 {
        card = card.radius(custom_radius);
    }
    match resolve(effects.mode, supported) {
        Backend::Compositor => card.system_material(SystemMaterial::Glass),
        Backend::Simulated => {
            let t = tok::theme(dark);
            let accent = tok::accent(0, dark);
            card.backdrop_blur(effects.blur_sigma)
                .gradient(t.knob.alpha(0.08), accent.alpha(0.04))
        }
        Backend::Opaque => card,
    }
}

/// A subtle themed underlay behind the bar band, so the simulated mode has in-window content to
/// blur instead of pretending to see the desktop.
pub(crate) fn bar_underlay(dark: bool, height: f32) -> El {
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    el().key("simulated-bar-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h(height)
        .fill(t.card)
        .gradient(t.bg, accent.alpha(0.16))
}

/// Serializes one surface effect object for targeted JSONC edits.
pub(crate) fn surface_value(effects: SurfaceEffects) -> serde_json::Value {
    serde_json::json!({
        "mode": effects.mode.as_str(),
        "opacity": effects.opacity,
        "radius": effects.radius,
        "border": effects.border,
        "blur_sigma": effects.blur_sigma,
        "frost": effects.frost,
    })
}

/// Normalizes and validates a settings edit before it reaches disk.
pub(crate) fn validate(text: &str) -> Result<(), String> {
    let normalized = jsonc::normalize(text);
    let value: serde_json::Value =
        serde_json::from_str(&normalized).map_err(|err| format!("not valid JSON ({err})"))?;
    if !value.is_object() {
        return Err("not a JSON object".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use omn_config::{Effects, SurfaceEffects};

    #[test]
    fn auto_uses_the_compositor_when_supported_and_falls_back_to_opaque() {
        assert_eq!(resolve(EffectMode::Auto, true), Backend::Compositor);
        assert_eq!(resolve(EffectMode::Auto, false), Backend::Opaque);
        assert_eq!(
            resolve(EffectMode::Compositor, false),
            Backend::Compositor
        );
        assert_eq!(resolve(EffectMode::Simulated, true), Backend::Simulated);
        assert_eq!(resolve(EffectMode::Opaque, true), Backend::Opaque);
    }

    #[test]
    fn default_effects_keep_the_existing_palette_tint() {
        let palette = crate::theme::palette::Palette::default();
        let effects = Effects::default().bar;
        for dark in [true, false] {
            let backend = resolve(effects.mode, true);
            assert_eq!(
                tint(&palette, dark, effects, backend),
                palette.tint_with_glass(dark, true, true)
            );
        }
    }

    #[test]
    fn custom_opacity_overrides_the_tint_alpha() {
        let palette = crate::theme::palette::Palette::default();
        let mut effects = SurfaceEffects::bar_defaults();
        effects.opacity = 0.7;
        let color = tint(&palette, true, effects, Backend::Compositor);
        assert_eq!(color.a, 0.7);
        effects.opacity = 0.2;
        let color = tint(&palette, false, effects, Backend::Simulated);
        assert_eq!(color.a, 0.2);
    }

    #[test]
    fn default_border_and_radius_defer_to_legacy_controls() {
        let default = SurfaceEffects::popups_defaults();
        assert_eq!(border_width(default, 2.0), 2.0);
        assert_eq!(radius(default, 7.0), 7.0);
        let mut custom = default;
        custom.border = 0.5;
        custom.radius = 18.0;
        assert_eq!(border_width(custom, 2.0), 0.5);
        assert_eq!(radius(custom, 7.0), 18.0);
    }

    #[test]
    fn glass_mode_is_false_only_for_opaque() {
        assert!(is_glass(SurfaceEffects::bar_defaults()));
        assert!(!is_glass(SurfaceEffects {
            mode: EffectMode::Opaque,
            ..SurfaceEffects::bar_defaults()
        }));
    }
}
