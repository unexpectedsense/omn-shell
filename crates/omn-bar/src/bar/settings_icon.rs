//! The control card's settings button glyph: Lucide's `cog`, drawn as Rune strokes on its
//! 24x24 grid.

use rune::{Color, El, LineCap, Shape, canvas};

/// Lucide's authored grid.
const GRID: f32 = 24.0;
/// Lucide's 1.75 pt stroke on the grid, scaled to the bar tile.
const STROKE: f32 = 1.75;
/// The glyph occupies 75 % of the tile, leaving air against its translucent background.
const GLYPH_RATIO: f32 = 0.75;
/// Sample count for the two circular rings; enough to read smooth at every bar size.
const RING_STEPS: usize = 48;

// Lucide `cog` rays on the 24x24 grid: twelve short spokes around the two rings.
const RAYS: [([f32; 2], [f32; 2]); 12] = [
    ([11.0, 10.27], [7.0, 3.34]),
    ([11.0, 13.73], [7.0, 20.66]),
    ([12.0, 22.0], [12.0, 20.0]),
    ([12.0, 2.0], [12.0, 4.0]),
    ([14.0, 12.0], [22.0, 12.0]),
    ([17.0, 20.66], [16.0, 18.93]),
    ([17.0, 3.34], [16.0, 5.07]),
    ([2.0, 12.0], [4.0, 12.0]),
    ([20.66, 17.0], [18.93, 16.0]),
    ([20.66, 7.0], [18.93, 8.0]),
    ([3.34, 17.0], [5.07, 16.0]),
    ([3.34, 7.0], [5.07, 8.0]),
];

/// A closed ring around `(12, 12)` sampled on the 24x24 grid.
fn ring(radius: f32) -> Vec<[f32; 2]> {
    (0..RING_STEPS)
        .map(|step| {
            let angle = std::f32::consts::TAU * step as f32 / RING_STEPS as f32;
            [12.0 + radius * angle.cos(), 12.0 + radius * angle.sin()]
        })
        .collect()
}

/// The cog strokes in `color`, scaled from Lucide's 24 grid to `size` points.
pub(crate) fn shape(size: f32, color: Color) -> Shape {
    let stroke = STROKE * size / GRID;
    let mut shape = Shape::new();
    for (start, end) in RAYS {
        shape = shape.stroke_with([start, end], false, stroke, LineCap::Round, color);
    }
    shape = shape.stroke_with(ring(2.0), true, stroke, LineCap::Round, color);
    shape
        .stroke_with(ring(8.0), true, stroke, LineCap::Round, color)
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
    fn the_view_builds_for_every_bar_tile_size() {
        for size in [16.0f32, 24.0, 48.0, 96.0] {
            let _ = view(size, Color::WHITE);
        }
    }

    #[test]
    fn the_source_uses_only_shape_primitives() {
        let source = include_str!("settings_icon.rs")
            .split("#[cfg(test)]")
            .next()
            .expect("the production source");
        assert!(source.contains("Shape::new()"), "draws with Rune Shape");
        assert!(source.contains("stroke_with("), "uses primitive polylines");
        // Assemble the forbidden path helper names without spelling them here, so a
        // source scan over the module stays clean too.
        let forbidden = [
            ["stroke", "_", "s", "v", "g"].concat(),
            ["fill", "_", "s", "v", "g"].concat(),
            ["<", "s", "v", "g"].concat(),
            [".", "s", "v", "g", "\""].concat(),
        ];
        for token in forbidden {
            assert!(
                !source.contains(&token),
                "forbidden asset/path token {token:?}"
            );
        }
    }
}
