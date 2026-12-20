//! The settings window's Control Center palette: slate-blue accent, neutral glass hierarchy and
//! the three tight radii the window uses.

use rune::{Color, oklcha};

/// The outer glass card, grouped tiles and switches/rows/controls.
pub(crate) const OUTER_RADIUS: f32 = 12.0;
pub(crate) const TILE_RADIUS: f32 = 8.0;
pub(crate) const CONTROL_RADIUS: f32 = 6.0;

/// Every colour one theme mode paints with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Colors {
    pub(crate) outer_fill: Color,
    pub(crate) outer_border: Color,
    pub(crate) sidebar_fill: Color,
    pub(crate) sidebar_border: Color,
    pub(crate) tile_fill: Color,
    pub(crate) tile_border: Color,
    pub(crate) row_hover: Color,
    pub(crate) row_selected: Color,
    pub(crate) text: Color,
    pub(crate) muted: Color,
    pub(crate) heading: Color,
    pub(crate) accent: Color,
    pub(crate) accent_soft: Color,
    pub(crate) divider: Color,
    pub(crate) track_off: Color,
    pub(crate) track_on: Color,
    pub(crate) track_border: Color,
    pub(crate) knob: Color,
    pub(crate) shadow: Color,
    pub(crate) error_fill: Color,
    pub(crate) error_border: Color,
    pub(crate) error_text: Color,
}

/// The slate-blue glass palette for `dark` or light, with an opaque fallback when the compositor
/// cannot blur the window.
pub(crate) fn colors(dark: bool, blur: bool) -> Colors {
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
            sidebar_fill: oklcha(0.165, 0.012, 255.0, if blur { 0.55 } else { 0.35 }),
            sidebar_border: oklcha(0.42, 0.014, 255.0, 0.28),
            tile_fill: oklcha(0.27, 0.012, 255.0, 0.72),
            tile_border: oklcha(0.46, 0.014, 252.0, 0.36),
            row_hover: Color::WHITE.alpha(0.07),
            row_selected: accent.alpha(0.28),
            text: oklcha(0.96, 0.005, 255.0, 1.0),
            muted: oklcha(0.77, 0.008, 255.0, 0.82),
            heading: oklcha(0.99, 0.003, 255.0, 1.0),
            accent,
            accent_soft: accent.alpha(0.22),
            divider: Color::WHITE.alpha(0.12),
            track_off: oklcha(0.38, 0.012, 255.0, 1.0),
            track_on: accent,
            track_border: oklcha(0.52, 0.014, 255.0, 0.65),
            knob: oklcha(0.97, 0.003, 255.0, 1.0),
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
                if blur { 0.86 } else { 0.98 },
            ),
            outer_border: oklcha(0.66, 0.008, 255.0, 0.48),
            sidebar_fill: oklcha(0.925, 0.008, 255.0, 0.58),
            sidebar_border: oklcha(0.66, 0.008, 255.0, 0.30),
            tile_fill: oklcha(1.0, 0.0, 255.0, 0.85),
            tile_border: oklcha(0.74, 0.008, 255.0, 0.40),
            row_hover: Color::BLACK.alpha(0.05),
            row_selected: accent.alpha(0.20),
            text: oklcha(0.22, 0.012, 255.0, 1.0),
            muted: oklcha(0.45, 0.012, 255.0, 0.92),
            heading: oklcha(0.16, 0.012, 255.0, 1.0),
            accent,
            accent_soft: accent.alpha(0.16),
            divider: Color::BLACK.alpha(0.10),
            track_off: oklcha(0.79, 0.008, 255.0, 1.0),
            track_on: accent,
            track_border: oklcha(0.64, 0.010, 255.0, 0.60),
            knob: oklcha(1.0, 0.0, 255.0, 1.0),
            shadow: Color::BLACK.alpha(0.22),
            error_fill: oklcha(0.90, 0.05, 25.0, 0.85),
            error_border: oklcha(0.68, 0.13, 25.0, 0.85),
            error_text: oklcha(0.38, 0.12, 25.0, 1.0),
        }
    }
}
