//! The settings window's Control Center palette: slate-blue accent, neutral glass hierarchy and
//! the three tight radii the window uses.

use std::path::PathBuf;

use omn_theme::jsonc;
use rune::{Color, oklcha};
use serde_json::Value;

/// The outer glass card, grouped tiles and switches/rows/controls.
pub(crate) const OUTER_RADIUS: f32 = 5.0;
pub(crate) const TILE_RADIUS: f32 = 4.0;
/// The sidebar rows' hover/selected pill: half the control radius, so the wider wash reads
/// as a soft band instead of a rounded button.
pub(crate) const NAV_RADIUS: f32 = 2.0;
pub(crate) const CONTROL_RADIUS: f32 = 6.0;

/// The settings palette folder under `apps/` and the variable that overrides its file path.
const APP: &str = "omn-settings";
const ENV: &str = "OMN_SETTINGS_COLORS";

/// The optional colour overrides read from `colors.jsonc`; `None` keeps the built-in colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Palette {
    /// The sidebar's translucent glass tint. A six-digit colour takes the sidebar's own glass
    /// alpha for the mode; an eight-digit one keeps its alpha.
    pub(crate) sidebar_fill: Option<Color>,
}

/// The palette's path: `$OMN_SETTINGS_COLORS` when set, else
/// `~/.config/omynix/apps/omn-settings/colors.jsonc`.
pub(crate) fn palette_path() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(ENV).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config()
            .join("apps")
            .join(APP)
            .join("colors.jsonc")
    })
}

/// Reads the optional palette at start-up. A missing file keeps every built-in colour; an
/// unreadable or malformed file warns once and does the same.
pub(crate) fn load_palette() -> (Palette, Vec<String>) {
    let Some(path) = palette_path() else {
        return (Palette::default(), Vec::new());
    };
    match std::fs::read_to_string(&path) {
        Ok(text) => match palette_from_json(&text) {
            Ok(result) => result,
            Err(why) => (
                Palette::default(),
                vec![format!("{}: {why}; using the built-in colours", path.display())],
            ),
        },
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            (Palette::default(), Vec::new())
        }
        Err(err) => (
            Palette::default(),
            vec![format!("{}: {err}; using the built-in colours", path.display())],
        ),
    }
}

/// Reads the keys this palette owns; unknown ones are ignored so the file can grow.
fn palette_from_json(text: &str) -> Result<(Palette, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err})"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object".to_owned());
    };
    let mut palette = Palette::default();
    let mut warnings = Vec::new();
    if let Some(value) = object.get("sidebar_fill") {
        match value.as_str() {
            Some(text) => match rune::color::hex(text) {
                Some(color) => palette.sidebar_fill = Some(color),
                None => warnings.push(format!(
                    "`sidebar_fill`: `{text}` is not #rgb, #rrggbb or #rrggbbaa; keeping the built-in colour"
                )),
            },
            None => warnings.push(
                "`sidebar_fill` is not a string; keeping the built-in colour".to_owned(),
            ),
        }
    }
    Ok((palette, warnings))
}

/// Every colour one theme mode paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colors {
    pub(crate) outer_fill: Color,
    pub(crate) outer_border: Color,
    pub(crate) sidebar_fill: Color,
    pub(crate) sidebar_sheen: Color,
    pub(crate) sidebar_border: Color,
    pub(crate) tile_fill: Color,
    pub(crate) tile_border: Color,
    /// The dropdown listbox's raised fill and border, opaque enough to stay legible over content.
    pub(crate) menu_fill: Color,
    pub(crate) menu_border: Color,
    pub(crate) row_hover: Color,
    pub(crate) row_selected: Color,
    pub(crate) text: Color,
    pub(crate) muted: Color,
    pub(crate) heading: Color,
    pub(crate) accent: Color,
    pub(crate) divider: Color,
    pub(crate) track_off: Color,
    /// The switch's on track: a neutral high-contrast fill, never the accent hue.
    pub(crate) track_on: Color,
    pub(crate) track_border: Color,
    /// The checked checkbox/radio tick: the track-border hue with more light.
    pub(crate) check_mark: Color,
    /// The solid knob on an on switch, inverting the track; the off knob is a translucent fill.
    pub(crate) knob_on: Color,
    pub(crate) shadow: Color,
    pub(crate) error_fill: Color,
    pub(crate) error_border: Color,
    pub(crate) error_text: Color,
}

/// The slate-blue glass palette for `dark` or light, with an opaque fallback when the compositor
/// cannot blur the window. `palette.sidebar_fill` overrides the sidebar tint when set.
pub(crate) fn colors(dark: bool, blur: bool, palette: &Palette) -> Colors {
    let sidebar_fill = sidebar_tint(palette, dark, blur);
    if dark {
        let accent = oklcha(0.68, 0.105, 252.0, 1.0);
        Colors {
            outer_fill: oklcha(
                0.205,
                0.012,
                255.0,
                if blur { 0.78 } else { 0.97 },
            ),
            outer_border: oklcha(0.46, 0.015, 252.0, 0.55),
            sidebar_fill,
            sidebar_sheen: if blur {
                Color::WHITE.alpha(0.055)
            } else {
                Color::TRANSPARENT
            },
            sidebar_border: oklcha(0.42, 0.014, 255.0, 0.28),
            tile_fill: oklcha(0.27, 0.012, 255.0, 0.72),
            tile_border: oklcha(0.46, 0.014, 252.0, 0.36),
            menu_fill: oklcha(0.235, 0.012, 255.0, 0.98),
            menu_border: oklcha(0.50, 0.014, 252.0, 0.50),
            row_hover: Color::WHITE.alpha(0.04),
            row_selected: accent.alpha(0.07),
            text: oklcha(0.96, 0.005, 255.0, 1.0),
            muted: oklcha(0.77, 0.008, 255.0, 0.82),
            heading: oklcha(0.99, 0.003, 255.0, 1.0),
            accent,
            divider: Color::WHITE.alpha(0.12),
            track_off: Color::WHITE.alpha(0.09),
            track_on: oklcha(0.80, 0.004, 255.0, 0.68),
            track_border: oklcha(0.52, 0.014, 255.0, 0.65),
            check_mark: oklcha(0.80, 0.014, 255.0, 0.95),
            knob_on: oklcha(0.30, 0.010, 255.0, 1.0),
            shadow: Color::BLACK.alpha(0.38),
            error_fill: oklcha(0.34, 0.085, 25.0, 0.72),
            error_border: oklcha(0.55, 0.12, 25.0, 0.75),
            error_text: oklcha(0.93, 0.04, 25.0, 1.0),
        }
    } else {
        let accent = oklcha(0.55, 0.115, 252.0, 1.0);
        Colors {
            outer_fill: oklcha(
                0.975,
                0.003,
                255.0,
                if blur { 0.68 } else { 0.98 },
            ),
            outer_border: oklcha(0.66, 0.008, 255.0, 0.48),
            sidebar_fill,
            sidebar_sheen: if blur {
                Color::WHITE.alpha(0.18)
            } else {
                Color::TRANSPARENT
            },
            sidebar_border: oklcha(0.66, 0.008, 255.0, 0.30),
            tile_fill: oklcha(1.0, 0.0, 255.0, 0.85),
            tile_border: oklcha(0.74, 0.008, 255.0, 0.40),
            menu_fill: oklcha(0.995, 0.002, 255.0, 0.98),
            menu_border: oklcha(0.72, 0.008, 255.0, 0.45),
            row_hover: Color::BLACK.alpha(0.03),
            row_selected: accent.alpha(0.055),
            text: oklcha(0.22, 0.012, 255.0, 1.0),
            muted: oklcha(0.45, 0.012, 255.0, 0.92),
            heading: oklcha(0.16, 0.012, 255.0, 1.0),
            accent,
            divider: Color::BLACK.alpha(0.10),
            track_off: Color::BLACK.alpha(0.07),
            track_on: oklcha(0.40, 0.008, 255.0, 0.72),
            track_border: oklcha(0.64, 0.010, 255.0, 0.60),
            check_mark: oklcha(0.78, 0.010, 255.0, 0.90),
            knob_on: oklcha(1.0, 0.0, 255.0, 1.0),
            shadow: Color::BLACK.alpha(0.22),
            error_fill: oklcha(0.90, 0.05, 25.0, 0.85),
            error_border: oklcha(0.68, 0.13, 25.0, 0.85),
            error_text: oklcha(0.38, 0.12, 25.0, 1.0),
        }
    }
}

/// The built-in sidebar tint when the palette omits `sidebar_fill` — the main pane's tint shifted
/// slightly cooler and lighter — or the configured colour with the sidebar's glass alpha when its
/// hex carries no alpha of its own.
fn sidebar_tint(palette: &Palette, dark: bool, blur: bool) -> Color {
    let alpha = match (dark, blur) {
        (true, true) => 0.65,
        (true, false) => 0.97,
        (false, true) => 0.58,
        (false, false) => 0.98,
    };
    // The sidebar is the outer tint shifted slightly cooler and lighter so the two panes stay
    // related without reading as the same glass.
    const SIDEBAR_LIGHT_DELTA: f32 = 0.055;
    const SIDEBAR_CHROMA_DELTA: f32 = 0.004;
    const SIDEBAR_HUE_SHIFT: f32 = -7.0;
    match palette.sidebar_fill {
        Some(color) if color.a < 1.0 => color,
        Some(color) => color.alpha(alpha),
        None if dark => oklcha(
            0.205 + SIDEBAR_LIGHT_DELTA,
            0.012 + SIDEBAR_CHROMA_DELTA,
            255.0 + SIDEBAR_HUE_SHIFT,
            alpha,
        ),
        None => oklcha(
            0.975 - SIDEBAR_LIGHT_DELTA,
            0.003 + SIDEBAR_CHROMA_DELTA,
            255.0 + SIDEBAR_HUE_SHIFT,
            alpha,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_palette_keeps_the_builtin_sidebar_tint() {
        let (palette, warnings) = palette_from_json("{}").expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(palette.sidebar_fill, None);
        assert_eq!(
            colors(true, true, &palette).sidebar_fill,
            colors(true, true, &Palette::default()).sidebar_fill
        );
    }

    #[test]
    fn a_configured_sidebar_fill_overrides_both_modes() {
        let (palette, warnings) =
            palette_from_json(r##"{ "sidebar_fill": "#3a494f" }"##).expect("valid JSON");
        assert!(warnings.is_empty());
        let custom = rune::color::hex("#3a494f").expect("hex");
        assert_eq!(
            colors(true, true, &palette).sidebar_fill,
            custom.alpha(0.65)
        );
        assert_eq!(
            colors(false, true, &palette).sidebar_fill,
            custom.alpha(0.58)
        );
    }

    #[test]
    fn light_glass_is_translucent_and_keeps_the_opaque_fallback() {
        let light = colors(false, true, &Palette::default());
        let dark = colors(true, true, &Palette::default());
        let opaque_light = colors(false, false, &Palette::default());
        assert!(
            (light.outer_fill.a - 0.68).abs() < 1e-6,
            "{}",
            light.outer_fill.a
        );
        assert!(
            (light.sidebar_fill.a - 0.58).abs() < 1e-6,
            "{}",
            light.sidebar_fill.a
        );
        assert!(
            (dark.outer_fill.a - 0.78).abs() < 1e-6,
            "{}",
            dark.outer_fill.a
        );
        assert!(
            (dark.sidebar_fill.a - 0.65).abs() < 1e-6,
            "{}",
            dark.sidebar_fill.a
        );
        assert!((opaque_light.outer_fill.a - 0.98).abs() < 1e-6);
        assert!((opaque_light.sidebar_fill.a - 0.98).abs() < 1e-6);
        assert!(light.sidebar_sheen.a > 0.0);
        assert!(light.outer_fill.a < dark.outer_fill.a);
        assert!(light.sidebar_fill.a < dark.sidebar_fill.a);
    }

    #[test]
    fn an_eight_digit_sidebar_fill_keeps_its_own_alpha() {
        let (palette, warnings) =
            palette_from_json(r##"{ "sidebar_fill": "#11223380" }"##).expect("valid JSON");
        assert!(warnings.is_empty());
        let custom = rune::color::hex("#11223380").expect("hex");
        assert_eq!(colors(true, true, &palette).sidebar_fill, custom);
        assert_eq!(colors(false, false, &palette).sidebar_fill, custom);
    }

    #[test]
    fn a_bad_sidebar_fill_warns_and_keeps_the_default() {
        let (palette, warnings) =
            palette_from_json(r##"{ "sidebar_fill": "slate" }"##).expect("valid JSON");
        assert_eq!(palette, Palette::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("sidebar_fill"), "{warnings:?}");
        let (palette, warnings) =
            palette_from_json(r##"{ "sidebar_fill": 12 }"##).expect("valid JSON");
        assert_eq!(palette, Palette::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("sidebar_fill"), "{warnings:?}");
    }

    #[test]
    fn unknown_keys_are_ignored() {
        let (palette, warnings) =
            palette_from_json(r##"{ "future_key": "#ffffff" }"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(palette, Palette::default());
    }

    #[test]
    fn the_dropdown_surface_is_nearly_opaque_in_both_modes() {
        for dark in [true, false] {
            for blur in [true, false] {
                let c = colors(dark, blur, &Palette::default());
                assert!(
                    c.menu_fill.a >= 0.9,
                    "dark={dark} blur={blur} menu fill alpha {}",
                    c.menu_fill.a
                );
                assert!(
                    c.menu_border.a > 0.0,
                    "dark={dark} blur={blur} menu border alpha {}",
                    c.menu_border.a
                );
            }
        }
    }
}
