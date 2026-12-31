//! The sidebar's Lucide-referenced glyphs, drawn as Rune strokes on the 24×24 grid.

use rune::{Color, El, LineCap, Shape, canvas};

/// The icon slot beside a sidebar label, in points.
pub(crate) const SLOT: f32 = 14.0;
/// Lucide's authored grid.
const GRID: f32 = 24.0;
/// Lucide's 2 pt stroke on the grid, in the slot's points.
const STROKE: f32 = 2.0 * SLOT / GRID;

/// The sidebar glyphs: bar, dock, Bluetooth, effects and lens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SidebarIcon {
    Bar,
    Dock,
    Bluetooth,
    Effects,
    Lens,
}

// Lucide `panel-top-dashed` and `dock` path data; the `<rect>` elements are written as their
// equivalent rounded-rect paths on the same grid.
const BAR_FRAME: &str = "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z";
const BAR_DASH_A: &str = "M9 9h1";
const BAR_DASH_B: &str = "M14 9h1";
const BAR_DASH_LEFT: &str = "M3 9h2";
const BAR_DASH_RIGHT: &str = "M19 9h2";
const DOCK_FRAME: &str = "M4 4h16a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2Z";
const DOCK_TOP: &str = "M2 8h20";
const DOCK_BOTTOM: &str = "M6 16h12";
/// Lucide Bluetooth rune: one open polyline on the 24 grid.
const BLUETOOTH_GLYPH: [[f32; 2]; 6] = [
    [7.0, 7.0],
    [17.0, 17.0],
    [12.0, 22.0],
    [12.0, 2.0],
    [17.0, 7.0],
    [7.0, 17.0],
];
const EFFECTS_SPARK: &str = "M12 3l1.8 5.2L19 10l-5.2 1.8L12 17l-1.8-5.2L5 10l5.2-1.8Z";
const EFFECTS_PLUS_V: &str = "M19 3v4";
const EFFECTS_PLUS_H: &str = "M21 5h-4";
const LENS_RING: &str = "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0Z";
const LENS_ARC: &str = "M6 12a6 6 0 0 1 6-6";
const LENS_GLINT: &str = "M15.725 7.296h.01";
const CHECKBOX_SLOT: f32 = 16.0;
const CHECKBOX_STROKE: f32 = 2.0 * CHECKBOX_SLOT / GRID;
const CHECKBOX_UNCHECKED: &str =
    "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2Z";
const CHECKBOX_CHECKED: &str = "M20 6 9 17l-5-5";
const RADIO_UNCHECKED: &str = "M2 12a10 10 0 1 0 20 0a10 10 0 1 0-20 0Z";
const CHEVRON_SLOT: f32 = 14.0;
const CHEVRON_STROKE: f32 = 2.0 * CHEVRON_SLOT / GRID;
const CHEVRON_DOWN: &str = "m6 9 6 6 6-6";
const CHEVRON_UP: &str = "m18 15-6-6-6 6";
const CLOSE_SLOT: f32 = 18.0;
const CLOSE_STROKE: f32 = 2.0 * CLOSE_SLOT / GRID;
const CLOSE_A: &str = "M18 6 6 18";
const CLOSE_B: &str = "M6 6 18 18";

impl SidebarIcon {
    /// The glyph's strokes in `color`, scaled from the 24 grid to [`SLOT`] points.
    pub(crate) fn shape(self, color: Color) -> Shape {
        match self {
            SidebarIcon::Bar => Shape::new()
                .stroke_svg(BAR_FRAME, STROKE, LineCap::Round, color)
                .stroke_svg(BAR_DASH_A, STROKE, LineCap::Round, color)
                .stroke_svg(BAR_DASH_B, STROKE, LineCap::Round, color)
                .stroke_svg(BAR_DASH_LEFT, STROKE, LineCap::Round, color)
                .stroke_svg(BAR_DASH_RIGHT, STROKE, LineCap::Round, color),
            SidebarIcon::Dock => Shape::new()
                .stroke_svg(DOCK_FRAME, STROKE, LineCap::Round, color)
                .stroke_svg(DOCK_TOP, STROKE, LineCap::Round, color)
                .stroke_svg(DOCK_BOTTOM, STROKE, LineCap::Round, color),
            SidebarIcon::Bluetooth => Shape::new().stroke_with(
                BLUETOOTH_GLYPH.to_vec(),
                false,
                STROKE,
                LineCap::Round,
                color,
            ),
            SidebarIcon::Effects => Shape::new()
                .stroke_svg(EFFECTS_SPARK, STROKE, LineCap::Round, color)
                .stroke_svg(EFFECTS_PLUS_V, STROKE, LineCap::Round, color)
                .stroke_svg(EFFECTS_PLUS_H, STROKE, LineCap::Round, color),
            SidebarIcon::Lens => Shape::new()
                .stroke_svg(LENS_RING, STROKE, LineCap::Round, color)
                .stroke_svg(LENS_ARC, STROKE, LineCap::Round, color)
                .stroke_svg(LENS_GLINT, STROKE, LineCap::Round, color),
        }
        .view_box(GRID, GRID)
    }
}

/// The glyph in a [`SLOT`]-sized canvas, painted in `color`.
pub(crate) fn view(icon: SidebarIcon, color: Color) -> El {
    canvas(icon.shape(color)).size(SLOT, SLOT)
}

/// The monitor checkbox: Lucide's `square` when unchecked, `check` when checked, on a 16 pt slot.
pub(crate) fn checkbox(checked: bool, color: Color) -> El {
    let path = if checked {
        CHECKBOX_CHECKED
    } else {
        CHECKBOX_UNCHECKED
    };
    glyph(path, CHECKBOX_SLOT, CHECKBOX_STROKE, color)
}

/// The radio choice: Lucide's `circle` when unchecked, `check` when checked, on a 16 pt slot.
pub(crate) fn radio(checked: bool, color: Color) -> El {
    let path = if checked {
        CHECKBOX_CHECKED
    } else {
        RADIO_UNCHECKED
    };
    glyph(path, CHECKBOX_SLOT, CHECKBOX_STROKE, color)
}

/// The combobox chevron: Lucide's `chevron-down`, or `chevron-up` while the list is open.
pub(crate) fn chevron(open: bool, color: Color) -> El {
    let path = if open { CHEVRON_UP } else { CHEVRON_DOWN };
    glyph(path, CHEVRON_SLOT, CHEVRON_STROKE, color)
}

/// The close button's Lucide `x`, drawn in an 18 pt slot.
pub(crate) fn close(color: Color) -> El {
    let shape = Shape::new()
        .stroke_svg(CLOSE_A, CLOSE_STROKE, LineCap::Round, color)
        .stroke_svg(CLOSE_B, CLOSE_STROKE, LineCap::Round, color)
        .view_box(GRID, GRID);
    canvas(shape).size(CLOSE_SLOT, CLOSE_SLOT)
}

fn glyph(path: &str, slot: f32, stroke: f32, color: Color) -> El {
    let shape = Shape::new()
        .stroke_svg(path, stroke, LineCap::Round, color)
        .view_box(GRID, GRID);
    canvas(shape).size(slot, slot)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_icons_draw_something() {
        for icon in [
            SidebarIcon::Bar,
            SidebarIcon::Dock,
            SidebarIcon::Bluetooth,
            SidebarIcon::Effects,
            SidebarIcon::Lens,
        ] {
            assert!(!icon.shape(Color::WHITE).is_empty(), "{icon:?} drew nothing");
        }
    }

    #[test]
    fn all_checkbox_and_radio_states_draw_something() {
        for path in [CHECKBOX_UNCHECKED, CHECKBOX_CHECKED, RADIO_UNCHECKED, CLOSE_A, CLOSE_B] {
            let shape = Shape::new()
                .stroke_svg(path, CHECKBOX_STROKE, LineCap::Round, Color::WHITE)
                .view_box(GRID, GRID);
            assert!(!shape.is_empty(), "path {path:?} drew nothing");
        }
    }

    #[test]
    fn both_chevron_states_draw_something() {
        for path in [CHEVRON_DOWN, CHEVRON_UP] {
            let shape = Shape::new()
                .stroke_svg(path, CHEVRON_STROKE, LineCap::Round, Color::WHITE)
                .view_box(GRID, GRID);
            assert!(!shape.is_empty(), "path {path:?} drew nothing");
        }
        let _ = chevron(false, Color::WHITE);
        let _ = chevron(true, Color::WHITE);
    }
}
