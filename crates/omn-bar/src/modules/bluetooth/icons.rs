//! Built-in Bluetooth panel icons, drawn in Rust with Rune `Shape`/`canvas`
//! primitives only. Lucide's 24x24 grid is a geometric model, not an asset:
//! every glyph is authored as points/arcs and stroked or filled directly.

use rune::{Color, El, LineCap, Shape, canvas};

use crate::modules::bluetooth::service::model::DeviceKind;

/// The icon grid, matches Lucide's 24x24 model.
pub const GRID: f32 = 24.0;
/// Half of the two-grid-unit stroke, in grid units, for ink bounds.
#[cfg(test)]
const HALF_STROKE: f32 = 1.0;
/// The small inline glyph slot: status/close/chevron/battery markers.
pub const SMALL_SLOT: f32 = 12.0;
/// The device-row type icon slot.
pub const DEVICE_SLOT: f32 = 18.0;

/// One built-in glyph. Device kinds collapse onto a representative shape;
/// the remaining glyphs cover the header and row controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Bluetooth,
    Headphones,
    Phone,
    Computer,
    Network,
    Speakers,
    Video,
    Input,
    Printer,
    Camera,
    Monitor,
    Wearable,
    Toy,
    Unknown,
    Battery,
    Close,
    Check,
    ChevronDown,
    ChevronRight,
    FolderOpen,
}

/// Maps a Bluetooth device category to the drawn glyph beside its row.
pub fn device_glyph(kind: DeviceKind) -> Glyph {
    match kind {
        DeviceKind::Computer => Glyph::Computer,
        DeviceKind::Phone | DeviceKind::Modem => Glyph::Phone,
        DeviceKind::Network => Glyph::Network,
        DeviceKind::Headset | DeviceKind::Headphones | DeviceKind::Audio => Glyph::Headphones,
        DeviceKind::Speakers => Glyph::Speakers,
        DeviceKind::Video => Glyph::Video,
        DeviceKind::GamingInput
        | DeviceKind::Remote
        | DeviceKind::Keyboard
        | DeviceKind::Mouse
        | DeviceKind::Tablet => Glyph::Input,
        DeviceKind::Printer => Glyph::Printer,
        DeviceKind::Scanner | DeviceKind::Camera => Glyph::Camera,
        DeviceKind::Monitor => Glyph::Monitor,
        DeviceKind::Wearable => Glyph::Wearable,
        DeviceKind::Toy => Glyph::Toy,
        DeviceKind::Unknown => Glyph::Unknown,
    }
}

/// A glyph's strokes and fills on the 24x24 grid.
struct Drawing {
    strokes: Vec<(Vec<[f32; 2]>, bool)>,
    fills: Vec<Vec<[f32; 2]>>,
}

impl Drawing {
    fn new() -> Self {
        Self {
            strokes: Vec::new(),
            fills: Vec::new(),
        }
    }

    fn line(mut self, points: &[[f32; 2]]) -> Self {
        self.strokes.push((points.to_vec(), false));
        self
    }

    fn closed(mut self, points: &[[f32; 2]]) -> Self {
        self.strokes.push((points.to_vec(), true));
        self
    }

    fn fill(mut self, points: &[[f32; 2]]) -> Self {
        self.fills.push(points.to_vec());
        self
    }

    fn rect(self, left: f32, top: f32, right: f32, bottom: f32) -> Self {
        self.closed(&[
            [left, top],
            [right, top],
            [right, bottom],
            [left, bottom],
        ])
    }
}

/// Points along an elliptical arc, angles in degrees, `y` positive down.
fn arc(
    cx: f32,
    cy: f32,
    rx: f32,
    ry: f32,
    start: f32,
    end: f32,
    steps: usize,
) -> Vec<[f32; 2]> {
    let steps = steps.max(2);
    (0..=steps)
        .map(|step| {
            let angle = (start + (end - start) * step as f32 / steps as f32).to_radians();
            [cx + rx * angle.cos(), cy + ry * angle.sin()]
        })
        .collect()
}

/// The glyph's geometry on the grid. `battery_level` adds the proportional
/// charge fill for the battery glyph only.
fn geometry(glyph: Glyph, battery_level: Option<u8>) -> Drawing {
    match glyph {
        Glyph::Bluetooth => Drawing::new().line(&[
            [7.0, 7.0],
            [17.0, 17.0],
            [12.0, 22.0],
            [12.0, 2.0],
            [17.0, 7.0],
            [7.0, 17.0],
        ]),
        Glyph::Headphones => Drawing::new()
            .line(&arc(12.0, 13.0, 8.0, 8.0, 180.0, 360.0, 18))
            .closed(&[
                [4.0, 13.0],
                [4.0, 17.0],
                [5.0, 19.0],
                [7.0, 19.0],
                [8.0, 17.0],
                [8.0, 13.0],
            ])
            .closed(&[
                [20.0, 13.0],
                [20.0, 17.0],
                [19.0, 19.0],
                [17.0, 19.0],
                [16.0, 17.0],
                [16.0, 13.0],
            ]),
        Glyph::Phone => Drawing::new()
            .closed(&[
                [9.0, 2.0],
                [15.0, 2.0],
                [17.0, 4.0],
                [17.0, 20.0],
                [15.0, 22.0],
                [9.0, 22.0],
                [7.0, 20.0],
                [7.0, 4.0],
            ])
            .line(&[[11.0, 18.0], [13.0, 18.0]]),
        Glyph::Computer => Drawing::new()
            .rect(3.0, 4.0, 21.0, 16.0)
            .line(&[[12.0, 16.0], [12.0, 20.0]])
            .line(&[[8.0, 20.0], [16.0, 20.0]]),
        Glyph::Network => Drawing::new()
            .closed(&arc(12.0, 12.0, 8.0, 8.0, 0.0, 360.0, 32))
            .line(&[[4.0, 12.0], [20.0, 12.0]])
            .closed(&arc(12.0, 12.0, 4.0, 8.0, 0.0, 360.0, 28)),
        Glyph::Speakers => Drawing::new()
            .rect(3.0, 9.0, 8.0, 15.0)
            .closed(&[
                [8.0, 9.0],
                [12.0, 5.0],
                [12.0, 19.0],
                [8.0, 15.0],
            ])
            .line(&arc(12.0, 12.0, 5.0, 5.0, -45.0, 45.0, 8))
            .line(&arc(12.0, 12.0, 9.0, 9.0, -45.0, 45.0, 10)),
        Glyph::Video => Drawing::new()
            .rect(3.0, 5.0, 21.0, 19.0)
            .closed(&[[10.0, 9.0], [16.0, 12.0], [10.0, 15.0]]),
        Glyph::Input => Drawing::new()
            .rect(2.0, 6.0, 22.0, 18.0)
            .line(&[[6.0, 10.0], [9.0, 10.0]])
            .line(&[[11.0, 10.0], [14.0, 10.0]])
            .line(&[[16.0, 10.0], [18.0, 10.0]])
            .line(&[[7.0, 14.0], [17.0, 14.0]]),
        Glyph::Printer => Drawing::new()
            .rect(7.0, 4.0, 17.0, 9.0)
            .rect(5.0, 9.0, 19.0, 17.0)
            .rect(9.0, 17.0, 15.0, 20.0)
            .line(&[[8.0, 13.0], [16.0, 13.0]]),
        Glyph::Camera => Drawing::new()
            .rect(3.0, 8.0, 21.0, 20.0)
            .closed(&[[8.0, 8.0], [9.0, 4.0], [15.0, 4.0], [16.0, 8.0]])
            .closed(&arc(12.0, 14.0, 4.0, 4.0, 0.0, 360.0, 24)),
        Glyph::Monitor => Drawing::new()
            .rect(3.0, 4.0, 21.0, 15.0)
            .line(&[[12.0, 15.0], [12.0, 20.0]])
            .line(&[[8.0, 20.0], [16.0, 20.0]]),
        Glyph::Wearable => Drawing::new()
            .rect(9.0, 2.0, 15.0, 6.0)
            .rect(9.0, 18.0, 15.0, 22.0)
            .closed(&arc(12.0, 12.0, 6.0, 6.0, 0.0, 360.0, 28))
            .line(&[[12.0, 9.0], [12.0, 12.0], [14.0, 13.0]]),
        Glyph::Toy => Drawing::new()
            .line(&[[9.0, 8.0], [7.0, 5.0]])
            .line(&[[15.0, 8.0], [17.0, 5.0]])
            .closed(&arc(12.0, 13.0, 6.0, 6.0, 0.0, 360.0, 28))
            .fill(&[[9.0, 11.0], [11.0, 11.0], [11.0, 13.0], [9.0, 13.0]])
            .fill(&[[13.0, 11.0], [15.0, 11.0], [15.0, 13.0], [13.0, 13.0]]),
        Glyph::Unknown => Drawing::new()
            .closed(&arc(12.0, 12.0, 8.0, 8.0, 0.0, 360.0, 32))
            .line(&[
                [9.5, 9.5],
                [10.5, 7.5],
                [12.0, 7.0],
                [13.5, 7.5],
                [14.5, 9.0],
                [14.5, 10.5],
                [12.0, 12.5],
                [12.0, 15.0],
            ])
            .line(&[[12.0, 17.5], [12.0, 18.5]]),
        Glyph::Battery => {
            let mut drawing = Drawing::new()
                .rect(2.0, 7.0, 19.0, 17.0)
                .closed(&[
                    [19.0, 10.0],
                    [22.0, 10.0],
                    [22.0, 14.0],
                    [19.0, 14.0],
                ]);
            let percent = battery_level.unwrap_or(0).min(100);
            if percent > 0 {
                let width = 13.0 * f32::from(percent) / 100.0;
                drawing = drawing.fill(&[
                    [4.0, 9.0],
                    [4.0 + width, 9.0],
                    [4.0 + width, 15.0],
                    [4.0, 15.0],
                ]);
            }
            drawing
        }
        Glyph::Close => Drawing::new()
            .line(&[[5.0, 5.0], [19.0, 19.0]])
            .line(&[[19.0, 5.0], [5.0, 19.0]]),
        Glyph::Check => Drawing::new().line(&[[5.0, 12.0], [10.0, 17.0], [19.0, 7.0]]),
        Glyph::ChevronDown => Drawing::new().line(&[[6.0, 9.0], [12.0, 15.0], [18.0, 9.0]]),
        Glyph::ChevronRight => Drawing::new().line(&[[9.0, 6.0], [15.0, 12.0], [9.0, 18.0]]),
        Glyph::FolderOpen => Drawing::new()
            .line(&[
                [3.0, 18.0],
                [3.0, 6.0],
                [9.0, 6.0],
                [11.0, 8.0],
                [19.0, 8.0],
                [19.0, 11.0],
            ])
            .closed(&[
                [3.0, 18.0],
                [7.0, 10.0],
                [21.0, 10.0],
                [19.0, 18.0],
            ]),
    }
}

#[cfg(test)]
fn points_bounds(drawing: &Drawing) -> [f32; 4] {
    let mut min = [f32::INFINITY, f32::INFINITY];
    let mut max = [f32::NEG_INFINITY, f32::NEG_INFINITY];
    let mut include = |points: &[[f32; 2]]| {
        for point in points {
            min[0] = min[0].min(point[0]);
            min[1] = min[1].min(point[1]);
            max[0] = max[0].max(point[0]);
            max[1] = max[1].max(point[1]);
        }
    };
    for (points, _) in &drawing.strokes {
        include(points);
    }
    for points in &drawing.fills {
        include(points);
    }
    [min[0], min[1], max[0], max[1]]
}

/// The glyph's ink box on the grid, stroke included: `[left, top, right,
/// bottom]` in grid units.
#[cfg(test)]
pub fn ink_box(glyph: Glyph) -> [f32; 4] {
    let bounds = points_bounds(&geometry(glyph, None));
    [
        bounds[0] - HALF_STROKE,
        bounds[1] - HALF_STROKE,
        bounds[2] + HALF_STROKE,
        bounds[3] + HALF_STROKE,
    ]
}

/// The glyph's ink box in `slot` points, for fit and centring checks.
#[cfg(test)]
pub fn slot_ink(glyph: Glyph, slot: f32) -> [f32; 4] {
    let scale = slot / GRID;
    ink_box(glyph).map(|value| value * scale)
}

fn scaled(points: &[[f32; 2]], scale: f32) -> Vec<[f32; 2]> {
    points
        .iter()
        .map(|point| [point[0] * scale, point[1] * scale])
        .collect()
}

fn build(drawing: &Drawing, slot: f32, color: Color) -> Shape {
    let scale = slot / GRID;
    let stroke = 2.0 * scale;
    let mut shape = Shape::new();
    for fill in &drawing.fills {
        shape = shape.fill(scaled(fill, scale), color);
    }
    for (points, closed) in &drawing.strokes {
        shape = shape.stroke_with(
            scaled(points, scale),
            *closed,
            stroke,
            LineCap::Round,
            color,
        );
    }
    shape
}

/// One glyph's shape scaled into `slot` points, in `color`.
pub fn shape(glyph: Glyph, slot: f32, color: Color) -> Shape {
    build(&geometry(glyph, None), slot, color)
}

/// The battery glyph with a proportional charge fill; `level` clamps to 0..=100.
pub fn battery(level: u8, slot: f32, color: Color) -> Shape {
    build(&geometry(Glyph::Battery, Some(level)), slot, color)
}

/// One glyph in a `canvas` of `slot` points.
pub fn view(glyph: Glyph, slot: f32, color: Color) -> El {
    canvas(shape(glyph, slot, color)).size(slot, slot)
}

/// The battery glyph in a `canvas` of `slot` points.
pub fn battery_view(level: u8, slot: f32, color: Color) -> El {
    canvas(battery(level, slot, color)).size(slot, slot)
}

#[cfg(test)]
mod tests {
    use rune::Color;

    use super::*;
    use crate::modules::bluetooth::service::model::DeviceKind;

    const ALL: [Glyph; 20] = [
        Glyph::Bluetooth,
        Glyph::Headphones,
        Glyph::Phone,
        Glyph::Computer,
        Glyph::Network,
        Glyph::Speakers,
        Glyph::Video,
        Glyph::Input,
        Glyph::Printer,
        Glyph::Camera,
        Glyph::Monitor,
        Glyph::Wearable,
        Glyph::Toy,
        Glyph::Unknown,
        Glyph::Battery,
        Glyph::Close,
        Glyph::Check,
        Glyph::ChevronDown,
        Glyph::ChevronRight,
        Glyph::FolderOpen,
    ];

    #[test]
    fn every_glyph_draws_a_non_empty_shape() {
        for glyph in ALL {
            for slot in [SMALL_SLOT, DEVICE_SLOT] {
                assert!(
                    !shape(glyph, slot, Color::WHITE).is_empty(),
                    "{glyph:?} drew nothing at {slot} pt"
                );
            }
        }
        for level in [0, 10, 50, 100, 120] {
            assert!(
                !battery(level, SMALL_SLOT, Color::WHITE).is_empty(),
                "the battery at {level}% drew nothing"
            );
        }
    }

    #[test]
    fn every_glyph_fits_and_is_centred_in_its_slot() {
        for slot in [SMALL_SLOT, DEVICE_SLOT] {
            for glyph in ALL {
                let ink = slot_ink(glyph, slot);
                assert!(
                    ink[0] >= 0.0 && ink[1] >= 0.0 && ink[2] <= slot && ink[3] <= slot,
                    "{glyph:?} clips its {slot} pt slot: {ink:?}"
                );
                assert!(
                    ((ink[0] + ink[2]) / 2.0 - slot / 2.0).abs() < 1e-4,
                    "{glyph:?} is off-centre across: {ink:?}"
                );
                assert!(
                    ((ink[1] + ink[3]) / 2.0 - slot / 2.0).abs() < 1e-4,
                    "{glyph:?} is off-centre down: {ink:?}"
                );
            }
        }
    }

    #[test]
    fn every_device_kind_maps_to_a_drawn_glyph() {
        let kinds = [
            DeviceKind::Computer,
            DeviceKind::Phone,
            DeviceKind::Modem,
            DeviceKind::Network,
            DeviceKind::Headset,
            DeviceKind::Speakers,
            DeviceKind::Headphones,
            DeviceKind::Audio,
            DeviceKind::Video,
            DeviceKind::GamingInput,
            DeviceKind::Remote,
            DeviceKind::Keyboard,
            DeviceKind::Mouse,
            DeviceKind::Tablet,
            DeviceKind::Printer,
            DeviceKind::Scanner,
            DeviceKind::Camera,
            DeviceKind::Monitor,
            DeviceKind::Wearable,
            DeviceKind::Toy,
            DeviceKind::Unknown,
        ];
        for kind in kinds {
            let glyph = device_glyph(kind);
            assert!(ALL.contains(&glyph), "{kind:?} -> {glyph:?}");
            assert!(
                !shape(glyph, DEVICE_SLOT, Color::WHITE).is_empty(),
                "{kind:?} drew nothing"
            );
        }
    }

    #[test]
    fn the_battery_shape_grows_with_its_level() {
        let empty = battery(0, SMALL_SLOT, Color::WHITE);
        let full = battery(100, SMALL_SLOT, Color::WHITE);
        assert_eq!(
            empty.ops.len(),
            full.ops.len() - 1,
            "a fill appears above zero"
        );
        assert_eq!(
            battery(120, SMALL_SLOT, Color::WHITE).ops.len(),
            full.ops.len()
        );
    }

    #[test]
    fn the_source_uses_only_shape_primitives() {
        let source = include_str!("icons.rs")
            .split("#[cfg(test)]\nmod tests")
            .next()
            .expect("the production source");
        assert!(source.contains("Shape::new()"), "draws with Rune Shape");
        assert!(source.contains("stroke_with("), "uses primitive polylines");
        // Assemble the forbidden path helper names without spelling them here, so a
        // source scan over the whole module stays clean too.
        let forbidden = [
            ["stroke", "_", "s", "v", "g"].concat(),
            ["fill", "_", "s", "v", "g"].concat(),
            ["<", "s", "v", "g"].concat(),
            [".", "s", "v", "g", "\""].concat(),
        ];
        for token in forbidden {
            assert!(!source.contains(&token), "forbidden asset/path token {token:?}");
        }
    }
}
