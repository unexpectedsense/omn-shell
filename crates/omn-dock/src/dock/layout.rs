//! The dock's measurements and the magnification curve.
//!
//! Every length is a multiple of one icon size, taken from the AGS reference dock: a base icon of
//! 24 logical points, a 4-point gap, 7 points of horizontal padding, 7 above the row and 6 below
//! it, a 5-point corner radius and a 2.2 peak that the ambient expansion multiplies. The ratios
//! live at the top so the EQ test at 24 can be read against them.
//!
//! The peak is `icon * max_scale * expansion`, not `icon * max_scale`: AGS's `maxIconSize()` drops
//! the expansion and its headroom is short by that factor, so this file uses the real peak.
//!
//! `expansion` is a parameter because the two anchor modes disagree: the centred row keeps AGS's
//! 1.12 ambient growth, while the pointer-anchored row has none (`1.0`), so its surface, headroom
//! and peak are smaller. The rest row is identical in both modes; only the pointer inside changes.
//!
//! The palette now lives in `omn-theme`, so the colours are no longer this file's problem; the
//! pill's geometry stays a dock rule, because no other component draws a pill.

use std::f32::consts::PI;

use rune::{Family, TextStyle};

use super::{Anchor, Magnify};

/// The icon size, in logical points, the dock uses with no environment override.
pub(crate) const ICON_DEFAULT: f32 = 24.0;
/// The accepted icon sizes: below 16 the labels stop reading, above 96 the row stops fitting.
pub(crate) const ICON_MIN: f32 = 16.0;
pub(crate) const ICON_MAX: f32 = 96.0;
/// The number of items with no environment override: large enough to show the whole bell and
/// both truncated ends.
pub(crate) const ITEMS_DEFAULT: usize = 15;
pub(crate) const ITEMS_MIN: usize = 1;
pub(crate) const ITEMS_MAX: usize = 60;

// The AGS proportions, all measured against one base icon. `gap 4`, `pad 7`, `bottom 6` and
// `radius 5` at base 24 are exactly these ratios.
//
// The gap is between slots. A real icon paints inside its slot and its SVG carries its own
// transparent margin, which adds to the visible air without changing this number; that margin is
// a paint concern and must not be folded into the geometry. See the design note, "Slot versus
// painted ink: the perceived gap".
pub(crate) const GAP_RATIO: f32 = 4.0 / 24.0;
pub(crate) const PAD_RATIO: f32 = 7.0 / 24.0;
/// The strip under the icons: 2 points to the pill's bottom, the 3-point running-app dot and 1
/// point up to the icons' base. It is a constant of its own, read by the geometry and by the dot
/// that hangs in it. AGS's running geometry (`ICON_BOTTOM_PAD = 6`, `DOT_BASE_GAP = 2`,
/// `DOT_ICON_GAP = 1`) puts the dot near the icon, not at the pill's edge; its header comment has
/// the two gaps the other way round, and the code is what the dock draws.
pub(crate) const INDICATOR_STRIP_RATIO: f32 = 6.0 / 24.0;
/// The pill is a rounded rectangle, not a capsule: AGS's effective radius is 5 at base 24.
pub(crate) const PILL_RADIUS_RATIO: f32 = 5.0 / 24.0;
/// The placeholder square's radius, kept from step 2.
pub(crate) const ITEM_RADIUS_RATIO: f32 = 0.28;

// The label and the running dot are absolute points, not icon ratios: AGS fixes both, so they do
// not grow with the icon size.
//
// The label's headroom is what makes the surface taller. The pill and the icons stay measured from
// the bottom edge, so turning the label on only grows the surface upward and moves nothing else.
//
// The four measurements below are read by the view that draws the dots and the label; they land
// here, beside the headroom, so the geometry and that drawing cannot disagree on a number.
/// The room the hover label reserves above the pill, when `tooltip.enabled` is on. AGS reserves
/// 34 pt for its smaller tail; the larger tail below needs 2 pt more, which keeps the bubble a
/// point below the surface's top edge.
pub(crate) const TOOLTIP_HEADROOM: f32 = 36.0;
/// The air between the tallest drawn icon and the label's bottom edge.
pub(crate) const TOOLTIP_TIP_GAP: f32 = 4.0;
/// The label's box height: one 15 pt line of text centred with about four and a half points above
/// and below, which is the air the owner asked for after reading 20 pt as cramped.
pub(crate) const TOOLTIP_H: f32 = 24.0;

/// The bubble's corner radius: AGS's `--omn-tooltip-radius` of 3 px, much tighter than the
/// pill's 5/24, so the label reads as a bubble and not as a second panel.
pub(crate) const TOOLTIP_RADIUS: f32 = 3.0;

/// The bubble's horizontal padding, hugging the name: 11 pt, between AGS's tight 8 px and the
/// 13 the owner read as excessive at this size.
pub(crate) const TOOLTIP_PAD_X: f32 = 11.0;

/// The tail's width and height. Measured from AGS's `assets/tooltip-arrow.svg`: a 50x27 viewBox
/// whose triangle is 48 units across and peaks at 26.4, drawn at 12 px, so 11.52 wide and 6.34
/// tall. Ours is larger at the same slope: 16 x 9, which the owner read as a touch bigger than
/// the AGS dock without overdoing it.
pub(crate) const TOOLTIP_ARROW_W: f32 = 16.0;
pub(crate) const TOOLTIP_ARROW_H: f32 = 9.0;

/// How deep the tail tucks into the bubble's bottom edge, so no seam shows where the two meet
/// (AGS's `margin-top: -3px` and `translateY(-0.5px)`). The tail is painted after the bubble and
/// covers that much of its edge, border included. One point less than AGS hangs the visible tail
/// a point lower, which is how the owner reads it at this size.
pub(crate) const TOOLTIP_ARROW_TUCK: f32 = 2.0;

/// The label's whole box: the bubble plus the tail's exposed part, which is what the headroom
/// has to hold.
pub(crate) const TOOLTIP_BOX_H: f32 = TOOLTIP_H + TOOLTIP_ARROW_H - TOOLTIP_ARROW_TUCK;
/// The running-app dot's diameter, inside the indicator strip under the icon.
pub(crate) const DOT_SIZE: f32 = 3.0;
/// The running dot's centre above the surface's bottom edge. The strip is 6 pt deep, as AGS's
/// `ICON_BOTTOM_PAD`: 2 pt from the pill's bottom to the dot, the 3 pt dot, 1 pt of air up to the
/// icon's base, so the centre sits `2 + 1.5` from the bottom and the dot hugs its icon.
pub(crate) const DOT_CENTRE_FROM_BOTTOM: f32 = 3.5;

/// The hover label's text: 12 pt at a medium weight between the menu's body and title, so the
/// name reads as the dock's own label rather than a second style.
pub(crate) const TOOLTIP: TextStyle = TextStyle::new(12.0, 500.0).family(Family::Named("Inter"));

/// The curve's peak in slots: the icon under the pointer reaches `MAX_SCALE` before expansion.
pub(crate) const MAX_SCALE: f32 = 2.2;
/// The macOS-like growth of every icon while the pointer is inside, with its own slower easing.
pub(crate) const EXPANSION: f32 = 1.12;
/// The vertical elevation at the peak, as a fraction of the drawn icon, and its curve exponent.
pub(crate) const RISE_FACTOR: f32 = 0.12;
pub(crate) const RISE_CURVE: f32 = 1.5;
/// The falloff radius in slots (one slot is a base icon plus a gap), as in AGS.
pub(crate) const RADIUS_SLOTS: f32 = 3.0;
/// The transparent distance between the pill and the bottom edge. AGS sits flush; a different
/// value only grows the surface.
pub(crate) const BOTTOM_GAP: f32 = 0.0;
/// The invisible input strip along the bottom edge while the dock is auto-hidden.
pub(crate) const TRIGGER_H: f32 = 6.0;

/// The separator's vertical rule: a 1 pt hairline about 60 % of the icon slot height.
pub(crate) const SEPARATOR_RULE_W: f32 = 1.0;
pub(crate) const SEPARATOR_RULE_H_RATIO: f32 = 0.6;
/// The message slot's bounded width: Rune has no text measurement in this rev, so each scalar
/// gets a generous fixed advance plus padding. The config caps the label at 24 scalars.
pub(crate) const MESSAGE_CHAR_W: f32 = 8.0;
pub(crate) const MESSAGE_PAD_X: f32 = 8.0;
/// The message's quiet Inter face: smaller than the hover label and calmer.
pub(crate) const SEPARATOR_TEXT: TextStyle =
    TextStyle::new(10.0, 400.0).family(Family::Named("Inter"));

/// The fixed slot width a non-empty separator label asks for; empty asks for none.
pub(crate) fn message_width(label: &str) -> f32 {
    let chars = label.chars().count();
    if chars == 0 {
        0.0
    } else {
        chars as f32 * MESSAGE_CHAR_W + 2.0 * MESSAGE_PAD_X
    }
}

/// The centred row's worst-case extra width, in slots: the peak (1.2) and its three neighbours
/// on each side (0.9 + 0.3 each). The centred surface is sized from this, so no pointer position
/// can widen the pill past it. The pointer row sizes itself from the bell's whole area instead
/// ([`Geometry::side_growth`]).
const BELL_EXCESS_SLOTS: f32 = 3.6;

/// One geometry: every measurement derived from one icon size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    /// The square each icon occupies at rest, in points.
    pub(crate) icon: f32,
    /// The number of app slots (pinned plus dynamic running apps).
    pub(crate) items: usize,
    /// How many of the app slots are pinned, before the synthetic separator.
    pub(crate) pinned: usize,
    /// The `separator.label` slot width (`0` when the label is empty).
    pub(crate) message_w: f32,
    pub(crate) gap: f32,
    /// The pill's horizontal padding, on both sides.
    pub(crate) pad_x: f32,
    /// The padding between the icon's top and the pill's top.
    pub(crate) pad_top: f32,
    /// The indicator strip under the icons, between their bottom and the pill's bottom.
    pub(crate) pad_bottom: f32,
    pub(crate) radius: f32,
    pub(crate) bottom_gap: f32,
    /// The room above the pill the hover label reserves; `0` when the label is off.
    pub(crate) tooltip: f32,
    pub(crate) expansion: f32,
    pub(crate) max_scale: f32,
    pub(crate) rise_factor: f32,
    pub(crate) rise_curve: f32,
    pub(crate) radius_slots: f32,
}

impl Geometry {
    /// The geometry of `size`-point icons at the default item count, with `expansion` as the
    /// ambient growth: [`EXPANSION`] for the centred row, `1.0` for the pointer-anchored row.
    pub(crate) fn from_icon_size(size: f32, expansion: f32) -> Self {
        Self {
            icon: size,
            items: ITEMS_DEFAULT,
            pinned: ITEMS_DEFAULT,
            message_w: 0.0,
            gap: size * GAP_RATIO,
            pad_x: size * PAD_RATIO,
            pad_top: size * PAD_RATIO,
            pad_bottom: size * INDICATOR_STRIP_RATIO,
            radius: size * PILL_RADIUS_RATIO,
            bottom_gap: BOTTOM_GAP,
            tooltip: 0.0,
            expansion,
            max_scale: MAX_SCALE,
            rise_factor: RISE_FACTOR,
            rise_curve: RISE_CURVE,
            radius_slots: RADIUS_SLOTS,
        }
    }

    /// The same geometry with `items` icons, all pinned, for the live row and the tests.
    pub(crate) fn with_items(mut self, items: usize) -> Self {
        self.items = items;
        self.pinned = items;
        self
    }

    /// Treat the first `pinned` app slots as pinned and the rest as dynamic running apps.
    pub(crate) fn with_pinned(mut self, pinned: usize) -> Self {
        self.pinned = pinned.min(self.items);
        self
    }

    /// Set the row from explicit pinned and dynamic app counts.
    pub(crate) fn with_row(mut self, pinned: usize, dynamic: usize) -> Self {
        self.items = pinned + dynamic;
        self.pinned = pinned;
        self
    }

    /// The message label placed at the right of the separator when no dynamic app runs.
    pub(crate) fn with_message(mut self, label: &str) -> Self {
        self.message_w = message_width(label);
        self
    }

    /// The dynamic (unpinned running) app slots.
    pub(crate) fn dynamic(&self) -> usize {
        self.items.saturating_sub(self.pinned)
    }

    /// Whether the message slot is drawn: no dynamic apps and a non-empty label.
    pub(crate) fn shows_message(&self) -> bool {
        self.dynamic() == 0 && self.message_w > 0.0
    }

    /// The air to the left of the separator rule, matching the right pad so the rule sits
    /// symmetrically between the last pin and the settings cog.
    pub(crate) fn separator_left_pad(&self) -> f32 {
        self.gap
    }

    /// The breathing room to the right of the separator rule before the settings icon, message
    /// or dynamic apps.
    pub(crate) fn separator_right_pad(&self) -> f32 {
        self.gap
    }

    /// The separator's slot footprint: left air, the 1 pt rule and right air.
    pub(crate) fn separator_w(&self) -> f32 {
        self.separator_left_pad() + SEPARATOR_RULE_W + self.separator_right_pad()
    }

    /// The fixed elements that never magnify (the separator and, when shown, the message) and how
    /// many of them the row carries.
    fn static_extras(&self) -> (f32, usize) {
        let mut fixed = self.separator_w();
        let mut extra = 1;
        if self.shows_message() {
            fixed += self.message_w;
            extra += 1;
        }
        (fixed, extra)
    }

    /// The synthetic elements between the pinned and dynamic app slots: separator, settings icon
    /// and, when shown, the message. The settings icon magnifies like an app slot.
    fn extra_count(&self) -> usize {
        self.static_extras().1 + 1
    }

    fn element_gap_count(&self) -> usize {
        (self.items + self.extra_count()).saturating_sub(1)
    }

    /// The same geometry with the hover label's headroom, or without it. It only lengthens the
    /// surface: the pill and the icons keep their absolute distance from the bottom edge.
    pub(crate) fn with_tooltip(mut self, enabled: bool) -> Self {
        self.tooltip = if enabled { TOOLTIP_HEADROOM } else { 0.0 };
        self
    }

    /// The tallest drawn icon: the real peak, expansion included.
    pub(crate) fn peak(&self) -> f32 {
        self.icon * self.max_scale * self.expansion
    }

    /// The elevation of the tallest icon above its rest top.
    pub(crate) fn rise_max(&self) -> f32 {
        self.rise_factor * self.peak()
    }

    /// The pill: the icon plus the asymmetric padding.
    pub(crate) fn pill_h(&self) -> f32 {
        self.icon + self.pad_top + self.pad_bottom
    }

    /// The transparent room above the pill a magnified, risen icon grows into, plus the hover
    /// label's allowance when the label is on.
    pub(crate) fn headroom(&self) -> f32 {
        (self.peak() + self.rise_max() - (self.icon + self.pad_top) + self.tooltip).max(0.0)
    }

    /// The overlay's height: headroom, pill and bottom gap.
    pub(crate) fn window_h(&self) -> f32 {
        self.headroom() + self.pill_h() + self.bottom_gap
    }

    /// The row at rest, gaps and the separator/settings/message slots included.
    pub(crate) fn rest_content_w(&self) -> f32 {
        let (fixed, _) = self.static_extras();
        self.items as f32 * self.icon
            + self.icon
            + fixed
            + self.element_gap_count() as f32 * self.gap
    }

    /// The pill at rest.
    pub(crate) fn pill_w(&self) -> f32 {
        self.rest_content_w() + 2.0 * self.pad_x
    }

    /// The widest the row can draw: every icon (app or settings) at the expanded peak plus the
    /// whole bell. The centred row fills this plus the horizontal padding, so the pill can never
    /// outgrow it.
    pub(crate) fn max_content_w(&self) -> f32 {
        let (fixed, _) = self.static_extras();
        let excess = BELL_EXCESS_SLOTS;
        // Reserve for the message's width when a single short dynamic side replaces it, so the
        // worst-case surface never shrinks and toggling message ↔ dynamic never clips.
        let dynamic = self.dynamic();
        let dynamic_rest_w = if dynamic > 0 {
            dynamic as f32 * self.icon + dynamic.saturating_sub(1) as f32 * self.gap
        } else {
            0.0
        };
        let message_reserve = if dynamic > 0 && self.message_w > 0.0 {
            (self.message_w - dynamic_rest_w).max(0.0)
        } else {
            0.0
        };
        let magnified = self.items as f32 + 1.0;
        self.icon * self.expansion * (magnified + excess)
            + fixed
            + message_reserve
            + self.element_gap_count() as f32 * self.gap
    }

    /// The pointer row's margin on one side: the bell's whole area, `A/2 * L` (50.4 at 24 pt).
    ///
    /// The continuous map keeps the rest point under the pointer fixed and adds every icon's
    /// growth to the right of it, so the row cannot grow more than the bell's area on one side.
    /// At full bell the two borders are exactly this far from the row's rest edges, so the pill
    /// fills `pill_w + 2 * side_growth` with nothing left to clip. Unlike the rejected sampled
    /// rule there is no off-centre split to scan: the bound is the same for every pointer.
    pub(crate) fn side_growth(&self) -> f32 {
        (self.max_scale - 1.0) * 0.5 * self.radius_slots * self.pitch()
    }

    /// The overlay's width: the rest row plus the margin the active anchor can need on each
    /// side. The centred row spreads symmetrically by half the bell (`BELL_EXCESS_SLOTS`); the
    /// pointer row grows by the bell's whole area on each side. For 15 items at 24 pt the rest
    /// row is 430, the bell's area is 50.4 per side, and the pointer surface is 530.8.
    pub(crate) fn surface_w(&self) -> f32 {
        // The pointer anchor is the mode with no ambient growth (exactly 1.0); the centred row
        // always keeps AGS's 1.12. The settings icon always magnifies, so even a zero-app row has
        // one magnifying item.
        let margin = if self.expansion <= 1.0 {
            self.side_growth()
        } else {
            (self.max_content_w() - self.rest_content_w()) / 2.0
        };
        self.pill_w() + 2.0 * margin
    }

    /// One slot: the pitch between two rest icon centres.
    pub(crate) fn pitch(&self) -> f32 {
        self.icon + self.gap
    }

    /// How far the curve reaches from a rest centre, in points. The falloff itself works in
    /// slots; the tests read the reach to check where the bell rests.
    #[cfg(test)]
    pub(crate) fn reach(&self) -> f32 {
        self.radius_slots * self.pitch()
    }

    /// The rounded square of one placeholder icon.
    pub(crate) fn item_radius(&self) -> f32 {
        self.icon * ITEM_RADIUS_RATIO
    }

    /// The pill at rest, in surface points: `[x, y, w, h]`.
    pub(crate) fn pill_rect(&self) -> [f32; 4] {
        let w = self.pill_w();
        [
            (self.surface_w() - w) / 2.0,
            self.headroom(),
            w,
            self.pill_h(),
        ]
    }

    /// The auto-hide trigger strip: 6 pt high across the full surface width, flush with the
    /// bottom edge.
    pub(crate) fn trigger_rect(&self) -> [f32; 4] {
        [0.0, self.window_h() - TRIGGER_H, self.surface_w(), TRIGGER_H]
    }

    /// The rest positions of every synthetic and app element in the row.
    fn rest_layout(&self) -> RestLayout {
        let content_w = self.rest_content_w();
        let left = (self.surface_w() - content_w) / 2.0;
        let pill_top = self.headroom();
        let mut app_rects = vec![[0.0; 4]; self.items];
        let mut x = left;
        let mut first = true;
        let place = |width: f32, x: &mut f32, first: &mut bool| {
            if !*first {
                *x += self.gap;
            }
            let at = *x;
            *x += width;
            *first = false;
            at
        };
        let pinned = self.pinned.min(self.items);
        for (i, rect) in app_rects.iter_mut().enumerate().take(pinned) {
            let at = place(self.icon, &mut x, &mut first);
            *rect = [at, pill_top + self.pad_top, self.icon, self.icon];
            let _ = i;
        }
        let sep_x = place(self.separator_w(), &mut x, &mut first);
        let separator = [
            sep_x,
            pill_top,
            self.separator_w(),
            self.pill_h(),
        ];
        let settings_x = place(self.icon, &mut x, &mut first);
        let settings = [
            settings_x,
            pill_top + self.pad_top,
            self.icon,
            self.icon,
        ];
        for rect in app_rects.iter_mut().skip(pinned) {
            let at = place(self.icon, &mut x, &mut first);
            *rect = [at, pill_top + self.pad_top, self.icon, self.icon];
        }
        let message = self.shows_message().then(|| {
            let at = place(self.message_w, &mut x, &mut first);
            [at, pill_top, self.message_w, self.pill_h()]
        });
        RestLayout {
            app_rects,
            separator,
            settings,
            message,
            content_left: left,
            content_right: left + content_w,
        }
    }

    /// The rest separator slot in surface points.
    #[cfg(test)]
    pub(crate) fn rest_separator_rect(&self) -> [f32; 4] {
        self.rest_layout().separator
    }

    /// The rest settings-icon slot in surface points.
    pub(crate) fn rest_settings_rect(&self) -> [f32; 4] {
        self.rest_layout().settings
    }

    /// The rest message slot, when the message is shown.
    #[cfg(test)]
    pub(crate) fn rest_message_rect(&self) -> Option<[f32; 4]> {
        self.rest_layout().message
    }

    /// The rest squares, left to right, in surface points. The separator and settings slots are
    /// not app slots, so these indices remain the app order (pinned first, then running apps).
    pub(crate) fn item_rects(&self) -> Vec<[f32; 4]> {
        self.rest_layout().app_rects
    }

    /// The rest centre of icon `i`, in surface points.
    pub(crate) fn item_center(&self, i: usize) -> f32 {
        let r = self.item_rects()[i];
        r[0] + r[2] / 2.0
    }

    /// The AGS cosine falloff (before expansion) around one rest centre.
    fn bell_at_center(&self, pointer: f32, center: f32) -> f32 {
        let d = (pointer - center).abs() / self.pitch();
        if d >= self.radius_slots {
            return 1.0;
        }
        let amp = self.max_scale - 1.0;
        1.0 + amp * 0.5 * (1.0 + (PI * d / self.radius_slots).cos())
    }

    /// The AGS cosine falloff (before expansion), measured from the icon's rest centre:
    /// `1` at and beyond the radius, `max_scale` under the pointer.
    pub(crate) fn bell_at(&self, pointer: f32, i: usize) -> f32 {
        self.bell_at_center(pointer, self.item_center(i))
    }

    /// One bell value per icon; `None` (the pointer away) rests them all at 1.
    pub(crate) fn bell(&self, pointer: Option<f32>) -> Vec<f32> {
        match pointer {
            None => vec![1.0; self.items],
            Some(x) => (0..self.items).map(|i| self.bell_at(x, i)).collect(),
        }
    }

    /// The settings icon's bell value at the pointer, before expansion.
    pub(crate) fn settings_bell_at(&self, pointer: f32) -> f32 {
        let r = self.rest_settings_rect();
        self.bell_at_center(pointer, r[0] + r[2] / 2.0)
    }

    /// The settings icon's bell value; `None` rests it at 1.
    pub(crate) fn settings_bell(&self, pointer: Option<f32>) -> f32 {
        match pointer {
            None => 1.0,
            Some(x) => self.settings_bell_at(x),
        }
    }

    /// The bell's scale at a displacement `x` from the pointer, with the global gain `g`:
    /// `1` outside the falloff and `1 + g * (max_scale - 1) / 2 * (1 + cos(pi x / L))` inside.
    /// This is the derivative of [`Self::warp`]; at `g = 1` it is the AGS curve. Production
    /// draws only through the integral, so this exists for the tests that differentiate it.
    #[cfg(test)]
    pub(crate) fn curve_at(&self, x: f32, gain: f32) -> f32 {
        let l = self.radius_slots * self.pitch();
        if x.abs() >= l {
            return 1.0;
        }
        let amp = (self.max_scale - 1.0) * gain;
        1.0 + amp * 0.5 * (1.0 + (PI * x / l).cos())
    }

    /// The closed-form integral of the curve above from 0 to `x`: where the rest displacement
    /// `x` from the pointer is drawn. `X(u) = p + warp(u - p)` keeps `u = p` fixed, and its
    /// slope `curve_at(u - p)` is at least 1, so the map is strictly increasing and never
    /// overlaps.
    ///
    /// Inside the falloff the integral is `x + g*A/2 * (x + (L/pi) sin(pi x / L))`; beyond it the
    /// cosine contributes its mean `L`, so the branch is `x + sign(x) * g*A/2 * L`, which joins
    /// the cosine with the same value and slope at `x = +/- L`.
    pub(crate) fn warp(&self, x: f32, gain: f32) -> f32 {
        let l = self.radius_slots * self.pitch();
        let half = (self.max_scale - 1.0) * gain * 0.5;
        if x.abs() <= l {
            x + half * (x + (l / PI) * (PI * x / l).sin())
        } else {
            x + half * l * x.signum()
        }
    }

    /// The AGS rise of an icon drawn at `total` scale (bell times expansion).
    pub(crate) fn rise(&self, total: f32) -> f32 {
        self.rise_for(total, self.expansion)
    }

    /// [`Self::rise`] with an explicit ambient expansion. The pointer row's mapped widths have
    /// no ambient growth, so it passes `1.0`, whatever `expansion` the geometry was built with.
    fn rise_for(&self, total: f32, expansion: f32) -> f32 {
        let denom = expansion * (self.max_scale - 1.0);
        if denom <= 0.0 {
            return 0.0;
        }
        let t = ((total - expansion) / denom).clamp(0.0, 1.0);
        self.rise_factor * self.icon * total * t.powf(self.rise_curve)
    }

    /// The settled layout for `pointer` with the row centred: what each icon draws (bell,
    /// expansion, slide and rise), where the pill draws, and the band that takes input. A pure
    /// function of the pointer's x; [`Self::pose_with`] adds the anchor choice.
    pub(crate) fn pose(&self, pointer: Option<f32>, mode: Magnify) -> Pose {
        self.pose_with(pointer, mode, Anchor::Center)
    }

    /// The settled layout for `pointer` with `anchor`. [`Anchor::Center`] centres the row on the
    /// surface (the step-2 behaviour). [`Anchor::Pointer`] keeps the rest point under the pointer
    /// fixed through the continuous map. `pointer` and the rest row are in surface points.
    pub(crate) fn pose_with(&self, pointer: Option<f32>, mode: Magnify, anchor: Anchor) -> Pose {
        self.pose_gain(pointer, mode, anchor, 1.0)
    }

    /// [`Self::pose_with`] with the pointer row's global gain: `0` draws the rest row, `1` the
    /// settled bell. Only the map's amplitude scales with `gain`; the pointer itself does not.
    pub(crate) fn pose_gain(
        &self,
        pointer: Option<f32>,
        mode: Magnify,
        anchor: Anchor,
        gain: f32,
    ) -> Pose {
        if mode == Magnify::Full
            && anchor == Anchor::Pointer
            && let Some(x) = pointer
        {
            return self.warped(x, gain);
        }

        let expansion = if pointer.is_some() {
            self.expansion
        } else {
            1.0
        };
        let bell = self.bell(pointer);
        let settings_bell = self.settings_bell(pointer);
        let total: Vec<f32> = bell.iter().map(|b| b * expansion).collect();
        let settings_total = settings_bell * expansion;
        let rest_items = self.item_rects();
        let rest_settings = self.rest_settings_rect();
        let rest_pill = self.pill_rect();
        let rises: Vec<f32> = total.iter().map(|t| self.rise(*t)).collect();
        let settings_rise = self.rise(settings_total);
        let settings_width = self.icon * settings_total;

        match mode {
            Magnify::Full => {
                let widths: Vec<f32> = total.iter().map(|t| self.icon * t).collect();
                let (pill, slots, offsets, separator, settings_offset, settings, message) =
                    self.centred_row(
                        &widths,
                        settings_width,
                        &rest_items,
                        rest_settings,
                        &rises,
                        settings_rise,
                    );
                let band = self.band(pill, &rest_items, &widths, &slots, &rises, settings);
                Pose {
                    bell,
                    expansion,
                    total,
                    offsets,
                    pill,
                    band,
                    slots,
                    rises,
                    separator,
                    settings_bell,
                    settings_offset,
                    settings,
                    message,
                }
            }
            Magnify::InPlace => {
                let widths: Vec<f32> = total.iter().map(|t| self.icon * t).collect();
                let slots: Vec<[f32; 2]> = rest_items
                    .iter()
                    .zip(&widths)
                    .map(|(r, w)| [r[0] + r[2] / 2.0, *w])
                    .collect();
                let offsets: Vec<[f32; 2]> = (0..self.items).map(|i| [0.0, -rises[i]]).collect();
                let rest = self.rest_layout();
                let settings_center = rest_settings[0] + rest_settings[2] / 2.0;
                let settings_bottom = rest_settings[1] + rest_settings[3] - settings_rise;
                let settings = [
                    settings_center - settings_width / 2.0,
                    settings_bottom - settings_width,
                    settings_width,
                    settings_width,
                ];
                let settings_offset = [0.0, -settings_rise];
                let band = self.band(
                    rest_pill,
                    &rest_items,
                    &widths,
                    &slots,
                    &rises,
                    settings,
                );
                Pose {
                    bell,
                    expansion,
                    total,
                    offsets,
                    pill: rest_pill,
                    band,
                    slots,
                    rises,
                    separator: rest.separator,
                    settings_bell,
                    settings_offset,
                    settings,
                    message: rest.message,
                }
            }
        }
    }

    /// The centred row: the pill widens symmetrically around the surface's centre, so the app
    /// and settings slots spread together while the separator and message stay in the same flow.
    #[allow(clippy::type_complexity)]
    fn centred_row(
        &self,
        widths: &[f32],
        settings_width: f32,
        rest_items: &[[f32; 4]],
        rest_settings: [f32; 4],
        rises: &[f32],
        settings_rise: f32,
    ) -> (
        [f32; 4],
        Vec<[f32; 2]>,
        Vec<[f32; 2]>,
        [f32; 4],
        [f32; 2],
        [f32; 4],
        Option<[f32; 4]>,
    ) {
        let (fixed, _) = self.static_extras();
        let content: f32 = widths.iter().sum::<f32>()
            + settings_width
            + fixed
            + self.element_gap_count() as f32 * self.gap;
        let start = (self.surface_w() - content) / 2.0;
        let top = self.headroom();
        let mut x = start;
        let mut first = true;
        let place = |width: f32, x: &mut f32, first: &mut bool| {
            if !*first {
                *x += self.gap;
            }
            let at = *x;
            *x += width;
            *first = false;
            at
        };
        let mut slots = Vec::with_capacity(self.items);
        let mut offsets = Vec::with_capacity(self.items);
        let pinned = self.pinned.min(self.items);
        for i in 0..pinned {
            let width = widths[i];
            let at = place(width, &mut x, &mut first);
            let center = at + width / 2.0;
            slots.push([center, width]);
            let rest_center = rest_items[i][0] + rest_items[i][2] / 2.0;
            offsets.push([center - rest_center, -rises[i]]);
        }
        let sep_x = place(self.separator_w(), &mut x, &mut first);
        let separator = [sep_x, top, self.separator_w(), self.pill_h()];
        let settings_x = place(settings_width, &mut x, &mut first);
        let settings_center = settings_x + settings_width / 2.0;
        let rest_center = rest_settings[0] + rest_settings[2] / 2.0;
        let settings_offset = [settings_center - rest_center, -settings_rise];
        let settings_bottom = rest_settings[1] + rest_settings[3] - settings_rise;
        let settings = [
            settings_x,
            settings_bottom - settings_width,
            settings_width,
            settings_width,
        ];
        for i in pinned..self.items {
            let width = widths[i];
            let at = place(width, &mut x, &mut first);
            let center = at + width / 2.0;
            slots.push([center, width]);
            let rest_center = rest_items[i][0] + rest_items[i][2] / 2.0;
            offsets.push([center - rest_center, -rises[i]]);
        }
        let message = self.shows_message().then(|| {
            let at = place(self.message_w, &mut x, &mut first);
            [at, top, self.message_w, self.pill_h()]
        });
        let content_w = x - start;
        let pill_w = content_w + 2.0 * self.pad_x;
        let pill = [
            (self.surface_w() - pill_w) / 2.0,
            top,
            pill_w,
            self.pill_h(),
        ];
        (
            pill,
            slots,
            offsets,
            separator,
            settings_offset,
            settings,
            message,
        )
    }

    /// The mapped pointer row: every rest coordinate `u` draws at `p + warp(u - p)`, so `p`
    /// itself stays put. An app's slot is the post-image of its rest interval; the separator,
    /// message and pill borders are mapped through the same continuous function, so nothing
    /// overlaps or clips as the row spreads.
    fn warped(&self, p: f32, gain: f32) -> Pose {
        let rest = self.rest_layout();
        let rest_pill = self.pill_rect();
        let rest_items = &rest.app_rects;
        let x = |u: f32| p + self.warp(u - p, gain);

        let mut scales = Vec::with_capacity(self.items);
        let mut widths = Vec::with_capacity(self.items);
        let mut slots = Vec::with_capacity(self.items);
        let mut offsets = Vec::with_capacity(self.items);
        let mut rises = Vec::with_capacity(self.items);
        for rest_rect in rest_items {
            let left = x(rest_rect[0]);
            let right = x(rest_rect[0] + self.icon);
            let width = (right - left).max(0.0);
            let centre = (left + right) / 2.0;
            let scale = width / self.icon;
            let rise = self.rise_for(scale, 1.0);
            scales.push(scale);
            widths.push(width);
            slots.push([centre, width]);
            offsets.push([
                centre - (rest_rect[0] + rest_rect[2] / 2.0),
                -rise,
            ]);
            rises.push(rise);
        }
        let sep_left = x(rest.separator[0]);
        let sep_right = x(rest.separator[0] + rest.separator[2]);
        let separator = [
            sep_left,
            rest_pill[1],
            (sep_right - sep_left).max(0.0),
            rest_pill[3],
        ];
        let settings_left = x(rest.settings[0]);
        let settings_right = x(rest.settings[0] + rest.settings[2]);
        let settings_width = (settings_right - settings_left).max(0.0);
        let settings_bell = if self.icon > 0.0 {
            settings_width / self.icon
        } else {
            1.0
        };
        let settings_rise = self.rise_for(settings_bell, 1.0);
        let settings_center = (settings_left + settings_right) / 2.0;
        let settings_offset = [
            settings_center - (rest.settings[0] + rest.settings[2] / 2.0),
            -settings_rise,
        ];
        let settings_bottom = rest.settings[1] + rest.settings[3] - settings_rise;
        let settings = [
            settings_left,
            settings_bottom - settings_width,
            settings_width,
            settings_width,
        ];
        let message = rest.message.map(|message| {
            let left = x(message[0]);
            let right = x(message[0] + message[2]);
            [left, rest_pill[1], (right - left).max(0.0), rest_pill[3]]
        });
        let left = x(rest.content_left) - self.pad_x;
        let right = x(rest.content_right) + self.pad_x;
        let pill = [left, rest_pill[1], right - left, rest_pill[3]];
        let band = self.band(pill, rest_items, &widths, &slots, &rises, settings);
        let total = scales.clone();
        Pose {
            bell: scales,
            expansion: 1.0,
            total,
            offsets,
            pill,
            band,
            slots,
            rises,
            separator,
            settings_bell,
            settings_offset,
            settings,
            message,
        }
    }

    /// The rest item whose slot contains `x` and the fraction of it left of `x`. A slot is one
    /// pitch (icon plus gap); inside the gap `f` clamps to 1. This split belonged to the rejected
    /// sampled rule; the continuous map does not read it, and it stays for the comparison test.
    #[cfg(test)]
    pub(crate) fn anchor_at(&self, x: f32) -> (usize, f32) {
        let first = self.pill_rect()[0] + self.pad_x;
        let u = (x - first) / self.pitch();
        let last = self.items - 1;
        let k = if u <= 0.0 {
            0
        } else if u >= last as f32 {
            last
        } else {
            u.floor() as usize
        };
        let icon_left = first + k as f32 * self.pitch();
        let f = ((x - icon_left) / self.icon).clamp(0.0, 1.0);
        (k, f)
    }

    /// The input band: the union of the rest pill, the drawn pill and every drawn icon, rise
    /// included, so the pointer can rest on a magnified icon above the pill without leaving the
    /// dock and collapsing the curve. At rest it is exactly the pill.
    ///
    /// The rest pill is part of the union because the continuous map slides the drawn pill with
    /// the pointer: a pointer that enters on the 7 pt padding at either end would otherwise fall
    /// outside the band as the near border moves away, and the row would collapse under it. The
    /// rest pill is invisible and always inside the surface; the centred row's widening pill
    /// already contains it, so this changes nothing there.
    #[allow(clippy::too_many_arguments)]
    fn band(
        &self,
        pill: [f32; 4],
        items: &[[f32; 4]],
        widths: &[f32],
        slots: &[[f32; 2]],
        rises: &[f32],
        settings: [f32; 4],
    ) -> [f32; 4] {
        let rest = self.pill_rect();
        let mut left = pill[0].min(rest[0]);
        let mut right = (pill[0] + pill[2]).max(rest[0] + rest[2]);
        let bottom = pill[1] + pill[3];
        let mut top = pill[1];
        for (i, rect) in items.iter().enumerate() {
            let bottom_i = rect[1] + rect[3] - rises[i];
            left = left.min(slots[i][0] - widths[i] / 2.0);
            right = right.max(slots[i][0] + widths[i] / 2.0);
            top = top.min(bottom_i - widths[i]);
        }
        // The settings icon magnifies like the app icons, so a raised settings icon keeps the
        // input band alive above the pill too.
        left = left.min(settings[0]);
        right = right.max(settings[0] + settings[2]);
        top = top.min(settings[1]);
        [left, top, right - left, bottom - top]
    }
}

/// A settled magnification state: the drawn geometry, not the animated values.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pose {
    /// The scale each icon draws at before expansion: the pointwise cosine in the centred row,
    /// the interval average of the mapped row. The view reads it as the square's scale.
    pub(crate) bell: Vec<f32>,
    /// The all-icons expansion: 1 at rest, 1.12 with the pointer inside.
    pub(crate) expansion: f32,
    /// `bell[i] * expansion`, the scale each icon draws at.
    pub(crate) total: Vec<f32>,
    pub(crate) offsets: Vec<[f32; 2]>,
    pub(crate) pill: [f32; 4],
    pub(crate) band: [f32; 4],
    /// The target `[centre, width]` of each icon, used to map a press to the icon it lands on.
    pub(crate) slots: Vec<[f32; 2]>,
    /// The rise of each icon, in points.
    pub(crate) rises: Vec<f32>,
    /// The synthetic separator slot in surface points.
    pub(crate) separator: [f32; 4],
    /// The settings icon's bell value before expansion.
    pub(crate) settings_bell: f32,
    /// The settings icon's drawn offset from its rest rect (`[slide_x, -rise]`).
    pub(crate) settings_offset: [f32; 2],
    /// The settings icon's drawn square in surface points (for press hit testing and tests).
    pub(crate) settings: [f32; 4],
    /// The message slot when no dynamic app is running and the label is non-empty.
    pub(crate) message: Option<[f32; 4]>,
}

/// The rest positions of the whole row, including the synthetic separator, settings and message.
struct RestLayout {
    app_rects: Vec<[f32; 4]>,
    separator: [f32; 4],
    settings: [f32; 4],
    message: Option<[f32; 4]>,
    content_left: f32,
    content_right: f32,
}

impl Default for Geometry {
    fn default() -> Self {
        Self::from_icon_size(ICON_DEFAULT, EXPANSION)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Floats compared as the geometry stores them.
    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    #[test]
    fn the_tooltip_only_grows_the_surface_upward() {
        let plain = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
        let label = plain.with_tooltip(true);
        assert!(
            close(label.window_h() - plain.window_h(), 36.0),
            "+36 headroom"
        );
        assert!(
            close(label.pill_rect()[1] - plain.pill_rect()[1], 36.0),
            "the pill rises"
        );
        assert!(
            close(label.pill_rect()[3], plain.pill_rect()[3]),
            "same pill height"
        );
        assert!(close(label.pill_rect()[0], plain.pill_rect()[0]), "same x");
        assert!(close(label.surface_w(), plain.surface_w()), "no wider");
    }
}
