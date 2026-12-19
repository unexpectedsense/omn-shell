//! The dock's colours: the pill, its hairline and the fallback glyph tints.
//!
//! `dock.jsonc` picks the dark or light mode; the colours are still this file's built-ins. The
//! suite's theme crate owns the colour type and the palette loader, but the dock's keys are not in
//! that loader's set yet, so a dock palette file is a later step. The glass fill and its hairline
//! stay a dock rule. They are written in OKLCH so they read like the bar's colours.

use omn_theme::{Color, oklcha};

/// The pill's dark or light colours, chosen by `dock.jsonc`'s `theme` key.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Theme {
    /// The dark slate panel the dock has drawn since its first step.
    #[default]
    Dark,
    /// A light panel for a light desktop.
    Light,
}

/// The pill's fill: dark and slightly translucent normally, white 18 % for the opt-in glass, or
/// a light panel for the light theme. `glass` wins over the theme.
pub(crate) fn pill(glass: bool, theme: Theme) -> Color {
    if glass {
        oklcha(1.0, 0.0, 0.0, 0.18)
    } else {
        match theme {
            Theme::Dark => oklcha(0.20, 0.012, 265.0, 0.86),
            Theme::Light => oklcha(0.97, 0.004, 265.0, 0.88),
        }
    }
}

/// The pill's hairline: white 30 % over glass, a point lighter than the dark fill otherwise, and
/// a soft grey over the light fill.
pub(crate) fn border(glass: bool, theme: Theme) -> Color {
    if glass {
        oklcha(1.0, 0.0, 0.0, 0.30)
    } else {
        match theme {
            Theme::Dark => oklcha(0.32, 0.014, 265.0, 0.72),
            Theme::Light => oklcha(0.72, 0.012, 265.0, 0.55),
        }
    }
}

/// One muted tint per app whose icon did not resolve, so the fallback glyphs read as distinct
/// squares.
pub(crate) fn item(i: usize) -> Color {
    const HUES: [f32; 5] = [265.0, 210.0, 160.0, 25.0, 330.0];
    oklcha(0.70, 0.09, HUES[i % HUES.len()], 0.95)
}

/// The initial inside a fallback glyph: near-white, legible on every tint above.
pub(crate) fn label() -> Color {
    oklcha(0.96, 0.004, 265.0, 0.92)
}

/// The menu's row text: near-white on the dark panel, near-black on the light one, so the card
/// reads as the dock's own panel rather than a second surface.
pub(crate) fn text(theme: Theme) -> Color {
    match theme {
        Theme::Dark => oklcha(0.94, 0.004, 265.0, 0.95),
        Theme::Light => oklcha(0.24, 0.012, 265.0, 0.95),
    }
}

/// The menu's section divider: the theme's text colour at a lower alpha, so it reads crisper and
/// more noticeable than the pill's hairline without becoming a second border.
pub(crate) fn divider(theme: Theme) -> Color {
    text(theme).alpha(0.34)
}

/// The wash a menu row paints under the pointer: the dividers' theme colour, faded well below
/// their alpha so it reads as a background without becoming a second divider.
pub(crate) fn hover(theme: Theme) -> Color {
    divider(theme).alpha(0.16)
}

/// The muted ink for secondary labels such as the menu's `No windows` row: [`text`] at 60 %.
pub(crate) fn muted(theme: Theme) -> Color {
    text(theme).alpha(0.60)
}

/// The running-app dot: [`muted`], so it marks the entry under the icon without competing with
/// the icon or the label.
pub(crate) fn dot(theme: Theme) -> Color {
    muted(theme)
}

/// The hover label's drop shadow: a soft black under the bubble, as AGS's
/// `--omn-glass-shadow` (`0 4px 28px rgba(0, 0, 0, 0.45)`), so the label reads as a floating
/// card over the icons rather than a hole in the row.
pub(crate) fn shadow() -> Color {
    oklcha(0.0, 0.0, 0.0, 0.45)
}

/// The menu's focused row: a soft accent that stays legible on both panels, so the mark reads
/// without moving the row.
pub(crate) fn accent() -> Color {
    oklcha(0.72, 0.14, 255.0, 1.0)
}

/// The fixed opaque backdrop the headless scene paints behind the transparent headroom, so the
/// PNG can be read and hashed without a wallpaper behind it. The live dock never draws it.
pub(crate) fn snapshot_backdrop() -> Color {
    oklcha(0.16, 0.02, 265.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_two_themes_choose_different_pill_fills() {
        assert_ne!(pill(false, Theme::Dark), pill(false, Theme::Light));
        assert_ne!(border(false, Theme::Dark), border(false, Theme::Light));
    }

    #[test]
    fn glass_paints_the_same_white_in_both_themes() {
        assert_eq!(pill(true, Theme::Dark), pill(true, Theme::Light));
        assert_eq!(border(true, Theme::Dark), border(true, Theme::Light));
    }

    #[test]
    fn the_menu_divider_is_the_theme_text_at_a_lower_alpha() {
        for theme in [Theme::Dark, Theme::Light] {
            let line = divider(theme);
            let words = text(theme);
            assert_eq!(line.a, 0.34);
            assert_eq!(
                (line.r, line.g, line.b),
                (words.r, words.g, words.b),
                "the divider stays on the theme's text colour"
            );
            assert!(line.a < border(false, theme).a);
        }
    }

    #[test]
    fn the_menu_hover_wash_is_the_divider_colour_more_faded() {
        for theme in [Theme::Dark, Theme::Light] {
            let wash = hover(theme);
            let line = divider(theme);
            assert_eq!(
                (wash.r, wash.g, wash.b),
                (line.r, line.g, line.b),
                "the hover wash keeps the dividers' theme-derived colour"
            );
            assert_eq!(wash.a, 0.16);
            assert!(wash.a < line.a, "and reads more muted than the divider");
        }
    }
}
