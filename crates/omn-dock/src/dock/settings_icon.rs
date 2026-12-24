//! The dock's settings button glyph: Lucide's `cog`, drawn as Rune strokes on its 24×24 grid.

use rune::{Color, El, LineCap, Shape, canvas};

/// Lucide's authored grid.
const GRID: f32 = 24.0;
/// Lucide's 1.75 pt stroke on the grid, scaled to the dock icon.
const STROKE: f32 = 1.75;
/// The glyph occupies 75 % of the tile, leaving air against its translucent background.
const GLYPH_RATIO: f32 = 0.75;

// Lucide `cog` path data; the two `<circle>` elements are written as their equivalent closed
// arc paths on the same grid.
const PATHS: [&str; 14] = [
    "M11 10.27L7 3.34",
    "M11 13.73l-4 6.93",
    "M12 22v-2",
    "M12 2v2",
    "M14 12h8",
    "M17 20.66l-1-1.73",
    "M17 3.34l-1 1.73",
    "M2 12h2",
    "M20.66 17l-1.73-1",
    "M20.66 7l-1.73 1",
    "M3.34 17l1.73-1",
    "M3.34 7l1.73 1",
    "M10 12a2 2 0 1 0 4 0a2 2 0 1 0-4 0Z",
    "M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0Z",
];

/// The cog strokes in `color`, scaled from Lucide's 24 grid to `size` points.
pub(crate) fn shape(size: f32, color: Color) -> Shape {
    let stroke = STROKE * size / GRID;
    PATHS
        .iter()
        .fold(Shape::new(), |shape, path| {
            shape.stroke_svg(path, stroke, LineCap::Round, color)
        })
        .view_box(GRID, GRID)
}

/// The glyph in a canvas 75 % of `size`, centred in its tile by the view, painted in `color`.
pub(crate) fn view(size: f32, color: Color) -> El {
    let glyph = size * GLYPH_RATIO;
    canvas(shape(glyph, color)).size(glyph, glyph)
}

#[cfg(test)]
mod tests {
    use rune::Color;
    use rune::shape::Op;

    use super::*;

    #[test]
    fn the_cog_draws_its_fourteen_lucide_strokes() {
        let shape = shape(24.0, Color::WHITE);
        assert!(!shape.is_empty(), "the cog shape draws something");
        let strokes = shape
            .ops
            .iter()
            .filter(|op| matches!(op, Op::Stroke { .. }))
            .count();
        assert_eq!(strokes, 14, "twelve rays plus two rings");
    }

    #[test]
    fn the_view_builds_for_every_dock_icon_size() {
        for size in [16.0f32, 24.0, 48.0, 96.0] {
            let _ = view(size, Color::WHITE);
        }
    }
}
