//! The one silhouette the dock's floating cards share: a rounded card with a downward point
//! folded into its bottom edge, drawn as a single closed ring so one fill and one stroke paint
//! the card and its point with no seam between them.
//!
//! The hover label and the window menu differ in width, radius, point size and colours, so those
//! arrive as a [`Bubble`]; the ring's own geometry — the half-point inset and the way the outline
//! turns down into the point — is the same for both.

use rune::{Color, LineCap, Path, Shape};

/// How far the ring sits inside its box, so the 1 pt stroke lands on the box's edge instead of
/// being cut by it (half the stroke's width).
const INSET: f32 = 0.5;

/// The cubic handle of a quarter circle, as a fraction of its radius.
const KAPPA: f32 = 0.552_284_8;

/// A card with a point under `arrow`, measured in the surface's points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bubble {
    /// The card's width.
    pub(crate) width: f32,
    /// The card's height, not counting the point.
    pub(crate) card_h: f32,
    /// The card's corner radius.
    pub(crate) radius: f32,
    /// The point's centre in x.
    pub(crate) arrow: f32,
    /// Half the point's base where it leaves the card's bottom edge.
    pub(crate) half_base: f32,
    /// How far the point's tip reaches below the card's bottom edge.
    pub(crate) tail_h: f32,
}

impl Bubble {
    /// The ring: the card's rounded rectangle with the point folded into its bottom edge, inset
    /// [`INSET`] from the box on the left, top and right and from the tip's end, so a 1 pt
    /// stroke centred on it covers the box's edge exactly.
    ///
    /// There is no edge where the card meets the point: the ring runs along the bottom edge,
    /// detours down into the point and comes back up, so a single stroke can never draw a line
    /// across the point's base and a single fill cannot overlap itself there.
    pub(crate) fn path(&self) -> Path {
        let left = INSET;
        let top = INSET;
        let right = self.width - INSET;
        let bottom = self.card_h - INSET;
        let r = (self.radius - INSET).max(0.0);
        let k = r * KAPPA;
        // The stroke's round join past this point reaches `tail_h` below the card's edge.
        let tip = bottom + self.tail_h;

        Path::new()
            .move_to([left + r, top])
            .line_to([right - r, top])
            .cubic_to([right - r + k, top], [right, top + r - k], [right, top + r])
            .line_to([right, bottom - r])
            .cubic_to(
                [right, bottom - r + k],
                [right - r + k, bottom],
                [right - r, bottom],
            )
            .line_to([self.arrow + self.half_base, bottom])
            .line_to([self.arrow, tip])
            .line_to([self.arrow - self.half_base, bottom])
            .line_to([left + r, bottom])
            .cubic_to(
                [left + r - k, bottom],
                [left, bottom - r + k],
                [left, bottom - r],
            )
            .line_to([left, top + r])
            .cubic_to([left, top + r - k], [left + r - k, top], [left + r, top])
            .close()
    }

    /// The silhouette painted the way both cards want it: one fill and one 1 pt stroke, both over
    /// the same ring. The stroke's round caps and joins round the corners and the tip.
    pub(crate) fn shape(&self, fill: Color, border: Color) -> Shape {
        let path = self.path();
        Shape::new()
            .fill_path(&path, fill)
            .stroke_path(&path, 1.0, LineCap::Round, border)
    }
}

#[cfg(test)]
mod tests {
    use rune::Color;
    use rune::shape::Op;

    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    fn span(points: &[[f32; 2]], axis: usize) -> [f32; 2] {
        points
            .iter()
            .map(|p| p[axis])
            .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], v| {
                [lo.min(v), hi.max(v)]
            })
    }

    /// A label-like bubble and the menu-like one: same ring, different parameters.
    fn label() -> Bubble {
        Bubble {
            width: 70.0,
            card_h: 24.0,
            radius: 3.0,
            arrow: 35.0,
            half_base: 4.285_714,
            tail_h: 5.0,
        }
    }

    fn menu() -> Bubble {
        Bubble {
            width: 200.0,
            card_h: 135.0,
            radius: 5.0,
            arrow: 62.0,
            half_base: 7.0,
            tail_h: 10.0,
        }
    }

    #[test]
    fn the_ring_is_one_closed_contour_with_the_point_folded_into_it() {
        let b = label();
        let shape = b.shape(Color::WHITE, Color::BLACK);
        assert_eq!(shape.ops.len(), 2, "one fill and one stroke");
        let [
            Op::FillCompound { contours, .. },
            Op::Stroke {
                points: ring,
                closed,
                ..
            },
        ] = &shape.ops[..]
        else {
            panic!("the bubble is one fill and one stroke")
        };
        assert_eq!(contours.len(), 1, "a single contour, no separate point");
        assert_eq!(&contours[0], ring, "both paint the very same contour");
        assert!(closed, "the ring closes back into itself");

        let [min_x, max_x] = span(ring, 0);
        let [min_y, max_y] = span(ring, 1);
        assert!(
            close(min_x, INSET) && close(max_x, b.width - INSET),
            "half a point in"
        );
        assert!(close(min_y, INSET), "the top edge is inset too");
        assert!(
            close(max_y, b.card_h - INSET + b.tail_h),
            "the tip's point ends `tail_h` below the card's edge"
        );
        assert!(
            ring.iter()
                .any(|p| close(p[0], b.arrow) && close(p[1], b.card_h - INSET + b.tail_h)),
            "the point's tip sits under the arrow"
        );
        assert!(
            ring.iter()
                .any(|p| close(p[0], b.arrow + b.half_base) && close(p[1], b.card_h - INSET)),
            "the point leaves the card's bottom edge at the requested half-width"
        );
        assert!(
            !ring.iter().any(|p| close(p[1], b.card_h - INSET)
                && p[0] > b.arrow - b.half_base + 0.01
                && p[0] < b.arrow + b.half_base - 0.01),
            "no vertex crosses the point's base, so no line can close it off"
        );
        assert!(
            !ring
                .iter()
                .any(|p| close(p[0], INSET) && close(p[1], INSET)),
            "the corners are rounded, not square"
        );
    }

    #[test]
    fn the_parameters_move_the_corners_and_the_point() {
        let ring = |b: Bubble| -> Vec<[f32; 2]> {
            let shape = b.shape(Color::WHITE, Color::BLACK);
            let [_, Op::Stroke { points, .. }] = &shape.ops[..] else {
                panic!("the bubble is one fill and one stroke")
            };
            points.clone()
        };
        let a = ring(label());
        let b = ring(menu());
        let [lo_a, _] = span(&a, 0);
        let [lo_b, _] = span(&b, 0);
        assert!(close(lo_a, INSET) && close(lo_b, INSET), "both inset alike");

        let tip = |points: &[[f32; 2]], arrow: f32| {
            points
                .iter()
                .filter(|p| close(p[0], arrow))
                .map(|p| p[1])
                .fold(f32::NEG_INFINITY, f32::max)
        };
        assert!(
            close(tip(&a, 35.0), 24.0 - INSET + 5.0),
            "the label's point"
        );
        assert!(
            close(tip(&b, 62.0), 135.0 - INSET + 10.0),
            "the menu's point"
        );

        let base_half = |points: &[[f32; 2]], arrow: f32, y: f32| {
            points
                .iter()
                .filter(|p| close(p[0], arrow) && close(p[1], y))
                .count()
        };
        assert_eq!(
            base_half(&a, 35.0 + 4.285_714, 24.0 - INSET),
            1,
            "the label's base leaves the edge at its own half-width"
        );
        assert_eq!(
            base_half(&b, 62.0 + 7.0, 135.0 - INSET),
            1,
            "the menu's base leaves the edge at its own half-width"
        );
    }
}
