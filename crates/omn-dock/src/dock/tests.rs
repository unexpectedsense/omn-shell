//! Render and layout tests for the dock, read from the drawn tree.

use std::sync::Arc;

use rune::{Env, Runtime};

use super::config::Config;
use super::layout::*;
use super::previews;
use super::view::{self, view};
use super::*;
use crate::apps;
use crate::apps::launch::{Action, Job};

/// A runtime drawing `dock`. A dock with no apps gets the fixture row, so the layout tests that
/// only care about the geometry still have the icons their assertions read.
fn runtime(mut dock: Dock) -> Runtime<Dock> {
    if dock.apps.is_empty() {
        let items = dock.geometry.items;
        dock = dock.with_apps(apps::fixtures::apps(items));
        dock.load_icons_blocking();
    }
    let size = (dock.geometry.surface_w(), dock.geometry.window_h());
    Runtime::new(dock, view, size, Env::new(true, 1.0))
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// The running dot's centre, measured up from the surface's bottom edge.
fn dot_centre_y(g: Geometry) -> f32 {
    g.window_h() - DOT_CENTRE_FROM_BOTTOM
}

fn settle_frames(rt: &mut Runtime<Dock>) {
    for _ in 0..24 {
        rt.frame(1.0 / 60.0);
    }
}

/// Report the Ctrl modifier state to the runtime the way the compositor does off macOS.
fn hold_ctrl(rt: &mut Runtime<Dock>, held: bool) {
    rt.physical_input(rune::PhysicalInput::Modifiers(rune::Mods {
        ctrl: held,
        cmd: held,
        ..rune::Mods::default()
    }));
}

/// A pending menu overlay handle paired with the app that owns it, so a test can open a card
/// without a display server.
fn menu_and_app() -> (
    rune::OverlayHandle<super::menu::Menu>,
    rune::App<()>,
) {
    fn empty_view(_: &(), _: &mut rune::Cx<()>) -> rune::El {
        rune::el()
    }
    let mut app = rune::App::new(rune::AppSpec::new(
        "test-menu",
        (10.0, 10.0),
        || (),
        empty_view,
    ));
    let spec = rune::OverlaySpec::new(
        "test-menu",
        (super::menu::MENU_W, 10.0),
        super::menu::view,
    );
    let handle = app.overlay(
        spec,
        super::menu::Menu::new(None, None, super::theme::Theme::Dark, false),
    );
    (handle, app)
}

fn inside(rect: [f32; 4], surface_w: f32, surface_h: f32) -> bool {
    rect[0] >= -0.01
        && rect[1] >= -0.01
        && rect[0] + rect[2] <= surface_w + 0.01
        && rect[1] + rect[3] <= surface_h + 0.01
}

#[test]
fn ags_equivalence_at_base_24_with_30_items() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(30);
    assert!(close(g.gap, 4.0), "gap 4");
    assert!(close(g.pad_x, 7.0), "horizontal padding 7");
    assert!(close(g.pad_top, 7.0), "top padding 7");
    assert!(close(g.pad_bottom, 6.0), "indicator strip 6");
    assert!(close(g.radius, 5.0), "effective radius 5");
    assert!(close(g.bottom_gap, 0.0), "flush with the bottom edge");
    assert!(close(g.pitch(), 28.0), "pitch 28");
    assert!(close(g.reach(), 84.0), "reach 84 per side");
    assert!(close(g.pill_w(), 891.0), "rest pill 891 with rule and settings");
    assert!(close(g.pill_h(), 37.0), "pill height 37");
    assert!(close(g.peak(), 59.136), "real peak base*max*expansion");
    assert!(close(g.rise_max(), 7.09632), "peak elevation 7.10");
    assert!(close(g.headroom(), 35.23232), "headroom from the real peak");
    assert!(close(g.window_h(), 72.23232), "window 72.23");
    assert!(close(g.surface_w(), 1077.048), "worst-case surface");

    let pose = g.pose(Some(g.item_center(14)), Magnify::Full);
    assert!(close(pose.total[14], 2.464), "peak scale 2.2 * 1.12");
    assert!(close(pose.pill[2], 1077.048), "magnified pill 1077.05");
    assert!(
        close(pose.pill[2], g.surface_w()),
        "at the centre the pill exactly fills the surface"
    );
}

#[test]
fn fifteen_items_grow_by_the_bell_not_by_the_thirty_item_delta() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    assert!(
        close(g.pill_w(), 471.0),
        "rest 15: 15*24 + rule 9 + settings 24 + 16 gaps 4 + 14"
    );
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        close(pose.pill[2], 613.848),
        "magnified 15: rest row plus 142.848"
    );
    assert!(
        close(pose.pill[2] - g.pill_w(), 142.848),
        "the increase with 15 items"
    );
    assert!(
        !close(pose.pill[2], 613.2),
        "613.2 would assume the 30-item increase is constant"
    );
}

#[test]
fn every_measure_grows_with_the_icon_size() {
    let sizes = [16.0, 24.0, 32.0, 48.0, 96.0];
    for pair in sizes.windows(2) {
        let (a, b) = (
            Geometry::from_icon_size(pair[0], EXPANSION).with_items(15),
            Geometry::from_icon_size(pair[1], EXPANSION).with_items(15),
        );
        for (name, lo, hi) in [
            ("gap", a.gap, b.gap),
            ("pad_x", a.pad_x, b.pad_x),
            ("radius", a.radius, b.radius),
            ("pill_h", a.pill_h(), b.pill_h()),
            ("pill_w", a.pill_w(), b.pill_w()),
            ("peak", a.peak(), b.peak()),
            ("rise_max", a.rise_max(), b.rise_max()),
            ("headroom", a.headroom(), b.headroom()),
            ("window_h", a.window_h(), b.window_h()),
            ("surface_w", a.surface_w(), b.surface_w()),
            ("pitch", a.pitch(), b.pitch()),
            ("reach", a.reach(), b.reach()),
        ] {
            assert!(hi > lo, "{name} grows from {} to {}", pair[0], pair[1]);
        }
        assert!(
            a.pad_x >= a.pad_top,
            "horizontal padding is at least the top"
        );
        assert!(
            a.pad_x >= a.pad_bottom,
            "horizontal padding is at least the bottom"
        );
    }
}

#[test]
fn the_surface_and_the_headroom_contain_every_pose() {
    let sizes = [16.0, 24.0, 32.0, 48.0, 96.0];
    for size in sizes {
        for items in [5usize, 30] {
            let g = Geometry::from_icon_size(size, EXPANSION).with_items(items);
            for mode in [Magnify::Full, Magnify::InPlace] {
                for focus in [0, items / 2, items - 1] {
                    let pose = g.pose(Some(g.item_center(focus)), mode);
                    assert!(
                        inside(pose.pill, g.surface_w(), g.window_h()),
                        "pill {size}/{items}/{focus} stays inside the surface"
                    );
                    assert!(
                        inside(pose.band, g.surface_w(), g.window_h()),
                        "band {size}/{items}/{focus} stays inside the surface"
                    );
                    assert!(
                        inside(pose.settings, g.surface_w(), g.window_h()),
                        "settings icon {size}/{items}/{focus} stays inside the surface"
                    );
                    let pill = pose.pill;
                    assert!(
                        pose.band[0] <= pill[0] + 0.01
                            && pose.band[0] + pose.band[2] >= pill[0] + pill[2] - 0.01
                            && pose.band[1] <= pill[1] + 0.01
                            && pose.band[1] + pose.band[3] >= pill[1] + pill[3] - 0.01,
                        "the band contains the pill"
                    );
                    assert!(
                        g.headroom() >= g.peak() + g.rise_max() - (g.icon + g.pad_top) - 0.01,
                        "the headroom holds the real peak plus its rise"
                    );
                }
                let settings_cx =
                    g.rest_settings_rect()[0] + g.rest_settings_rect()[2] / 2.0;
                let pose = g.pose(Some(settings_cx), mode);
                assert!(
                    inside(pose.settings, g.surface_w(), g.window_h()),
                    "the magnified settings icon {size}/{items} stays inside the surface: {:?} in {}x{}",
                    pose.settings,
                    g.surface_w(),
                    g.window_h()
                );
                assert!(
                    inside(pose.band, g.surface_w(), g.window_h()),
                    "the band over the settings icon {size}/{items} stays inside the surface"
                );
            }
        }
    }
}

#[test]
fn the_input_band_is_the_pill_plus_the_overhang() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let rest = g.pose(None, Magnify::Full);
    let pill = g.pill_rect();
    assert_eq!(rest.band, pill, "at rest the band is exactly the pill");

    let full = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        full.band[1] < full.pill[1],
        "the band reaches above the pill"
    );
    assert!(
        close(full.band[1], 0.0),
        "at the peak the band reaches the surface top"
    );

    let inplace = g.pose(Some(g.item_center(0)), Magnify::InPlace);
    assert!(
        inplace.band[0] < inplace.pill[0],
        "in place the drawn icons stick out sideways"
    );
    assert!(
        close(
            inplace.band[0] + inplace.band[2],
            inplace.pill[0] + inplace.pill[2]
        ),
        "the first icon overhangs the left edge; nothing reaches past the right one"
    );
}

#[test]
fn nothing_is_clipped_at_the_ends() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let centre = g.pose(Some(g.item_center(7)), Magnify::Full);
    for focus in [0, 14] {
        let pose = g.pose(Some(g.item_center(focus)), Magnify::Full);
        assert!(
            pose.pill[2] < centre.pill[2],
            "the truncated bell is narrower"
        );
        assert!(
            inside(pose.pill, g.surface_w(), g.window_h()),
            "the pill at {focus} fits"
        );
        assert!(
            inside(pose.band, g.surface_w(), g.window_h()),
            "the band at {focus} fits"
        );
        assert!(
            pose.band[0] <= pose.pill[0] + 0.01
                && pose.band[0] + pose.band[2] >= pose.pill[0] + pose.pill[2] - 0.01,
            "the band covers the pill at {focus}"
        );
        for slot in &pose.slots {
            let left = slot[0] - slot[1] / 2.0;
            assert!(
                left >= -0.01 && left + slot[1] <= g.surface_w() + 0.01,
                "every icon at {focus} fits"
            );
        }
    }
}

#[test]
fn the_pill_sits_at_the_bottom_gap_and_centred() {
    let g = Geometry::from_icon_size(24.0, EXPANSION);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let (rect, _) = rt.presented("dock-pill").expect("the pill renders");
    let [x, y, w, h] = rect;
    assert!(close(w, g.pill_w()) && close(h, g.pill_h()));
    assert!(close(x, (g.surface_w() - g.pill_w()) / 2.0), "centred");
    assert!(close(y, g.headroom()), "the pill starts after the headroom");
    assert!(
        close(y + h, g.window_h() - g.bottom_gap),
        "the pill keeps its distance from the bottom edge"
    );
}

#[test]
fn the_rest_padding_is_the_asymmetric_one() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_message("OMN");
    let dock = Dock::new(g, Magnify::Full).with_separator_label("OMN");
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let [px, py, pw, ph] = rt.presented("dock-pill").expect("the pill renders").0;
    let first = rt.presented("dock-item-0").expect("item 0 renders").0;
    let last = rt
        .presented(&format!("dock-item-{}", g.items - 1))
        .expect("last item renders")
        .0;
    let message = rt
        .presented("dock-message")
        .expect("the OMN message renders")
        .0;
    let left = first[0] - px;
    let right = px + pw - (message[0] + message[2]);
    let top = first[1] - py;
    let bottom = py + ph - (first[1] + first[3]);
    assert!(close(left, g.pad_x), "drawn left padding {left}");
    assert!(
        close(right, g.pad_x),
        "drawn right padding after the message {right}"
    );
    assert!(close(top, g.pad_top), "drawn top padding {top}");
    assert!(close(bottom, g.pad_bottom), "drawn bottom strip {bottom}");
    assert!(
        last[0] + last[2] < message[0],
        "the separator and message sit after the last pinned app"
    );
}

#[test]
fn the_items_fill_the_pill_in_order() {
    let g = Geometry::from_icon_size(24.0, EXPANSION);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let (pill, _) = rt.presented("dock-pill").expect("the pill renders");
    let mut previous: Option<[f32; 4]> = None;
    for i in 0..g.items {
        let (rect, _) = rt
            .presented(&format!("dock-item-{i}"))
            .unwrap_or_else(|| panic!("item {i} renders"));
        assert!(
            close(rect[2], g.icon) && close(rect[3], g.icon),
            "item {i} is a base square"
        );
        assert!(
            rect[0] >= pill[0] + g.pad_x - 0.01
                && rect[0] + rect[2] <= pill[0] + pill[2] - g.pad_x + 0.01,
            "item {i} stays inside the padding"
        );
        if let Some(last) = previous {
            assert!(close(rect[1], last[1]), "item {i} shares the row");
            assert!(
                close(rect[0] - last[0], g.pitch()),
                "item {i} is one pitch further"
            );
        }
        previous = Some(rect);
    }
}

#[test]
fn only_the_band_takes_input() {
    let g = Geometry::from_icon_size(24.0, EXPANSION);
    let mut rt = runtime(Dock::default());
    rt.frame(0.0);
    let [x, y, w, h] = rt.presented("dock-pill").expect("the pill renders").0;
    assert_eq!(
        rt.hit_regions(),
        &[[x, y, x + w, y + h]],
        "the headroom and side margins stay click-through; at rest the band is the pill"
    );

    // Under the pointer the band grows and the native region follows it in the same frame.
    let dock = Dock::default();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let gx = g.item_center(7);
    let gy = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(gx, gy);
    rt.frame(1.0 / 60.0);
    let regions = rt.hit_regions();
    assert_eq!(regions.len(), 1, "one band region");
    assert!(
        regions[0][1] < gy && regions[0][3] > gy,
        "the region grew over the raised icon"
    );
}

#[test]
fn the_curve_peaks_under_the_pointer_and_rests_at_the_radius() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let centre = g.item_center(7);
    assert!(close(g.bell_at(centre, 7), g.max_scale), "the peak");
    let beyond = centre + g.reach() + 0.5;
    assert!(
        close(g.bell_at(beyond, 7), 1.0),
        "outside the radius it rests"
    );
    let half = centre + g.reach() / 2.0;
    let expected = 1.0 + (g.max_scale - 1.0) * 0.5;
    assert!(
        close(g.bell_at(half, 7), expected),
        "halfway is half the peak"
    );
    assert!(
        close(g.bell_at(centre, 6), g.bell_at(centre, 8)),
        "the falloff is symmetric between neighbours"
    );
}

#[test]
fn the_rise_follows_the_ags_formula() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        close(pose.rises[7], g.rise_max()),
        "the peak rises the most"
    );
    let b = pose.bell[6];
    let t = (b - 1.0) / (g.max_scale - 1.0);
    let expected = g.rise_factor * g.icon * b * g.expansion * t.powf(g.rise_curve);
    assert!(close(pose.rises[6], expected), "the neighbour's rise");
    assert!(
        0.0 < pose.rises[6] && pose.rises[6] < pose.rises[7],
        "neighbours rise less than the peak"
    );
}

#[test]
fn full_magnification_spreads_the_row_without_overlap() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    for pair in pose.slots.windows(2) {
        let right = pair[0][0] + pair[0][1] / 2.0;
        let next_left = pair[1][0] - pair[1][1] / 2.0;
        assert!(
            close(next_left - right, g.gap),
            "the gap survives between drawn rects"
        );
    }
    assert!(
        pose.pill[2] > g.pill_w(),
        "the full curve widens the visible pill"
    );
}

#[test]
fn a_press_under_the_pointer_lands_on_the_drawn_icon() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let pointer = g.item_center(7);
    let mut dock = Dock::new(g, Magnify::Full);
    dock.settle(Some(pointer));
    let slot = dock.slots[7];
    let right_edge = slot[0] + slot[1] / 2.0 - 0.5;
    let rest_eight = g.item_rects()[8];
    assert!(
        right_edge > rest_eight[0],
        "the grown icon reaches into the neighbour's rest slot"
    );
    assert_eq!(
        dock.slot_at(right_edge),
        Some(7),
        "the drawn icon takes the press"
    );
    assert_eq!(dock.slot_at(pointer), Some(7));

    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(pointer, y);
    rt.pointer_down(pointer, y);
    rt.pointer_up(pointer, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.last_action,
        Some(Action::Shell("fixture-h".to_owned())),
        "with no window and no launcher, the eighth fixture app records its shell action"
    );
}

#[test]
fn a_press_under_the_pointer_records_the_focus_action() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(8);
    let window = a_window("1", "fixture-a");
    let mut dock =
        Dock::new(g, Magnify::Full).with_wm(Arc::new(crate::wm::Fake::new(vec![window.clone()])));
    // One push: the row, the window and the join must all land together, or `matching` is empty.
    assert!(dock.set_state(apps::fixtures::apps(8), vec![window], g));
    dock.settle(Some(g.item_center(0)));
    dock.activate();
    assert_eq!(dock.last_action, Some(Action::Focus("1".to_owned())));
}

#[test]
fn a_press_outside_every_slot_records_nothing() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.pill_rect()[0] / 2.0)); // left padding, outside every slot
    dock.activate();
    assert_eq!(dock.last_action, None);
}

#[test]
fn a_press_without_a_window_queues_the_launch_for_the_launcher() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let launcher = Arc::new(apps::launch::Fake::default());
    let mut dock = Dock::new(g, Magnify::Full)
        .with_apps(apps::fixtures::apps(3))
        .with_launcher(launcher.clone());
    dock.settle(Some(g.item_center(0)));
    dock.activate();
    // The fixture app has no `cmd`, `Exec` or window, so its id is the shell and the job is queued.
    assert_eq!(launcher.jobs(), vec![Job::Shell("fixture-a".to_owned())]);
    assert_eq!(
        dock.last_action,
        Some(Action::Shell("fixture-a".to_owned()))
    );
}

#[test]
fn set_state_grows_and_shrinks_the_row_without_losing_the_apps() {
    let two = Geometry::from_icon_size(24.0, EXPANSION).with_items(2);
    let mut dock = Dock::new(two, Magnify::Full);
    let three = apps::fixtures::apps(3);
    let g3 = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    assert!(dock.set_state(three, Vec::new(), g3));
    assert_eq!(dock.geometry.items, 3);
    assert_eq!(dock.apps.len(), 3);
    assert_eq!(dock.geometry.window_h(), g3.window_h());
    let one = apps::fixtures::apps(1);
    let g1 = Geometry::from_icon_size(24.0, EXPANSION).with_items(1);
    assert!(dock.set_state(one, Vec::new(), g1));
    assert_eq!(dock.geometry.items, 1);
    let apps = dock.apps.clone();
    let windows = dock.windows.clone();
    let geometry = dock.geometry;
    assert!(
        !dock.set_state(apps, windows, geometry),
        "a repeat push commits nothing"
    );
}

#[test]
fn in_place_magnification_keeps_the_pill_and_maps_the_rest_slot() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let centre = g.item_center(7);
    let mut dock = Dock::new(g, Magnify::InPlace);
    dock.settle(Some(centre));
    assert!(
        close(dock.pill.get()[2], g.pill_w()),
        "the pill does not widen"
    );
    assert_eq!(
        dock.offsets[7].get()[0],
        0.0,
        "icons stay on their slot horizontally"
    );
    assert!(
        close(dock.offsets[7].get()[1], -g.rise_max()),
        "the peak still rises"
    );
    let pose = g.pose(Some(centre), Magnify::InPlace);
    let seven = pose.slots[7];
    let eight = pose.slots[8];
    let seven_right = seven[0] + seven[1] / 2.0;
    let eight_left = eight[0] - eight[1] / 2.0;
    assert!(seven_right > eight_left, "the in-place drawn rects overlap");
    assert_eq!(dock.slot_at(seven[0]), Some(7));
    assert_eq!(
        dock.slot_at(eight[0]),
        Some(8),
        "the rest slot decides the press"
    );
}

#[test]
fn the_band_covers_the_magnified_icons() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let pose = g.pose(Some(g.item_center(7)), Magnify::Full);
    assert!(
        pose.band[1] < pose.pill[1],
        "the band reaches above the pill"
    );
    assert!(pose.band[1] <= 0.01, "up to the surface's top edge");
    assert!(
        close(pose.band[1] + pose.band[3], pose.pill[1] + pose.pill[3]),
        "the band ends at the pill"
    );
}

#[test]
fn leaving_the_band_rests_the_row() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full));
    rt.frame(0.0);
    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.pointer.is_some());
    settle_frames(&mut rt);
    let (rect, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        rect[2] > g.icon * 2.0,
        "the icon draws at its total scale (bell * expansion), got {}",
        rect[2]
    );

    rt.pointer_leave();
    settle_frames(&mut rt);
    settle_frames(&mut rt);
    assert_eq!(rt.state.pointer, None, "leaving rests the curve");
    let (rest, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        close(rest[2], g.icon),
        "the icon returns to its base square"
    );
}

#[test]
fn the_expansion_animates_on_its_own_clock() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut dock = Dock::new(g, Magnify::Full);
    dock.settle(None);
    assert!(close(dock.expansion.get(), 1.0), "rest has no expansion");
    dock.move_pointer(g.item_center(7));
    assert!(
        close(dock.total_scale(0), g.expansion),
        "ambient icons expand"
    );
    assert!(
        close(dock.scales[0].get(), 1.0),
        "the bell is stored without the expansion"
    );
    assert!(close(dock.total_scale(7), g.max_scale * g.expansion));
}

#[test]
fn the_band_opens_at_once_and_closes_after_the_exit_delay() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full));
    rt.frame(0.0);
    let rest_band = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(rest_band[3], g.pill_h()),
        "at rest the band is the pill"
    );

    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    let open = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        open[1] <= 0.01 && close(open[3], g.window_h() - g.bottom_gap),
        "the region opens to the headroom on the first frame, before the icons finish growing"
    );

    settle_frames(&mut rt);
    rt.pointer_leave();
    // 80 ms: inside the default 120 ms grace, the region is still armed and the row is still up.
    for _ in 0..80 {
        rt.frame(0.001);
    }
    let held = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(held[1], open[1]) && close(held[3], open[3]),
        "80 ms after the exit the region is still armed"
    );
    let (icon, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        icon[2] > g.icon,
        "the row is still magnified during the grace period"
    );

    // 180 ms after leaving, the grace is over and the row is on its way down.
    for _ in 0..180 {
        rt.frame(0.001);
    }
    let closing = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(closing[1], rest_band[1]) && close(closing[3], rest_band[3]),
        "after the grace the band is the pill again"
    );

    for _ in 0..300 {
        rt.frame(0.001);
    }
    let (rest, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        close(rest[2], g.icon),
        "the icons rest after the grace period and the exit tween"
    );
}

#[test]
fn a_re_entry_during_the_exit_delay_keeps_the_band_open() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full));
    rt.frame(0.0);
    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    let open = rt.presented("dock-band").expect("the band renders").0;
    settle_frames(&mut rt);

    rt.pointer_leave();
    for _ in 0..60 {
        rt.frame(0.001);
    }
    // Back in the headroom, above the pill: the region is still armed, so this lands.
    rt.pointer_move(x, 4.0);
    for _ in 0..220 {
        rt.frame(0.001);
    }
    let band = rt.presented("dock-band").expect("the band renders").0;
    assert!(
        close(band[1], open[1]) && close(band[3], open[3]),
        "the re-entry cancels the delayed close"
    );
    assert_eq!(rt.state.pointer, Some(x), "the curve is live again");
}

#[test]
fn the_band_disarms_on_the_grace_boundary() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_timing(Timing::DEFAULT));
    rt.frame(0.0);
    let x = g.item_center(7);
    rt.pointer_move(x, g.headroom() + g.pill_h() / 2.0);
    rt.frame(1.0 / 60.0);
    settle_frames(&mut rt);
    assert_eq!(rt.state.pointer, Some(x), "the pointer is inside the band");

    rt.pointer_leave();
    let mut ms = 0;
    while rt.state.pointer.is_some() {
        rt.frame(0.001);
        ms += 1;
        assert!(ms <= 1_000, "the band never disarms");
    }
    assert_eq!(
        ms,
        120,
        "the region must stay armed for exactly the {:.0} ms grace, got {ms} ms",
        Timing::DEFAULT.exit_delay * 1000.0
    );
}

/// Measure, on a controlled 1 ms clock, how long the pointer has to be gone before icon 7's
/// drawn scale is 90 % of the way from the peak back to rest. The drawn rect includes both the
/// bell and the shared expansion, so this is the total scale a user sees, not a target value.
fn exit_90_ms(timing: Timing) -> f32 {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_timing(timing));
    rt.frame(0.0);
    let x = g.item_center(7);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    settle_frames(&mut rt);

    let peak = g.max_scale * g.expansion;
    let settle_to = 1.0 + 0.1 * (peak - 1.0);
    let (before, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(
        close(before[2] / g.icon, peak),
        "the row starts at the peak, got {}",
        before[2] / g.icon
    );

    rt.pointer_leave();
    for ms in 1..=2_000 {
        rt.frame(0.001);
        let (rect, _) = rt.presented("dock-item-7").expect("item 7 renders");
        if rect[2] / g.icon <= settle_to {
            return ms as f32;
        }
    }
    panic!("the row never reached 90 % of the way to rest");
}

#[test]
fn the_exit_reaches_ninety_percent_within_the_target() {
    let default = exit_90_ms(Timing::DEFAULT);
    let slow = exit_90_ms(Timing {
        exit_delay: 0.350,
        ..Timing::DEFAULT
    });
    let original = exit_90_ms(Timing {
        exit_delay: 0.350,
        out: 0.215,
        base_out: 0.344,
    });
    println!(
        "exit to 90 %: defaults ({:.0} ms grace, {:.0}/{:.0} ms out) = {:.0} ms; \
         350 ms grace = {:.0} ms; original 350/215/344 = {:.0} ms",
        Timing::DEFAULT.exit_delay * 1000.0,
        Timing::DEFAULT.out * 1000.0,
        Timing::DEFAULT.base_out * 1000.0,
        default,
        slow,
        original
    );
    assert!(
        default <= 300.0,
        "the default exit must reach 90 % within 300 ms, took {default} ms"
    );
    assert!(
        slow > default,
        "the old 350 ms grace is measurably slower ({slow} vs {default} ms)"
    );
    assert!(
        original > slow,
        "the original 215/344 ms curves are slower than the new 150/200 ({original} vs {slow} ms)"
    );
}

/// Count, over `cycles` leave/re-enter pairs, how many times the dock disarmed: a gap that fits
/// in the grace must never disarm, and a longer one must disarm exactly once per cycle (no
/// intermediate arm/disarm chatter).
fn flicker_cycles(timing: Timing, gap_ms: u32, cycles: usize) -> (usize, usize) {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_timing(timing));
    rt.frame(0.0);
    let x = g.item_center(7);
    let pill_y = g.headroom() + g.pill_h() / 2.0;
    // Enter through the pill, then climb to the very top of the surface: at the peak the band's
    // top edge is exactly y = 0, so this is where a real pointer jitters.
    rt.pointer_move(x, pill_y);
    rt.frame(1.0 / 60.0);
    settle_frames(&mut rt);
    rt.pointer_move(x, 0.5);
    rt.frame(0.001);
    assert_eq!(rt.state.pointer, Some(x), "the top edge is inside the band");

    let mut disarms = 0;
    let mut was_armed = true;
    for _ in 0..cycles {
        rt.pointer_leave();
        for _ in 0..gap_ms {
            rt.frame(0.001);
        }
        let armed = rt.state.pointer.is_some();
        if was_armed && !armed {
            disarms += 1;
        }
        // Re-enter from the top while the band is armed; after a disarm the top is outside the
        // rest region, so cross the pill first and then climb back to the edge.
        let y = if armed { 0.5 } else { pill_y };
        rt.pointer_move(x, y);
        rt.frame(0.001);
        if !armed {
            rt.pointer_move(x, 0.5);
            rt.frame(0.001);
        }
        was_armed = rt.state.pointer.is_some();
        assert!(was_armed, "the dock re-arms after {gap_ms} ms away");
    }
    (disarms, cycles)
}

#[test]
fn anti_flicker_holds_up_to_the_default_grace() {
    let mut first_unstable = None;
    for gap in (20..=200).step_by(20) {
        let (disarms, cycles) = flicker_cycles(Timing::DEFAULT, gap, 5);
        if disarms > 0 && first_unstable.is_none() {
            first_unstable = Some(gap);
        }
        // No chatter: either the grace covered the whole absence or each absence disarmed once.
        assert!(
            disarms == 0 || disarms == cycles,
            "{gap} ms produced {disarms} disarms in {cycles} cycles"
        );
        // A gap comfortably inside the grace (one 20 ms sample of margin) never disarms.
        if gap + 20 <= (Timing::DEFAULT.exit_delay * 1000.0) as u32 {
            assert_eq!(
                disarms,
                0,
                "{gap} ms is inside the {} ms grace but disarmed",
                Timing::DEFAULT.exit_delay * 1000.0
            );
        }
    }
    let (long, _) = flicker_cycles(Timing::DEFAULT, 200, 3);
    assert!(long > 0, "a 200 ms absence must outlast the 120 ms grace");
    println!(
        "anti-flicker: {} ms grace; 20..200 ms jitter, first unstable gap {:?} ms",
        Timing::DEFAULT.exit_delay * 1000.0,
        first_unstable
    );
}

#[test]
fn a_longer_grace_covers_the_worst_jitter() {
    let slow = Timing {
        exit_delay: 0.350,
        ..Timing::DEFAULT
    };
    for gap in (20..=200).step_by(20) {
        let (disarms, _) = flicker_cycles(slow, gap, 3);
        assert_eq!(disarms, 0, "{gap} ms disarmed inside the 350 ms grace");
    }
}

#[test]
fn the_exit_scenes_descend_from_the_peak_to_rest() {
    let mut dock = Dock::default();
    let mut seen = Vec::new();
    for ms in [0, 60, 120, 180, 240, 300] {
        let name = format!("dock-exit-{ms}");
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        let c = dock
            .capture
            .as_ref()
            .expect("the exit scene freezes a pose");
        assert_eq!(c.scales.len(), 15, "{name}: one scale per icon");
        seen.push((ms, c.scales[7], c.pill[2]));
    }
    let peak = dock.geometry.max_scale * dock.geometry.expansion;
    assert!(close(seen[0].1, peak), "t = 0 is still at the peak");
    assert!(close(seen[1].1, peak), "the 120 ms grace holds to 60 ms");
    for pair in seen.windows(2) {
        assert!(
            pair[1].1 <= pair[0].1 + 0.001,
            "the scale descends: {} ms {:.3} -> {} ms {:.3}",
            pair[0].0,
            pair[0].1,
            pair[1].0,
            pair[1].1
        );
        assert!(
            pair[1].2 <= pair[0].2 + 0.01,
            "the pill narrows with the row"
        );
    }
    assert!(
        close(seen[5].1, 1.0),
        "300 ms after leaving the row is at rest, got {:.3}",
        seen[5].1
    );
}

#[test]
fn the_glass_style_has_dark_and_light_tints_and_the_scenes_paint_them() {
    let dark_glass = theme::pill(true, Theme::Dark);
    let light_glass = theme::pill(true, Theme::Light);
    assert!(
        close(light_glass.a, 0.18),
        "light glass is white at 18 %, got {}",
        light_glass.a
    );
    assert!(
        close(light_glass.r, 1.0) && close(light_glass.g, 1.0) && close(light_glass.b, 1.0),
        "the light glass fill is white"
    );
    assert!(
        dark_glass.a > 0.2 && dark_glass.a < 0.8,
        "dark glass is translucent, got alpha {}",
        dark_glass.a
    );
    assert!(
        dark_glass.r < 0.5,
        "dark glass is a dark tint, not white: {dark_glass:?}"
    );
    assert_ne!(
        theme::pill(false, Theme::Dark),
        dark_glass,
        "the dark panel stays distinct from dark glass"
    );
    assert_ne!(
        theme::pill(false, Theme::Light),
        light_glass,
        "the light panel stays distinct from light glass"
    );
    assert!(
        close(theme::border(true, Theme::Light).a, 0.30),
        "the light glass hairline is white at 30 %"
    );
    assert_ne!(
        theme::border(true, Theme::Dark),
        theme::border(true, Theme::Light),
        "each glass variant has its own hairline"
    );

    // The opt-in glass and the light variants paint their own surfaces.
    let mut dock = Dock::default();
    for (name, theme, glass) in [
        ("dock-glass", Theme::Dark, true),
        ("dock-blur", Theme::Dark, true),
        ("dock-light", Theme::Light, false),
        ("dock-light-glass", Theme::Light, true),
    ] {
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        assert_eq!(dock.theme, theme, "{name} uses its theme");
        assert_eq!(dock.style.glass, glass, "{name} uses its glass setting");
        assert!(dock.backdrop, "{name} keeps the fixed snapshot backdrop");
    }
}

#[test]
fn the_tooltip_uses_the_dock_theme_and_glass_surface() {
    for (theme, glass) in [
        (Theme::Dark, false),
        (Theme::Light, false),
        (Theme::Dark, true),
        (Theme::Light, true),
    ] {
        let g = Geometry::from_icon_size(24.0, EXPANSION)
            .with_items(3)
            .with_tooltip(true);
        let mut style = Style::default();
        style.glass = glass;
        style.effects.mode = if glass {
            omn_config::EffectMode::Auto
        } else {
            omn_config::EffectMode::Opaque
        };
        let mut dock = Dock::new(g, Magnify::Full)
            .with_theme(theme)
            .with_style(style)
            .with_apps(apps::fixtures::apps(3));
        dock.settle(Some(g.item_center(1)));
        let mut rt = runtime(dock);
        rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, glass);
        rt.frame(0.0);
        let tip = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("dock-tooltip"))
            .expect("the tooltip is drawn");
        let expected = theme::pill(glass, theme);
        assert!(
            close(tip.fill.r, expected.r)
                && close(tip.fill.g, expected.g)
                && close(tip.fill.b, expected.b),
            "tooltip fill for {theme:?} glass={glass}: {:?} vs {expected:?}",
            tip.fill
        );
    }
}

#[test]
fn the_dock_view_resolves_each_effect_mode() {
    let render = |mode: omn_config::EffectMode, supported: bool| {
        let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
        let mut style = Style::default();
        style.glass = mode != omn_config::EffectMode::Opaque;
        style.effects = omn_config::SurfaceEffects {
            mode,
            blur_sigma: 24.0,
            ..omn_config::SurfaceEffects::dock_defaults()
        };
        let mut dock = Dock::new(g, Magnify::Full)
            .with_style(style)
            .with_apps(apps::fixtures::apps(3));
        dock.settle(None);
        let mut rt = runtime(dock);
        rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, supported);
        rt.frame(0.0);
        let elements = rt.elements();
        let pill = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("dock-pill"))
            .expect("pill");
        let underlay = elements
            .iter()
            .any(|e| e.key.as_deref() == Some("dock-simulated-backdrop"));
        (pill.backdrop_blur, pill.fill, underlay)
    };

    let (blur, fill, underlay) = render(omn_config::EffectMode::Auto, true);
    assert_eq!(blur, 0.0);
    assert_eq!(fill, theme::pill(true, Theme::Dark));
    assert!(!underlay);
    let (blur, fill, underlay) = render(omn_config::EffectMode::Auto, false);
    assert_eq!(blur, 0.0);
    assert_eq!(fill, theme::pill(false, Theme::Dark));
    assert!(!underlay);
    let (blur, fill, underlay) = render(omn_config::EffectMode::Compositor, false);
    assert_eq!(blur, 0.0);
    assert_eq!(fill, theme::pill(true, Theme::Dark));
    assert!(!underlay);
    let (blur, fill, underlay) = render(omn_config::EffectMode::Simulated, true);
    assert_eq!(blur, 24.0);
    assert_eq!(fill, theme::pill(true, Theme::Dark));
    assert!(underlay);
    let (blur, fill, underlay) = render(omn_config::EffectMode::Opaque, true);
    assert_eq!(blur, 0.0);
    assert_eq!(fill, theme::pill(false, Theme::Dark));
    assert!(!underlay);
}

#[test]
fn the_effect_preview_scenes_pin_simulated_and_opaque_modes() {
    let find = |name: &str| {
        previews::SCENES
            .iter()
            .find(|(scene_name, _)| *scene_name == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"))
    };
    for (name, mode, glass, opacity) in [
        ("dock-simulated", omn_config::EffectMode::Simulated, true, 0.72),
        ("dock-opaque", omn_config::EffectMode::Opaque, false, 0.92),
    ] {
        let mut dock = Dock::default();
        find(name)(&mut dock);
        assert_eq!(dock.style.effects.mode, mode, "{name}");
        assert_eq!(dock.style.glass, glass, "{name}");
        assert!(close(dock.style.effects.opacity, opacity), "{name}");
        assert!(dock.backdrop, "{name} keeps the fixed snapshot backdrop");
    }

    let mut dock = Dock::default();
    find("dock-simulated")(&mut dock);
    let mut rt = runtime(dock);
    rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, true);
    rt.frame(0.0);
    let elements = rt.elements();
    let pill = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("dock-pill"))
        .expect("the pill renders");
    assert_eq!(pill.backdrop_blur, 24.0);
    assert!(close(pill.fill.a, 0.72), "pill alpha {}", pill.fill.a);
    assert!(elements
        .iter()
        .any(|element| element.key.as_deref() == Some("dock-simulated-backdrop")));

    let mut dock = Dock::default();
    find("dock-opaque")(&mut dock);
    let mut rt = runtime(dock);
    rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, true);
    rt.frame(0.0);
    let elements = rt.elements();
    let pill = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("dock-pill"))
        .expect("the pill renders");
    assert_eq!(pill.backdrop_blur, 0.0);
    assert!(close(pill.fill.a, 0.92), "pill alpha {}", pill.fill.a);
    assert!(!elements
        .iter()
        .any(|element| element.key.as_deref() == Some("dock-simulated-backdrop")));
}

#[test]
fn every_scene_resizes_the_row() {
    for (name, scene) in previews::SCENES {
        let mut dock = Dock::default();
        scene(&mut dock);
        let n = dock.geometry.items;
        assert_eq!(dock.scales.len(), n, "{name}: one bell per icon");
        assert_eq!(dock.offsets.len(), n, "{name}: one offset per icon");
        assert_eq!(dock.slots.len(), n, "{name}: one target slot per icon");
    }
}

#[test]
fn every_scene_reserves_the_tooltip_headroom() {
    for (name, scene) in previews::SCENES {
        let mut dock = Dock::default();
        scene(&mut dock);
        assert!(
            close(dock.geometry.tooltip, TOOLTIP_HEADROOM),
            "{name}: the 36 pt allowance"
        );
        assert!(dock.tooltip, "{name}: the label is on with the headroom");
    }
    let mut dock = Dock::default();
    let scene = previews::SCENES
        .iter()
        .find(|(n, _)| *n == "dock-pointer-8")
        .map(|(_, scene)| *scene)
        .expect("the pointer scene");
    scene(&mut dock);
    assert!(
        close(dock.geometry.window_h(), 101.136),
        "the pointer scene is 36 taller"
    );
    assert!(
        close(dock.geometry.surface_w(), 571.8),
        "and no wider"
    );
}

#[test]
fn the_snapshot_scene_pins_the_pointer() {
    let mut dock = Dock::default();
    assert!(!dock.backdrop, "the live dock stays transparent");
    let scene = previews::SCENES
        .iter()
        .find(|(name, _)| *name == "dock-dark")
        .map(|(_, scene)| *scene)
        .expect("the dock-dark scene exists");
    scene(&mut dock);
    assert!(dock.backdrop, "the snapshot can read the headroom");
    assert!(dock.pointer.is_some(), "the scene pins a pointer");
    assert_eq!(dock.geometry.items, 15, "the default scene has 15 items");
    assert!(close(dock.scales[7].get(), dock.geometry.max_scale));
    assert!(close(
        dock.total_scale(7),
        dock.geometry.max_scale * dock.geometry.expansion
    ));
}

#[test]
fn the_end_scenes_do_not_clip() {
    let mut dock = Dock::default();
    for (name, focus) in [("dock-near-end", 1usize), ("dock-last", 14), ("dock-5", 2)] {
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        let g = dock.geometry;
        let pose = g.pose(Some(g.item_center(focus)), Magnify::Full);
        assert!(
            inside(pose.pill, g.surface_w(), g.window_h()),
            "{name} pill"
        );
        assert!(
            inside(pose.band, g.surface_w(), g.window_h()),
            "{name} band"
        );
    }
}

#[test]
fn a_headless_scene_settles_on_the_first_frame() {
    let g = Geometry::default();
    let spec = rune::AppSpec {
        scenes: previews::SCENES,
        ..rune::AppSpec::new("omn-dock", (g.surface_w(), g.window_h()), init, view)
    };
    let state = rune::tooling::initial_state(&spec, Some("dock-dark"));
    assert!(
        state.scales[7].get() > 2.0,
        "the scene left the curve at rest"
    );
    let mut rt = runtime(state);
    rt.frame(0.0);
    let (rect, _) = rt.presented("dock-item-7").expect("item 7 renders");
    assert!(rect[2] > g.icon * 2.0, "the scene's settled pose is drawn");
}

#[test]
fn the_sweep_covers_both_ends() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let first = g.item_center(0);
    let last = g.item_center(14);
    assert_eq!(
        sweep_x(0.0, first, last),
        Some(first),
        "starts on the first"
    );
    assert_eq!(
        sweep_x(SWEEP_HOLD - 0.001, first, last),
        Some(first),
        "holds on the first"
    );
    let mid = sweep_x(SWEEP_HOLD + SWEEP_SECONDS / 2.0, first, last).unwrap();
    assert!(
        close(mid, (first + last) / 2.0),
        "crosses through the middle"
    );
    assert_eq!(
        sweep_x(SWEEP_HOLD + SWEEP_SECONDS + 0.001, first, last),
        Some(last),
        "ends on the last"
    );
    assert_eq!(sweep_x(2.0 * SWEEP_HOLD + SWEEP_SECONDS, first, last), None);
}

// --- the pointer anchor: one continuous axis -------------------------------

/// The reference pointer row: 15 items at 24 pt with no ambient growth.
fn pointer_geometry() -> Geometry {
    Geometry::from_icon_size(24.0, Anchor::Pointer.ambient()).with_items(15)
}

fn display_centre(g: &Geometry) -> f32 {
    g.surface_w() / 2.0
}

/// The rest left edge of the first icon, in surface points.
fn first_item_left(g: &Geometry) -> f32 {
    g.item_rects()[0][0]
}

/// The rest right edge of the last icon, in surface points.
fn last_item_right(g: &Geometry) -> f32 {
    let r = g.item_rects()[g.items - 1];
    r[0] + r[2]
}

/// The settled pointer row for a pointer at `p`.
fn at(g: &Geometry, p: f32) -> Pose {
    g.pose_with(Some(p), Magnify::Full, Anchor::Pointer)
}

/// Simpson's rule, for checking the closed-form integral against the curve it integrates.
fn simpson(f: impl Fn(f32) -> f32, a: f32, b: f32, n: usize) -> f32 {
    let n = n + (n & 1);
    let h = (b - a) / n as f32;
    let mut sum = f(a) + f(b);
    for i in 1..n {
        sum += if i % 2 == 0 { 2.0 } else { 4.0 } * f(a + i as f32 * h);
    }
    sum * h / 3.0
}

#[test]
fn the_anchor_decides_the_ambient_growth() {
    assert!(close(Anchor::Center.ambient(), EXPANSION));
    assert!(close(Anchor::Pointer.ambient(), 1.0));
}

#[test]
fn the_closed_form_integral_matches_numerical_integration() {
    let g = pointer_geometry();
    for gain in [0.0, 0.25, 0.5, 1.0] {
        for x in [
            -200.0, -84.0, -60.0, -1.0, 0.0, 1.0, 24.0, 60.0, 84.0, 140.0,
        ] {
            let numeric = simpson(|t| g.curve_at(t, gain), 0.0, x, 20_000);
            let closed = g.warp(x, gain);
            assert!(
                (closed - numeric).abs() < 1e-3,
                "warp({x}, {gain}) = {closed} but the integral is {numeric}"
            );
        }
    }

    // The flat branch joins the cosine at `x = +/- L` with the same value and slope.
    let l = g.radius_slots * g.pitch();
    for gain in [0.0, 0.5, 1.0] {
        assert!(
            close(g.warp(-l, gain), -g.warp(l, gain)),
            "the integral is odd at the falloff edge"
        );
        let h = 1e-3;
        let slope = (g.warp(l + h, gain) - g.warp(l - h, gain)) / (2.0 * h);
        assert!(
            (slope - g.curve_at(l, gain)).abs() < 1e-2,
            "the slope at the edge is {slope}, the curve is {}",
            g.curve_at(l, gain)
        );
    }
}

#[test]
fn the_pointer_surface_is_the_rest_row_plus_the_whole_bell() {
    let g = pointer_geometry();
    assert!(
        close(g.expansion, 1.0),
        "the pointer row has no ambient growth"
    );
    assert!(close(g.peak(), 52.8), "peak is 24 * 2.2, got {}", g.peak());
    assert!(close(g.rise_max(), 6.336), "rise is 0.12 of the peak");
    assert!(
        close(g.headroom(), 28.136),
        "headroom from the pointwise peak"
    );
    assert!(close(g.window_h(), 65.136), "window is headroom + 37");
    assert!(
        close(g.pill_w(), 471.0),
        "the rest row is 471 in both modes"
    );
    assert!(
        close(g.side_growth(), 50.4),
        "the bell's area per side is A/2 * L, got {}",
        g.side_growth()
    );
    assert!(
        close(g.surface_w(), 571.8),
        "pointer surface {}",
        g.surface_w()
    );

    let c = display_centre(&g);
    let rest = g.pose_with(None, Magnify::Full, Anchor::Pointer);
    assert!(close(rest.pill[0], c - 235.5), "rest left c-235.5");
    assert!(
        close(rest.pill[0] + rest.pill[2], c + 235.5),
        "rest right c+235.5"
    );

    let centre = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    assert!(
        close(centre.surface_w(), 613.848),
        "the centred surface is unchanged"
    );
    assert!(g.window_h() < centre.window_h());
    assert!(g.surface_w() < centre.surface_w());
}

#[test]
fn the_full_bell_borders_are_constant_for_any_pointer() {
    let g = pointer_geometry();
    let c = display_centre(&g);
    let rest = g.pill_rect();
    let content_left = rest[0] + g.pad_x;
    let content_right = rest[0] + rest[2] - g.pad_x;
    let mut p = content_left + g.reach();
    let mut samples = 0;
    while p <= content_right - g.reach() + 1e-3 {
        let pose = at(&g, p);
        assert!(
            pose.pill[0].abs() < 1e-3,
            "left at {p} is {}, not 0",
            pose.pill[0]
        );
        assert!(
            (pose.pill[0] + pose.pill[2] - g.surface_w()).abs() < 1e-3,
            "right at {p} is {}, not {}",
            pose.pill[0] + pose.pill[2],
            g.surface_w()
        );
        assert!(
            (pose.pill[2] - g.surface_w()).abs() < 1e-3,
            "width at {p} is {}",
            pose.pill[2]
        );
        samples += 1;
        p += 0.25;
    }
    assert!(samples > 990, "the sweep covers the whole full-bell zone");

    // The two borders are the whole bell apart, so the pill fills the surface exactly there:
    // the total growth is 2 * 50.4 = 100.8.
    assert!(close(c - g.surface_w() / 2.0, 0.0));
    assert!(close(c + g.surface_w() / 2.0, g.surface_w()));
    assert!(close(g.surface_w() - g.pill_w(), 100.8));
}

#[test]
fn the_truncated_ends_contract_the_near_border() {
    let g = pointer_geometry();
    let c = display_centre(&g);
    // (index, left, right, width), relative to the display centre.
    let table = [
        (0usize, -249.66072, 285.90005, 535.5608),
        (1, -275.49796, 285.90005, 561.398),
        (2, -285.33725, 285.90005, 571.2373),
        (3, -285.9, 285.90005, 571.80005),
        (7, -285.9, 285.90005, 571.80005),
        (9, -285.9, 285.90005, 571.80005),
        (12, -285.9, 285.90005, 571.80005),
        (13, -285.9, 285.90005, 571.80005),
        (14, -285.9, 282.0043, 567.9043),
    ];
    for (i, left, right, width) in table {
        let pose = at(&g, g.item_center(i));
        assert!(
            (pose.pill[0] - c - left).abs() < 0.01,
            "item {}: left {} vs {left}",
            i + 1,
            pose.pill[0] - c
        );
        assert!(
            (pose.pill[0] + pose.pill[2] - c - right).abs() < 0.01,
            "item {}: right {} vs {right}",
            i + 1,
            pose.pill[0] + pose.pill[2] - c
        );
        assert!(
            (pose.pill[2] - width).abs() < 0.01,
            "item {}: width {} vs {width}",
            i + 1,
            pose.pill[2]
        );
    }

    // The near border contracts monotonically toward an end, on both sides.
    let lefts: Vec<f32> = (0..=7).map(|i| at(&g, g.item_center(i)).pill[0]).collect();
    for pair in lefts.windows(2) {
        assert!(
            pair[1] <= pair[0] + 1e-3,
            "the left border contracts toward the end: {} -> {}",
            pair[0],
            pair[1]
        );
    }
    let rights: Vec<f32> = (7..=14)
        .map(|i| {
            let pose = at(&g, g.item_center(i));
            pose.pill[0] + pose.pill[2]
        })
        .collect();
    for pair in rights.windows(2) {
        assert!(
            pair[1] <= pair[0] + 1e-3,
            "the right border contracts toward the end: {} -> {}",
            pair[0],
            pair[1]
        );
    }

    // A pure function of the pointer: inside a slot, a 0.37 pt move still moves the border.
    let base = g.item_center(0);
    let a = at(&g, base).pill[0];
    let b = at(&g, base + 0.37).pill[0];
    assert!(
        b <= a + 1e-4,
        "the border follows the pointer inside a slot"
    );
}

#[test]
fn the_point_under_the_pointer_keeps_its_screen_position() {
    let g = pointer_geometry();
    let rest = g.item_rects();
    for gain in [0.0, 0.5, 1.0] {
        assert!(close(g.warp(0.0, gain), 0.0), "X(p) = p for every gain");
    }

    let mut p = first_item_left(&g);
    while p <= last_item_right(&g) {
        let pose = at(&g, p);
        if let Some(k) = rest
            .iter()
            .position(|r| p >= r[0] - 1e-3 && p <= r[0] + r[2] + 1e-3)
        {
            let [centre, width] = pose.slots[k];
            assert!(
                p >= centre - width / 2.0 - 1e-3 && p <= centre + width / 2.0 + 1e-3,
                "the rest point {p} left its drawn item {k}: {centre} +/- {width}"
            );
        } else if let Some(k) = rest
            .windows(2)
            .position(|w| p > w[0][0] + w[0][2] && p < w[1][0])
        {
            let right = pose.slots[k][0] + pose.slots[k][1] / 2.0;
            let left = pose.slots[k + 1][0] - pose.slots[k + 1][1] / 2.0;
            assert!(
                p >= right - 1e-3 && p <= left + 1e-3,
                "the rest point {p} left the drawn gap after item {k}"
            );
        }
        p += 0.5;
    }
}

#[test]
fn the_border_sweep_is_monotone_with_no_inversions() {
    let g = pointer_geometry();
    let rest = g.pill_rect();
    let first = rest[0] + g.pad_x;
    let last = rest[0] + rest[2] - g.pad_x;
    let step = 0.1;
    let mut p = first;
    let mut previous = at(&g, p).pill;
    let mut max_left = 0.0f32;
    let mut max_right = 0.0f32;
    while p + step <= last {
        p += step;
        let pill = at(&g, p).pill;
        let dl = pill[0] - previous[0];
        let dr = (pill[0] + pill[2]) - (previous[0] + previous[2]);
        assert!(dl <= 1e-3, "the left border moves right at {p}: {dl}");
        assert!(dr <= 1e-3, "the right border moves right at {p}: {dr}");
        max_left = max_left.max(-dl / step);
        max_right = max_right.max(-dr / step);
        previous = pill;
    }

    // The bell is wider than one slot, so at the very ends its flank straddles a border and
    // that border sweeps out at `max_scale - 1 = 1.2x` the pointer. Inside (and across every
    // item boundary) it is still. The exact 1x bound only holds for `max_scale <= 2`; this is
    // the documented waiver: monotone, zero sign changes, and <= 1.2x.
    assert!(
        max_left > 1.0,
        "the ends reach the peak speed, got {max_left}"
    );
    assert!(
        max_right > 1.0,
        "the ends reach the peak speed, got {max_right}"
    );
    assert!(
        max_left <= g.max_scale - 1.0 + 1e-3,
        "left speed {max_left}"
    );
    assert!(
        max_right <= g.max_scale - 1.0 + 1e-3,
        "right speed {max_right}"
    );

    // In the full bell both borders hold: between two centres and 0.05..0.95 inside one.
    for focus in [3usize, 7, 11] {
        let mid = g.item_center(focus);
        let a = at(&g, mid + 0.05).pill;
        let b = at(&g, mid + 0.95).pill;
        assert!(
            close(a[0], b[0]) && close(a[2], b[2]),
            "the borders hold across item {}",
            focus + 1
        );
    }
}

#[test]
fn the_bell_widens_every_gap_and_no_icon_overlaps() {
    let g = pointer_geometry();
    let first = first_item_left(&g);
    let last = last_item_right(&g);
    let mut p = first;
    let mut min_gap = f32::MAX;
    let mut max_gap = 0.0f32;
    let mut min_width = f32::MAX;
    let mut max_width = 0.0f32;
    while p <= last {
        let pose = at(&g, p);
        let mut previous: Option<[f32; 2]> = None;
        for (i, slot) in pose.slots.iter().enumerate() {
            let [centre, width] = *slot;
            assert!(width > 0.0, "item {i} has no width at {p}");
            min_width = min_width.min(width);
            max_width = max_width.max(width);
            if let Some([prev_centre, prev_width]) = previous {
                assert!(centre > prev_centre, "the centres increase at {p}");
                let gap = (centre - width / 2.0) - (prev_centre + prev_width / 2.0);
                assert!(
                    gap >= g.gap - 1e-3,
                    "the gap after item {i} is {gap}, below the rest gap, at {p}"
                );
                assert!(
                    gap <= g.gap * g.max_scale + 1e-3,
                    "the gap after item {i} is {gap}, above the peak, at {p}"
                );
                min_gap = min_gap.min(gap);
                max_gap = max_gap.max(gap);
            }
            previous = Some([centre, width]);
        }
        p += 0.25;
    }
    assert!(
        close(min_gap, g.gap),
        "the gaps never shrink below 4: {min_gap}"
    );
    assert!(
        max_gap > 8.79 && max_gap < 8.80,
        "the peak gap is ~8.8, got {max_gap}"
    );
    assert!(close(min_width, g.icon), "the ends stay at the rest 24");
    // The mapped width is the interval average of the bell, so its peak is 52.32, just under
    // the 52.8 pointwise peak.
    assert!(
        max_width > 52.3 && max_width < 52.33,
        "peak width {max_width}"
    );
    assert!(max_width < g.peak());
}

#[test]
fn the_pointer_row_fits_its_surface_at_every_size_and_count() {
    for size in [24.0f32, 32.0] {
        for items in [5usize, 15, 30] {
            let g = Geometry::from_icon_size(size, Anchor::Pointer.ambient()).with_items(items);
            assert!(close(g.surface_w(), g.pill_w() + 2.0 * g.side_growth()));
            let mut p = 0.0;
            while p <= g.surface_w() {
                let pose = at(&g, p);
                assert!(
                    inside(pose.pill, g.surface_w(), g.window_h()),
                    "{size}/{items}: the pill at {p} fits: {:?}",
                    pose.pill
                );
                assert!(
                    inside(pose.band, g.surface_w(), g.window_h()),
                    "{size}/{items}: the band at {p} fits: {:?}",
                    pose.band
                );
                assert!(
                    inside(pose.settings, g.surface_w(), g.window_h()),
                    "{size}/{items}: the settings icon at {p} fits: {:?}",
                    pose.settings
                );
                let mut previous: Option<[f32; 2]> = None;
                for slot in &pose.slots {
                    if let Some([pc, pw]) = previous {
                        assert!(
                            slot[0] - slot[1] / 2.0 >= pc + pw / 2.0 - 1e-3,
                            "{size}/{items}: icons overlap at {p}"
                        );
                    }
                    previous = Some(*slot);
                }
                p += 0.5;
            }
            // The entry at either end and at the centre: the truncated and full bells.
            for focus in [0, items / 2, items - 1] {
                let pose = at(&g, g.item_center(focus));
                assert!(inside(pose.pill, g.surface_w(), g.window_h()));
                assert!(pose.pill[2] <= g.surface_w() + 1e-3);
                assert!(
                    pose.pill[2] >= g.pill_w() - 1e-3,
                    "the bell never narrows the row"
                );
            }
            // Rest is the same row in both anchors.
            let centre = Geometry::from_icon_size(size, EXPANSION).with_items(items);
            assert!(close(g.pill_w(), centre.pill_w()));
            assert!(close(g.pill_rect()[1], g.headroom()));
        }
    }
}

#[test]
fn the_gain_ramps_the_entry_and_exit_without_a_jump() {
    let dt = 1.0 / 60.0;
    let g = pointer_geometry();
    for p in [g.item_center(0), g.item_center(7), g.item_center(14)] {
        let mut dock = Dock::new(g, Magnify::Full).with_anchor(Anchor::Pointer);
        let rest = g.pill_rect();
        assert!(
            close(dock.pill.get()[2], rest[2]),
            "the dock starts at rest"
        );

        dock.move_pointer(p);
        // The frame that starts the ramp is still at rest: the entry never jumps.
        assert!(
            close(dock.pill.get()[0], rest[0]) && close(dock.pill.get()[2], rest[2]),
            "the move does not snap the row open"
        );

        let t0 = 10.0;
        dock.advance(t0);
        let target = at(&g, p).pill;
        let mut previous = dock.pill.get();
        for k in 1..=12 {
            dock.advance(t0 + k as f64 * dt);
            let pill = dock.pill.get();
            assert!(
                (pill[0] - previous[0]).abs() <= 10.0
                    && ((pill[0] + pill[2]) - (previous[0] + previous[2])).abs() <= 10.0,
                "the entry jumps at frame {k}: {previous:?} -> {pill:?}"
            );
            assert!(pill[0] <= previous[0] + 1e-3, "the left border reverses");
            assert!(
                pill[0] + pill[2] >= previous[0] + previous[2] - 1e-3,
                "the right border reverses"
            );
            assert!(
                pill[0] >= target[0] - 1e-3 && pill[0] + pill[2] <= target[0] + target[2] + 1e-3,
                "the entry overshoots at frame {k}"
            );
            previous = pill;
        }
        assert!(close(dock.gain, 1.0), "the entry lands after 150 ms");
        let landed = dock.pill.get();
        assert!(
            close(landed[0], target[0]) && close(landed[2], target[2]),
            "the settled pose: {landed:?} vs {target:?}"
        );

        // The exit: the first frame still holds the peak, then the row contracts monotonically.
        dock.rest();
        assert!(close(dock.gain, 1.0), "leaving does not snap the row shut");
        dock.advance(t0 + 1.0);
        previous = dock.pill.get();
        for k in 1..=12 {
            dock.advance(t0 + 1.0 + k as f64 * dt);
            let pill = dock.pill.get();
            assert!(
                pill[0] >= previous[0] - 1e-3,
                "the left border reverses on exit"
            );
            assert!(
                pill[0] + pill[2] <= previous[0] + previous[2] + 1e-3,
                "the right border reverses on exit"
            );
            assert!(
                (pill[0] - previous[0]).abs() <= 10.0
                    && ((pill[0] + pill[2]) - (previous[0] + previous[2])).abs() <= 10.0,
                "the exit jumps at frame {k}"
            );
            previous = pill;
        }
        assert!(close(dock.gain, 0.0), "the exit lands after 150 ms");
        let back = dock.pill.get();
        assert!(
            close(back[0], rest[0]) && close(back[2], rest[2]),
            "back to rest: {back:?} vs {rest:?}"
        );
    }
}

#[test]
fn the_pointer_input_region_follows_the_live_geometry() {
    let g = pointer_geometry();
    let mut rt = runtime(Dock::new(g, Magnify::Full).with_anchor(Anchor::Pointer));
    rt.frame(0.0);
    let rest = rt.presented("dock-pill").expect("the pill renders").0;
    assert_eq!(
        rt.hit_regions(),
        &[[rest[0], rest[1], rest[0] + rest[2], rest[1] + rest[3]]],
        "at rest the band is the pill"
    );

    let p = g.item_center(7) + 6.0;
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(p, y);
    let mut t = 0.0;
    for _ in 0..12 {
        t += 1.0 / 60.0;
        rt.state.advance(t);
        rt.frame(1.0 / 60.0);
        let band = rt.presented("dock-band").expect("the band renders").0;
        assert_eq!(rt.hit_regions().len(), 1, "one band region");
        let r = rt.hit_regions()[0];
        assert!(
            close(r[0], band[0])
                && close(r[1], band[1])
                && close(r[2], band[0] + band[2])
                && close(r[3], band[1] + band[3]),
            "the input region is the drawn band"
        );
        assert!(
            r[0] >= -0.01 && r[2] <= g.surface_w() + 0.01,
            "the region stays inside the pointer surface"
        );
        assert!(
            r[0] <= p + 0.01 && r[2] >= p - 0.01,
            "the pointer stays armed while the row opens"
        );
    }
    assert!(close(rt.state.gain, 1.0), "the entry ran to the peak");
}

/// The rejected rule, kept as a measurement: widths sampled at each icon's *centre* and the
/// growth split by the pointer's position inside a slot. It is what made the pill slide back
/// and forth while the pointer crossed the full bell.
fn rejected_sampled_pill(g: &Geometry, p: f32) -> [f32; 4] {
    let widths: Vec<f32> = (0..g.items).map(|i| g.icon * g.bell_at(p, i)).collect();
    let (k, f) = g.anchor_at(p);
    let growth = |i: usize| widths[i] - g.icon;
    let total: f32 = (0..g.items).map(growth).sum();
    let left_growth: f32 = (0..k).map(growth).sum::<f32>() + f * growth(k);
    let rest = g.pill_rect();
    let left = rest[0] - left_growth;
    let right = rest[0] + rest[2] + (total - left_growth);
    [left, rest[1], right - left, rest[3]]
}

/// Simulated 400 pt/s pointer at 60 fps across the full bell; returns the bounds of the
/// frame-to-frame border motion and the sign changes of the right border.
fn judder(g: &Geometry, pill: impl Fn(&Geometry, f32) -> [f32; 4]) -> (f32, f32, u32) {
    let step = 400.0 / 60.0;
    let first = first_item_left(g) + g.reach();
    let last = last_item_right(g) - g.reach();
    let mut p = first;
    let mut previous = pill(g, p);
    let (mut max_left, mut max_right) = (0.0f32, 0.0f32);
    let mut changes = 0u32;
    let mut previous_sign = 0i32;
    while p + step <= last {
        p += step;
        let current = pill(g, p);
        let dl = current[0] - previous[0];
        let dr = (current[0] + current[2]) - (previous[0] + previous[2]);
        max_left = max_left.max(dl.abs());
        max_right = max_right.max(dr.abs());
        let sign = if dr > 1e-4 {
            1
        } else if dr < -1e-4 {
            -1
        } else {
            0
        };
        if sign != 0 && previous_sign != 0 && sign != previous_sign {
            changes += 1;
        }
        if sign != 0 {
            previous_sign = sign;
        }
        previous = current;
    }
    (max_left, max_right, changes)
}

#[test]
fn the_mapped_pointer_crosses_without_judder() {
    let g = pointer_geometry();
    let (left, right, changes) = judder(&g, |g, p| at(g, p).pill);
    assert!(
        left < 1e-3 && right < 1e-3,
        "the full-bell borders are still: {left}/{right} pt/frame"
    );
    assert_eq!(changes, 0, "the right border never reverses");

    // The rejected sampled rule moved the pill by several points per frame in the same zone,
    // which is the visible sarandeo that retired it.
    let (old_left, old_right, old_changes) = judder(&g, rejected_sampled_pill);
    assert!(
        old_right > 4.0 && old_left > 4.0,
        "the sampled rule juddered: {old_left}/{old_right} pt/frame"
    );
    assert!(
        old_changes >= 16,
        "the sampled rule reversed {old_changes} times"
    );
}

#[test]
fn the_pointer_scenes_pin_the_reference_pose() {
    let mut dock = Dock::default();
    let c = display_centre(&pointer_geometry());
    let table = [
        ("dock-pointer-8", 8, -285.9, 285.90005, 571.80005),
        ("dock-pointer-5", 5, -285.9, 285.90005, 571.80005),
        ("dock-pointer-3", 3, -285.33725, 285.90005, 571.2373),
        ("dock-pointer-2", 2, -275.49796, 285.90005, 561.398),
        ("dock-pointer-1", 1, -249.66072, 285.90005, 535.5608),
        ("dock-pointer-15", 15, -285.9, 282.0043, 567.9043),
        ("dock-pointer-14", 14, -285.9, 285.90005, 571.80005),
        ("dock-pointer-13", 13, -285.9, 285.90005, 571.80005),
    ];
    for (name, number, left, right, width) in table {
        let scene = previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"));
        scene(&mut dock);
        assert_eq!(dock.anchor, Anchor::Pointer, "{name}: the pointer anchor");
        assert!(dock.backdrop, "{name}: the fixed backdrop");
        assert!(close(dock.geometry.expansion, 1.0), "{name}: no ambient");
        assert_eq!(dock.geometry.items, 15, "{name}: 15 items");
        assert!(
            close(dock.geometry.surface_w(), 571.8),
            "{name}: the pointer surface"
        );
        assert_eq!(
            dock.pointer,
            Some(dock.item_center(number - 1)),
            "{name}: pinned on item {number}"
        );
        let pill = dock.pill.get();
        assert!(
            close(pill[0] - c, left)
                && close(pill[0] + pill[2] - c, right)
                && close(pill[2], width),
            "{name}: {}..{} width {} vs {left}..{right} width {width}",
            pill[0] - c,
            pill[0] + pill[2] - c,
            pill[2]
        );
    }
}

#[test]
fn the_pointer_poll_sleeps_at_rest_and_wakes_only_while_ramping() {
    let g = pointer_geometry();
    let mut dock = Dock::new(g, Magnify::Full).with_anchor(Anchor::Pointer);
    let mut tx = Tx::default();
    assert!(!poll(&mut dock, 0.0, &mut tx), "rest needs no frames");

    dock.move_pointer(dock.item_center(7));
    assert!(
        poll(&mut dock, 0.0, &mut tx),
        "the entry asks for its first frame"
    );
    let mut t = 0.0;
    while dock.ramp.is_some() {
        t += 1.0 / 60.0;
        assert!(poll(&mut dock, t, &mut tx), "the entry asks for frames");
    }
    assert!(close(dock.gain, 1.0), "the entry lands at the peak");
    assert!(
        !poll(&mut dock, t + 1.0, &mut tx),
        "the settled row needs no frames"
    );

    dock.rest();
    assert!(
        poll(&mut dock, t + 2.0, &mut tx),
        "the exit asks for its first frame"
    );
    while dock.ramp.is_some() {
        t += 1.0 / 60.0;
        assert!(
            poll(&mut dock, t + 2.0, &mut tx),
            "the exit asks for frames"
        );
    }
    assert!(close(dock.gain, 0.0), "the exit lands at rest");
    assert!(
        !poll(&mut dock, t + 3.0, &mut tx),
        "back at rest, the poll is quiet"
    );
}

// --- the drawn row ---------------------------------------------------------

#[test]
fn a_real_icon_draws_in_its_slot_and_a_missing_one_falls_back() {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(2);
    let mut entries = (*apps::fixtures::apps(1)).clone();
    entries.push(apps::Entry {
        id: "gone".into(),
        name: "Gone".into(),
        class: None,
        desktop: None,
        stem: None,
        icon_name: None,
        exec: None,
        cmd: None,
        pin_id: "gone".into(),
        pin_cmd: None,
        pinned: false,
        icon: apps::IconSource::Missing,
    });
    let mut dock = Dock::new(g, Magnify::Full)
        .with_scale(2.0)
        .with_apps(std::sync::Arc::new(entries));
    dock.load_icons_blocking();
    assert!(
        dock.icons.get(0).is_some_and(|icon| icon.is_ready()),
        "the fixture SVG decodes"
    );
    assert!(dock.icons.get(1).is_none(), "a missing icon has no image");
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(rt.presented("dock-item-0").is_some());
    assert!(rt.presented("dock-item-1").is_some());
    assert!(
        rt.presented("dock-label-0").is_none(),
        "the real icon draws no label"
    );
    assert!(
        rt.presented("dock-label-1").is_some(),
        "the missing icon keeps its labelled glyph"
    );
}

/// The raster must not be smaller than the box the magnified square draws into: an SVG decoded at
/// the rest size is upscaled by `MAX_SCALE * EXPANSION` and softens under the pointer.
#[test]
fn icons_decode_at_the_drawn_peak() {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(1);
    let mut dock = Dock::new(g, Magnify::Full)
        .with_scale(2.0)
        .with_apps(apps::fixtures::apps(1));
    dock.load_icons_blocking();
    let image = dock.icons.get(0).expect("the fixture SVG decodes");
    let peak = (g.peak() * 2.0).ceil() as u32;
    assert_eq!(
        image.size(),
        Some([peak, peak]),
        "the icon decodes at the peak it is drawn at, display scale included"
    );
}

/// A huge icon and a dense display would otherwise decode at 710 px per slot; the raster stops at
/// 256 px so the 60-pin cap keeps its byte budget.
#[test]
fn a_huge_icon_caps_its_raster() {
    let g = Geometry::from_icon_size(96.0, Anchor::Center.ambient()).with_items(1);
    let mut dock = Dock::new(g, Magnify::Full)
        .with_scale(3.0)
        .with_apps(apps::fixtures::apps(1));
    dock.load_icons_blocking();
    let image = dock.icons.get(0).expect("the fixture SVG decodes");
    assert_eq!(image.size(), Some([256, 256]));
}

#[test]
fn the_slot_holds_still_while_the_icon_decodes() {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(2);
    let dock = Dock::new(g, Magnify::Full)
        .with_scale(2.0)
        .with_apps(apps::fixtures::apps(2));
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let before = rt
        .presented("dock-item-0")
        .expect("item 0 renders before the decode")
        .0;
    rt.state.load_icons_blocking();
    rt.frame(1.0 / 60.0);
    let after = rt
        .presented("dock-item-0")
        .expect("item 0 renders after the decode")
        .0;
    assert_eq!(before, after, "the icon draws inside its unchanged slot");
}

/// The dot belongs to its icon: on every frame of the spread its centre must be the icon's
/// centre. A dot that reads the settled pose and lands at once leaves its icon behind.
#[test]
fn a_dot_stays_welded_to_its_icon_through_the_spread() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.set_windows(vec![a_window("1", "fixture-b")]);
    let mut rt = runtime(dock);
    rt.frame(0.0);

    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(g.item_center(0), y);
    settle_frames(&mut rt);

    // A jump from the left icon to the right one slides every icon across the row. The dot has
    // to ride its own icon's centre on each frame, not jump to where the icon will land.
    rt.pointer_move(g.item_center(2), y);
    for frame in 0..8 {
        rt.frame(1.0 / 60.0);
        let icon = rt.presented("dock-item-1").expect("the icon").0;
        let dot = rt.presented("dock-dot-1").expect("the dot").0;
        let icon_x = icon[0] + icon[2] / 2.0;
        let dot_x = dot[0] + dot[2] / 2.0;
        assert!(
            close(dot_x, icon_x),
            "frame {frame}: the dot centre {dot_x} left its icon centre {icon_x}"
        );
    }
    settle_frames(&mut rt);
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    let dot = rt.presented("dock-dot-1").expect("the dot").0;
    let settled = g.pose(Some(g.item_center(2)), Magnify::Full).slots[1][0];
    assert!(
        close(dot[0] + dot[2] / 2.0, icon[0] + icon[2] / 2.0),
        "the dot lands with its icon"
    );
    // The bound offset snaps to a device pixel, exactly like the icon's own slide, so the pair
    // can sit up to half a point off the raw pose and still be one piece.
    assert!(
        (dot[0] + dot[2] / 2.0 - settled).abs() <= 0.5,
        "the dot lands at the settled slot's centre"
    );
    assert!(
        close(dot[1] + dot[3] / 2.0, dot_centre_y(g)),
        "the dot stays in its strip and never rises"
    );
}

#[test]
fn a_window_draws_one_dot_under_its_entry_and_none_under_the_others() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.set_windows(vec![a_window("1", "fixture-a")]);
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(rt.presented("dock-dot-0").is_some());
    assert!(rt.presented("dock-dot-1").is_none());

    let mut no_dots = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    no_dots.set_windows(vec![a_window("1", "fixture-a")]);
    no_dots.dots = false;
    let mut rt = runtime(no_dots);
    rt.frame(0.0);
    assert!(rt.presented("dock-dot-0").is_none());
}

#[test]
fn the_hovered_icon_shows_its_name_above_the_peak_and_tooltip_off_hides_it() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.item_center(1)));
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let (label, _) = rt.presented("dock-tooltip").expect("the label");
    let icon = rt.presented("dock-item-1").unwrap().0;
    assert!(
        label[1] + label[3] <= icon[1] + 0.01,
        "the label clears the icon"
    );
    assert!(inside(label, g.surface_w(), g.window_h()));

    let plain = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut off = Dock::new(plain, Magnify::Full).with_apps(apps::fixtures::apps(3));
    off.settle(Some(off.item_center(1)));
    let mut rt = runtime(off);
    rt.frame(0.0);
    assert!(rt.presented("dock-tooltip").is_none());
}

/// The label's bubble must sit exactly over the icon it names: its centre is that icon's
/// presented centre, on every frame of the spread.
fn assert_label_welded(rt: &Runtime<Dock>, item: usize, frame: usize) {
    let icon = rt
        .presented(&format!("dock-item-{item}"))
        .expect("the icon")
        .0;
    let bubble = rt.presented("dock-tooltip").expect("the label").0;
    let icon_x = icon[0] + icon[2] / 2.0;
    let label_x = bubble[0] + bubble[2] / 2.0;
    assert!(
        close(label_x, icon_x),
        "frame {frame}: the label centre {label_x} left its icon centre {icon_x}"
    );
}

#[test]
fn the_hover_label_stays_welded_to_its_icon_through_the_spread() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.item_center(1)));
    let mut rt = runtime(dock);
    rt.frame(0.0);

    // A move inside slot 1 is live-only: the view never re-runs, so only a bound label can
    // follow the peak as it slides with the pointer.
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(g.item_center(1) + g.icon * 0.25, y);
    for frame in 0..6 {
        rt.frame(1.0 / 60.0);
        assert_label_welded(&rt, 1, frame);
    }
    settle_frames(&mut rt);
    assert_label_welded(&rt, 1, 6);

    // Crossing to the third icon re-runs the view and spreads the row: the label must ride its
    // own icon instead of landing at once where that icon will end up.
    rt.pointer_move(g.item_center(2), y);
    for frame in 7..15 {
        rt.frame(1.0 / 60.0);
        assert_label_welded(&rt, 2, frame);
    }
    settle_frames(&mut rt);
    assert_label_welded(&rt, 2, 15);
}

/// The label is one bubble: a card with the point folded into its outline, centred on its icon
/// and stopping one tip gap above the icon's drawn top.
#[test]
fn the_hover_label_is_one_ring_that_points_at_its_icon() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.item_center(1)));
    let mut rt = runtime(dock);
    rt.frame(0.0);

    let card = rt.presented("dock-tooltip").expect("the label").0;
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    assert!(
        close(card[3], TOOLTIP_H),
        "the box keeps the card's height; the point is part of its silhouette"
    );
    assert!(
        rt.presented("dock-tooltip-arrow").is_none(),
        "no second widget is drawn under the card"
    );

    // The silhouette is built from the card's laid-out width, so the point sits on the card's
    // centre — and the card is welded to the icon's centre.
    let bubble = view::tooltip_bubble(card[2]);
    assert!(
        close(card[0] + bubble.arrow, icon[0] + icon[2] / 2.0),
        "the point hangs under its icon"
    );
    assert!(
        close(bubble.card_h + bubble.tail_h, TOOLTIP_BOX_H),
        "the point fills the strip between the card and the tip"
    );
    // The tail is larger than the measured AGS reference (a 50x27 viewBox drawn at 12 px: 11.52
    // wide, 6.34 tall) at 16 x 9, tucked 2 pt and cut where the card's bottom edge meets it: the
    // exposed part keeps the triangle's slope, so only its base shrinks with the tuck.
    assert!(
        close(bubble.tail_h, 7.0),
        "the exposed depth is the triangle's own less the tuck"
    );
    assert!(
        close(bubble.half_base * 2.0, 12.44),
        "the tail is about 12.44 pt across where the card's bottom edge cuts it"
    );
    assert!(
        close(
            bubble.half_base / bubble.tail_h,
            TOOLTIP_ARROW_W / 2.0 / TOOLTIP_ARROW_H
        ),
        "the point keeps the reference triangle's slope"
    );
    assert!(
        card[1] >= 1.0,
        "the taller tail keeps the bubble at least a point below the surface top"
    );
    let tip_bottom = card[1] + TOOLTIP_BOX_H;
    let icon_top = icon[1];
    // The icon rect is snapped to a whole point, so allow a quarter point of slack.
    assert!(
        (tip_bottom - (icon_top - TOOLTIP_TIP_GAP)).abs() < 0.25,
        "the tip {tip_bottom} must land one tip gap above the peak {icon_top}"
    );
}

/// Holding Ctrl keeps the row at rest and pulls the hover label down to the rest icon, instead of
/// leaving it where a magnified peak would have reached.
#[test]
fn the_frozen_hover_label_sits_on_the_rest_icon_not_the_peak() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;
    hold_ctrl(&mut rt, true);
    rt.pointer_move(g.item_center(1), y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.magnify_frozen, "Ctrl freezes magnification");
    let card = rt.presented("dock-tooltip").expect("the label").0;
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    assert!(close(icon[2], g.icon), "the icon rests under Ctrl");
    let tip_bottom = card[1] + TOOLTIP_BOX_H;
    assert!(
        (tip_bottom - (icon[1] - TOOLTIP_TIP_GAP)).abs() < 0.25,
        "the tip {tip_bottom} must land one tip gap above the rest top {}",
        icon[1]
    );
    assert!(inside(card, g.surface_w(), g.window_h()));
}

/// The card owns the air above its icon: while the row is frozen the label stays hidden, and the
/// magnified pose survives the pointer leaving for the card.
#[test]
fn the_hover_label_hides_and_the_row_holds_while_the_menu_is_open() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.item_center(1)));
    dock.menu_open = true; // what `open_menu` does once the card's handle shows
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(
        rt.presented("dock-tooltip").is_none(),
        "the label would sit in the card's place"
    );
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    assert!(icon[2] > g.icon * 1.1, "the frozen row is still magnified");

    // The pointer leaves for the card. The held leave must not collapse the row under it.
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(g.item_center(1), y);
    rt.pointer_leave();
    settle_frames(&mut rt);
    assert_eq!(
        rt.state.pointer,
        Some(g.item_center(1)),
        "the row is frozen"
    );
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    assert!(icon[2] > g.icon * 1.1, "and stays magnified");
    assert!(rt.presented("dock-tooltip").is_none(), "still no label");
}

#[test]
fn the_hover_label_text_is_slightly_larger_than_the_menu_body() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.item_center(1)));
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let label = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dock-tooltip-name"))
        .expect("the hover label draws its name");
    let style = label.text_style.expect("the label has a resolved style");
    assert_eq!(style.size, 12.0);
    assert_eq!(style.weight, 500.0);
}

/// The text the hover label draws, read from the tree the last frame presented.
fn tooltip_name(rt: &Runtime<Dock>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dock-tooltip-name"))
        .and_then(|e| e.text)
}

#[test]
fn the_hover_label_follows_the_pointer_and_leaves_with_it() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert_eq!(tooltip_name(&rt), None, "at rest there is no label");

    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(g.item_center(0), y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        tooltip_name(&rt).as_deref(),
        Some("Fixture A"),
        "the label names the entry the pointer entered"
    );

    rt.pointer_move(g.item_center(2), y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        tooltip_name(&rt).as_deref(),
        Some("Fixture C"),
        "a crossing repaints the label with the new name"
    );

    rt.pointer_leave();
    settle_frames(&mut rt);
    rt.frame(1.0 / 60.0);
    assert_eq!(tooltip_name(&rt), None, "leaving removes the panel");
}

#[test]
fn the_hover_label_cuts_in_and_out_like_the_ags_tooltip() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;

    rt.pointer_move(g.item_center(0), y);
    rt.frame(1.0 / 60.0);
    let (_, opacity) = rt.presented("dock-tooltip").expect("the label mounts");
    assert_eq!(opacity, 1.0, "the bubble is whole on its first frame");
    let name = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dock-tooltip-name") && !e.exiting && e.opacity > 0.0)
        .expect("the name renders with the bubble");
    assert_eq!(name.opacity, 1.0, "the name cuts in with its bubble");

    rt.pointer_leave();
    let mut left = false;
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
        if rt.state.pointer.is_none() {
            left = true;
            assert!(
                rt.presented("dock-tooltip")
                    .is_none_or(|(_, opacity)| opacity == 0.0),
                "the bubble is gone on the frame the hover leaves"
            );
            break;
        }
    }
    assert!(left, "the leave lands after the band's exit grace");
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("dock-tooltip").is_none(),
        "and unmounted by the next frame"
    );
}

#[test]
fn a_dot_follows_the_spread_on_a_live_move() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_items(3)
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.set_windows(vec![a_window("1", "fixture-b")]);
    let mut rt = runtime(dock);
    rt.frame(0.0);

    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(g.item_center(1), y);
    settle_frames(&mut rt);
    assert_eq!(rt.state.slot_at(g.item_center(1)), Some(1));
    let before = rt.presented("dock-dot-1").expect("the dot").0;

    // This move stays inside slot 1, so the handler is live-only and the view never re-runs:
    // only a bound dot can follow the peak's shift.
    let inside = g.item_center(1) + g.icon * 0.25;
    rt.pointer_move(inside, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.slot_at(inside),
        Some(1),
        "the move stays in slot 1"
    );
    settle_frames(&mut rt);
    let after = rt.presented("dock-dot-1").expect("the dot").0;
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    assert!(
        after[0] < before[0] - 2.0,
        "the dot follows the spread: {} -> {}",
        before[0],
        after[0]
    );
    assert!(
        close(after[0] + after[2] / 2.0, icon[0] + icon[2] / 2.0),
        "the dot sits on its icon's centre"
    );
    assert!(
        close(after[1] + after[3] / 2.0, dot_centre_y(g)),
        "the dot stays in its strip and never rises"
    );
}



#[test]
fn clicking_the_cog_with_a_settings_window_open_focuses_it() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(0, 0)
        .with_message("");
    let fake = Arc::new(crate::wm::Fake::new(vec![a_window("s", "omn-settings")]));
    let launcher = Arc::new(apps::launch::Fake::default());
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("")
        .with_wm(fake.clone())
        .with_launcher(launcher.clone());
    dock.set_windows(vec![a_window("s", "omn-settings")]);
    dock.settle(None);
    let settings = dock.settings_hit_rect();
    dock.pointer = Some(settings[0] + settings[2] / 2.0);
    dock.press(false);
    assert_eq!(fake.focused(), vec!["s".to_owned()]);
    assert_eq!(
        dock.last_action,
        Some(Action::Focus("s".to_owned()))
    );
    assert!(
        launcher.jobs().is_empty(),
        "focusing an open settings window does not launch another"
    );
}

#[test]
fn a_settings_window_puts_its_dot_under_the_cog_and_no_extra_item() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("")
        .with_apps(apps::fixtures::apps(2));
    dock.set_windows(vec![a_window("s", "omn-settings")]);
    assert!(dock.settings_open());
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let settings = rt.presented("dock-settings-icon").expect("cog").0;
    let dot = rt
        .presented("dock-dot-settings")
        .expect("the settings dot renders")
        .0;
    assert!(
        close(dot[0] + dot[2] / 2.0, settings[0] + settings[2] / 2.0),
        "the dot sits under the cog: {dot:?} vs {settings:?}"
    );
    assert!(close(dot[1] + dot[3] / 2.0, dot_centre_y(g)));
    assert!(
        rt.presented("dock-dot-2").is_none(),
        "the settings window is not a third app slot"
    );
}

#[test]
fn a_lone_settings_window_renders_the_cog_and_dot_with_no_app_icon() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(0, 0)
        .with_message("")
        .with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_separator_label("");
    dock.set_windows(vec![a_window("s", "omn-settings")]);
    let x = g.rest_settings_rect()[0] + g.rest_settings_rect()[2] / 2.0;
    let y = g.headroom() + g.pill_h() / 2.0;
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(rt.presented("dock-item-0").is_none(), "no app slot is drawn");
    assert!(rt.presented("dock-settings-icon").is_some());
    assert!(rt.presented("dock-dot-settings").is_some());
    rt.pointer_move(x, y);
    settle_frames(&mut rt);
    assert_eq!(tooltip_name(&rt).as_deref(), Some("Settings"));
    assert!(
        rt.presented("dock-tooltip").is_some(),
        "the cog has its hover label"
    );

    let mut no_dots = Dock::new(g, Magnify::Full).with_separator_label("");
    no_dots.set_windows(vec![a_window("s", "omn-settings")]);
    no_dots.dots = false;
    let mut rt = runtime(no_dots);
    rt.frame(0.0);
    assert!(rt.presented("dock-dot-settings").is_none());
}

fn a_window(id: &str, app_id: &str) -> crate::wm::Window {
    crate::wm::Window {
        id: id.to_owned(),
        app_id: app_id.to_owned(),
        title: "Untitled".to_owned(),
        focused: false,
        urgent: false,
        output: Some("DP-1".to_owned()),
    }
}

#[test]
fn the_windows_are_kept_until_they_change() {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(1);
    let mut dock = Dock::new(g, Magnify::Full);
    assert!(dock.windows.is_empty());
    assert!(dock.set_windows(vec![a_window("1", "org.example.Editor")]));
    assert!(
        !dock.set_windows(vec![a_window("1", "org.example.Editor")]),
        "the same list commits nothing"
    );
    assert_eq!(dock.windows.len(), 1);
    assert!(dock.set_windows(vec![a_window("2", "org.example.Editor")]));
    assert_eq!(dock.windows[0].id, "2");
}

#[test]
fn set_state_applies_a_new_geometry_and_keeps_the_backend() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(1);
    let window = a_window("1", "fixture-a");
    let fake: Arc<dyn crate::wm::Wm> = Arc::new(crate::wm::Fake::new(vec![window.clone()]));
    let mut dock = Dock::new(g, Magnify::Full).with_wm(fake);

    let g40 = Config {
        icon_size: 40.0, // a different geometry rebuilds the pose
        tooltip: true,
        ..Config::default()
    }
    .geometry();
    assert!(dock.set_state(apps::fixtures::apps(1), vec![window], g40));

    assert_eq!(dock.geometry.icon, 40.0);
    assert!(dock.tooltip, "the rebuild mirrors the geometry's headroom");
    assert!(
        dock.wm.is_some(),
        "the push must not drop the compositor backend"
    );
    assert_eq!(dock.windows.len(), 1);
    assert_eq!(dock.window_count(0), 1, "the join lands in the same push");
}

#[test]
fn a_wider_row_keeps_the_pointer_settled() {
    let mut dock = Dock::default();
    dock.settle(Some(dock.item_center(3)));
    let pointer = dock.pointer;
    assert!(pointer.is_some());

    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(7);
    assert!(dock.set_state(apps::fixtures::apps(7), Vec::new(), g));
    assert_eq!(dock.geometry.items, 7);
    assert_eq!(
        dock.pointer, pointer,
        "the push keeps the pointer where it was"
    );
    assert_eq!(dock.slots.len(), 7, "one drawn slot per entry");
    assert_eq!(dock.gain, 0.0, "the centred anchor has no gain to ramp");
}

#[test]
fn a_set_state_push_keeps_the_backend_and_its_windows() {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(1);
    let window = a_window("1", "org.example.Editor");
    let fake: Arc<dyn crate::wm::Wm> = Arc::new(crate::wm::Fake::new(vec![window.clone()]));
    let mut dock = Dock::new(g, Magnify::Full).with_wm(fake);

    let g40 = Geometry::from_icon_size(40.0, Anchor::Center.ambient()).with_items(1);
    assert!(dock.set_state(apps::fixtures::apps(1), vec![window], g40));

    assert!(
        dock.wm.is_some(),
        "the push must not drop the compositor backend"
    );
    assert_eq!(dock.windows.len(), 1);
}

#[test]
fn the_menu_anchor_is_the_item_centre_in_display_points() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let dock = Dock::new(g, Magnify::Full).with_display((800.0, 600.0));
    assert!(close(
        dock.display_centre(0.0),
        (800.0 - g.surface_w()) / 2.0
    ));
    assert!(
        close(dock.display_centre(g.surface_w() / 2.0), 400.0),
        "the surface's middle is the display's"
    );
}

/// The card's left edge is the drawn icon's left edge and it sits above the icon's drawn top, read
/// back from the rendered tree rather than recomputed.
#[test]
fn the_menu_uses_the_icons_drawn_edges() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let display = (800.0, 600.0);
    let mut dock = Dock::new(g, Magnify::Full)
        .with_apps(apps::fixtures::apps(3))
        .with_display(display);
    let x = g.item_center(1);
    dock.settle(Some(x));
    let (left, width, top) = dock.menu_anchor(1, x);

    let mut rt = runtime(dock);
    rt.frame(0.0);
    let icon = rt.presented("dock-item-1").expect("the icon").0;
    let display_left = (display.0 - g.surface_w()) / 2.0;
    // The centred row snaps its offsets to whole points, so allow half a point.
    assert!(
        (left - (icon[0] + display_left)).abs() <= 0.5,
        "the card's left edge {left} is the icon's drawn left edge"
    );
    assert!(
        (width - icon[2]).abs() <= 0.5,
        "the anchor's width is the icon's drawn width"
    );
    assert!(
        (top - (g.window_h() - icon[1])).abs() <= 0.5,
        "the top is the icon's drawn top, measured from the bottom edge"
    );

    // And the card that placement builds ends its tail that same gap above the drawn icon, not
    // above a rest-height slot: the icon has zoomed to its peak by the time the card opens.
    let (place, _) =
        crate::dock::menu::placement(left, width, top, crate::dock::menu::height(0), display);
    let rune::OverlayPlacement::Rect { y, height, .. } = place else {
        panic!("the menu always places by rect")
    };
    let tip = display.1 - (y + height) - (g.window_h() - icon[1]);
    assert!(
        (tip - crate::dock::menu::MENU_TIP_GAP).abs() <= 0.5,
        "the tail's tip clears the magnified icon by {tip} pt"
    );
}

/// The card freezes the row where it opened: the pointer travels up to the card and the row keeps
/// the pose the card was placed over, then the close applies the last input it held back.
#[test]
fn an_open_menu_freezes_the_row_until_it_closes() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(5);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(5));
    dock.settle(Some(g.item_center(2)));
    let peak = dock.total_scale(2);
    // What `open_menu` does once the card's handle shows.
    dock.menu_open = true;

    // The pointer goes up to the card and nothing moves; a move after that is held as well.
    dock.rest();
    dock.move_pointer(g.item_center(4));
    assert_eq!(
        dock.pointer,
        Some(g.item_center(2)),
        "the row holds its pose"
    );
    assert!(close(dock.total_scale(2), peak), "and stays magnified");

    // The card closes with the pointer over icon 4: the row resumes there.
    assert!(dock.resume());
    assert!(!dock.menu_open, "the close frees the row");
    assert_eq!(dock.pointer, Some(g.item_center(4)));
}

/// A held leave lands on the close; Escape with the pointer still on the icon keeps the frozen
/// pose, and only the label the card hid asks for a frame.
#[test]
fn a_menu_that_closes_without_new_input_keeps_the_pose() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.settle(Some(g.item_center(1)));
    dock.menu_open = true;
    dock.rest();
    assert_eq!(dock.pointer, Some(g.item_center(1)), "the leave is held");

    let mut plain = Dock::new(g, Magnify::Full);
    plain.settle(Some(g.item_center(1)));
    plain.menu_open = true;
    assert!(
        !plain.resume(),
        "nothing moved and no label was hidden, so the close draws nothing"
    );
    assert_eq!(plain.pointer, Some(g.item_center(1)));
    assert!(!plain.resume(), "a closed menu resumes nothing");

    let mut labelled = Dock::new(g.with_tooltip(true), Magnify::Full);
    labelled.settle(Some(g.item_center(1)));
    labelled.menu_open = true;
    assert!(labelled.resume(), "the hidden label comes back");

    let mut left = Dock::new(g, Magnify::Full);
    left.settle(Some(g.item_center(1)));
    left.menu_open = true;
    left.rest();
    assert!(left.resume());
    assert_eq!(left.pointer, None, "the held leave rests the row");
}

#[test]
fn set_config_applies_the_live_keys_without_touching_the_row() {
    let apps = apps::fixtures::apps(3);
    let mut dock = Dock::new(
        Geometry::from_icon_size(24.0, EXPANSION).with_items(3),
        Magnify::Full,
    )
    .with_apps(apps.clone());
    let config = Config {
        dots: false,
        mode: Magnify::InPlace,
        ..Config::default()
    };
    assert!(dock.set_config(&config));
    assert!(!dock.dots);
    assert_eq!(dock.mode, Magnify::InPlace);
    assert_eq!(*dock.apps, *apps);
    assert_eq!(dock.geometry.items, 3, "the row is untouched");
    assert!(
        !dock.set_config(&config),
        "a second identical application commits nothing"
    );
}

// --- auto-hide trigger strip, poll and pointer/menu notifications --------------------------

use std::sync::Mutex;

use crate::visibility::{Link, PollOutcome};

#[derive(Default)]
struct FakeState {
    auto_hidden: bool,
    changed: bool,
    deadline: Option<f64>,
    revealed: bool,
    pointers: Vec<bool>,
    menus: Vec<bool>,
}

struct FakeLink {
    state: Mutex<FakeState>,
}

impl FakeLink {
    fn new(auto_hidden: bool) -> Self {
        Self {
            state: Mutex::new(FakeState {
                auto_hidden,
                ..FakeState::default()
            }),
        }
    }

    fn revealed(&self) -> bool {
        self.state.lock().unwrap().revealed
    }
}

impl Link for FakeLink {
    fn pointer(&self, _index: usize, inside: bool) {
        self.state.lock().unwrap().pointers.push(inside);
    }

    fn menu(&self, _index: usize, open: bool) {
        self.state.lock().unwrap().menus.push(open);
    }

    fn reveal(&self, _index: usize, _inside_band: bool) -> bool {
        let mut state = self.state.lock().unwrap();
        if !state.auto_hidden {
            return false;
        }
        state.auto_hidden = false;
        state.revealed = true;
        true
    }

    fn poll_display(&self, _index: usize, _now: f64) -> PollOutcome {
        let mut state = self.state.lock().unwrap();
        let changed = state.changed;
        state.changed = false;
        PollOutcome {
            changed,
            auto_hidden: state.auto_hidden,
            deadline: state.deadline,
        }
    }
}

#[test]
fn auto_hidden_dock_draws_only_the_bottom_trigger_strip() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(15));
    dock.auto_hidden = true;
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(rt.presented("dock-pill").is_none(), "the pill is hidden");
    assert!(rt.presented("dock-band").is_none(), "the band is hidden");
    assert!(
        rt.presented("dock-item-0").is_none(),
        "the row is hidden"
    );
    let (rect, _) = rt
        .presented("dock-trigger")
        .expect("the trigger strip renders");
    assert!(close(rect[0], 0.0));
    assert!(close(rect[1], g.window_h() - TRIGGER_H));
    assert!(close(rect[2], g.surface_w()), "full surface width");
    assert!(close(rect[3], TRIGGER_H));
    let regions = rt.hit_regions();
    assert_eq!(regions.len(), 1, "only the 6 pt strip takes input");
    let [x0, y0, x1, y1] = regions[0];
    assert!(close(x0, 0.0) && close(x1, g.surface_w()));
    assert!(close(y0, g.window_h() - TRIGGER_H) && close(y1, g.window_h()));
}

#[test]
fn entering_the_trigger_strip_reveals_the_dock_and_restores_the_band() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let link = Arc::new(FakeLink::new(true));
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(15));
    dock.auto_hidden = true;
    dock.attach_visibility(link.clone(), 0);
    let mut rt = runtime(dock);
    rt.poll = Some(poll);
    rt.frame(0.0);
    assert!(rt.presented("dock-pill").is_none());

    rt.pointer_move(g.surface_w() / 2.0, g.window_h() - 2.0);
    rt.frame(1.0 / 60.0);
    assert!(link.revealed(), "the trigger handler asked the hub to reveal");
    assert!(!rt.state.auto_hidden);
    assert!(rt.presented("dock-pill").is_some(), "the pill returns");
    assert!(
        rt.presented("dock-trigger").is_none(),
        "the strip exists only while auto-hidden"
    );
    assert_eq!(rt.hit_regions().len(), 1);
}

#[test]
fn poll_follows_the_hub_auto_hide_flag_and_stays_quiet_when_idle() {
    let link = Arc::new(FakeLink::new(false));
    let mut dock = Dock::new(Geometry::default(), Magnify::Full);
    dock.attach_visibility(link.clone(), 0);
    let mut tx = rune::Tx::default();
    assert!(!poll(&mut dock, 0.0, &mut tx), "idle poll asks no frame");

    {
        let mut state = link.state.lock().unwrap();
        state.changed = true;
        state.auto_hidden = true;
    }
    assert!(poll(&mut dock, 1.0, &mut tx), "expiry changes the view");
    assert!(dock.auto_hidden);
    assert!(!poll(&mut dock, 2.0, &mut tx), "auto-hidden rests");
}

#[test]
fn the_band_reports_pointer_entry_and_leave_and_menu_close_reports_to_the_hub() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let link = Arc::new(FakeLink::new(false));
    let mut dock = Dock::new(g, Magnify::Full).with_apps(apps::fixtures::apps(3));
    dock.attach_visibility(link.clone(), 0);
    let mut rt = runtime(dock);
    rt.poll = Some(poll);
    rt.frame(0.0);
    let x = g.item_center(1);
    let y = g.headroom() + g.pill_h() / 2.0;
    rt.pointer_move(x, y);
    rt.frame(1.0 / 60.0);
    rt.pointer_leave();
    for _ in 0..20 {
        rt.frame(1.0 / 60.0);
    }
    let pointers = link.state.lock().unwrap().pointers.clone();
    assert!(pointers.contains(&true), "entry reports inside: {pointers:?}");
    assert!(
        pointers.last() == Some(&false),
        "leaving reports outside: {pointers:?}"
    );

    rt.state.menu_open = true;
    rt.state.resume();
    let menus = link.state.lock().unwrap().menus.clone();
    assert_eq!(menus, vec![false], "closing the menu notifies the hub");
}

// --- separator, OMN message and settings launch ------------------------------------------

#[test]
fn separator_slot_is_present_with_zero_pins_and_zero_dynamic() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(0, 0)
        .with_message("OMN");
    let pose = g.pose(None, Magnify::Full);
    assert!(g.separator_w() > 0.0, "the separator always has a slot");
    assert!(pose.separator[2] > 0.0);
    assert!(pose.message.is_some(), "the OMN message takes the right");
    assert!(g.item_rects().is_empty(), "there are still no app slots");
    assert_eq!(g.dynamic(), 0);
}

#[test]
fn separator_sits_between_pins_and_dynamic_or_message() {
    // Pins only: the message follows the separator.
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("OMN");
    let rest = g.pose(None, Magnify::Full);
    let apps = g.item_rects();
    assert_eq!(apps.len(), 2);
    assert!(rest.separator[0] > apps[1][0] + apps[1][2], "after the pins");
    let message = rest.message.expect("the message slot");
    assert!(message[0] > rest.separator[0] + rest.separator[2] - 0.01);
    assert!(g.shows_message());

    // Dynamic only: the separator is before the first running app and no message shows.
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(0, 2)
        .with_message("OMN");
    let rest = g.pose(None, Magnify::Full);
    let apps = g.item_rects();
    assert!(rest.separator[0] + rest.separator[2] <= apps[0][0] + 0.01);
    assert!(rest.message.is_none());
    assert!(!g.shows_message());

    // Both: the separator sits between the pinned and dynamic slots with no message.
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 3)
        .with_message("OMN");
    let rest = g.pose(None, Magnify::Full);
    let apps = g.item_rects();
    assert_eq!(apps.len(), 5, "the separator takes no app index");
    assert!(rest.separator[0] >= apps[1][0] + apps[1][2] - 0.01);
    assert!(rest.separator[0] + rest.separator[2] <= apps[2][0] + 0.01);
    assert!(rest.message.is_none());

    // The separator and message are skipped by app hit testing.
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(5));
    dock.settle(None);
    let sep = dock.separator_hit_rect();
    assert_eq!(dock.slot_at(sep[0] + sep[2] / 2.0), None);
    for i in 0..5 {
        assert_eq!(dock.slot_at(dock.item_center(i)), Some(i));
    }
    let mut pinned = Dock::new(
        Geometry::from_icon_size(24.0, EXPANSION)
            .with_row(2, 0)
            .with_message("OMN"),
        Magnify::Full,
    )
    .with_apps(apps::fixtures::apps(2));
    pinned.settle(None);
    let msg = pinned.message_hit_rect().expect("message hit rect");
    assert_eq!(pinned.slot_at(msg[0] + msg[2] / 2.0), None);
}

#[test]
fn an_empty_label_keeps_the_rule_and_drops_only_the_message() {
    let with_label = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(3, 0)
        .with_message("OMN");
    let empty = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(3, 0)
        .with_message("");
    assert!(!empty.shows_message());
    assert!(empty.pose(None, Magnify::Full).message.is_none());
    assert!(empty.separator_w() > 0.0);
    assert!(empty.pose(None, Magnify::Full).separator[2] > 0.0);
    assert!(
        empty.surface_w() < with_label.surface_w(),
        "the message width moved the surface"
    );
    assert!(
        (with_label.surface_w() - empty.surface_w() - (40.0 + empty.gap)).abs() < 0.01,
        "the label slot contributes its bounded width and its gap"
    );

    let mut dock = Dock::new(empty, Magnify::Full)
        .with_separator_label("")
        .with_apps(apps::fixtures::apps(3));
    dock.backdrop = true;
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(rt.presented("dock-separator").is_some(), "the rule stays");
    assert!(rt.presented("dock-message").is_none(), "the message hides");
}

#[test]
fn message_width_is_bounded_for_multibyte_and_long_labels() {
    let label = "é".repeat(24);
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message(&label);
    assert!(close(g.message_w, 24.0 * 8.0 + 16.0));
    assert!(g.message_w <= 24.0 * 8.0 + 16.0);
    let pose = g.pose(None, Magnify::Full);
    let message = pose.message.expect("the bounded message slot");
    assert!(inside(message, g.surface_w(), g.window_h()));
    // Config truncation already caps labels at 24 scalars, so no longer string reaches here.
    let longer = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message(&"x".repeat(60));
    let g60 = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message(&"x".repeat(24));
    assert!(longer.surface_w() > g60.surface_w());
}

#[test]
fn toggling_message_to_dynamic_never_shrinks_the_worst_case_surface_or_clips() {
    let message = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("OMN");
    let one_dynamic = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 1)
        .with_message("OMN");
    let two_dynamic = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 2)
        .with_message("OMN");
    assert!(message.surface_w() <= one_dynamic.surface_w());
    assert!(one_dynamic.surface_w() < two_dynamic.surface_w());
    for g in [message, one_dynamic, two_dynamic] {
        for focus in 0..g.items {
            let pose = g.pose(Some(g.item_center(focus)), Magnify::Full);
            assert!(inside(pose.pill, g.surface_w(), g.window_h()));
            assert!(inside(pose.band, g.surface_w(), g.window_h()));
            assert!(inside(pose.separator, g.surface_w(), g.window_h()));
            assert!(inside(pose.settings, g.surface_w(), g.window_h()));
            if let Some(message) = pose.message {
                assert!(inside(message, g.surface_w(), g.window_h()));
            }
        }
    }
}

#[test]
fn the_label_width_changes_the_surface_geometry_live() {
    let short = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("A");
    let long = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("LONGER");
    assert!(long.surface_w() > short.surface_w());
    let mut dock = Dock::new(short, Magnify::Full)
        .with_separator_label("A")
        .with_apps(apps::fixtures::apps(2));
    let config = Config {
        pinned: vec![
            crate::apps::Pin {
                id: "fixture-a".to_owned(),
                cmd: None,
            },
            crate::apps::Pin {
                id: "fixture-b".to_owned(),
                cmd: None,
            },
        ],
        separator: crate::dock::config::Separator {
            label: "LONGER".to_owned(),
        },
        ..Config::default()
    };
    assert!(dock.set_config(&config));
    assert_eq!(dock.separator_label, "LONGER");
    assert!(dock.set_state(
        apps::fixtures::apps(2),
        Vec::new(),
        config.geometry()
    ));
    assert_eq!(dock.geometry, config.geometry());
    assert!(dock.geometry.surface_w() > short.surface_w());
}

#[test]
fn the_settings_slot_sits_right_of_the_rule_and_before_the_message_or_dynamic_apps() {
    // Pins only: the message follows the settings slot.
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("OMN");
    let rest = g.pose(None, Magnify::Full);
    let separator = g.rest_separator_rect();
    let settings = g.rest_settings_rect();
    assert!(settings[0] > separator[0] + separator[2] - 0.01);
    assert!(close(settings[2], g.icon), "an icon-sized slot");
    assert!(close(settings[3], g.icon), "an icon-square slot");
    assert!(
        close(settings[1], g.item_rects()[0][1]),
        "aligned with the app icon row"
    );
    let message = rest.message.expect("the message slot");
    assert!(message[0] > settings[0] + settings[2] - 0.01);

    // Both sides: the first dynamic app follows the settings slot, and the message is hidden.
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 3)
        .with_message("OMN");
    let rest = g.pose(None, Magnify::Full);
    let separator = g.rest_separator_rect();
    let settings = g.rest_settings_rect();
    let apps = g.item_rects();
    assert!(settings[0] > separator[0] + separator[2] - 0.01);
    assert!(apps[2][0] > settings[0] + settings[2] - 0.01);
    assert!(rest.message.is_none());
    assert!(
        inside(settings, g.surface_w(), g.window_h()),
        "the settings slot fits the surface"
    );

    // The slot is synthetic: app hit tests skip it and the app indices stay unchanged.
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(5));
    dock.settle(None);
    let settings = dock.settings_hit_rect();
    assert_eq!(
        dock.slot_at(settings[0] + settings[2] / 2.0),
        None,
        "the settings icon takes no app slot"
    );
    for i in 0..5 {
        assert_eq!(dock.slot_at(dock.item_center(i)), Some(i));
    }
}

#[test]
fn the_separator_rule_sits_symmetrically_between_the_last_pin_and_settings() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(3, 4)
        .with_message("OMN");
    let apps = g.item_rects();
    let last_pin = apps[2];
    let separator = g.rest_separator_rect();
    let settings = g.rest_settings_rect();
    let rule_left = separator[0] + g.separator_left_pad();
    let rule_right = rule_left + SEPARATOR_RULE_W;
    let left_gap = rule_left - (last_pin[0] + last_pin[2]);
    let right_gap = settings[0] - rule_right;
    assert!(
        close(left_gap, right_gap),
        "left gap {left_gap} vs right gap {right_gap}"
    );
}

#[test]
fn the_settings_icon_magnifies_under_the_pointer() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(3, 4)
        .with_message("OMN");
    let rest_settings = g.rest_settings_rect();
    let cx = rest_settings[0] + rest_settings[2] / 2.0;
    assert!(close(g.settings_bell(None), 1.0));
    assert!(
        close(g.settings_bell(Some(cx)), g.max_scale),
        "the settings icon peaks under the pointer"
    );
    let rest = g.pose(None, Magnify::Full);
    assert!(close(rest.settings_bell, 1.0));
    assert!(close(rest.settings[2], g.icon), "rest size");
    let pose = g.pose(Some(cx), Magnify::Full);
    assert!(pose.settings_bell > 2.0, "bell {}", pose.settings_bell);
    assert!(
        close(
            pose.settings[2],
            g.icon * pose.settings_bell * pose.expansion
        ),
        "drawn width matches bell * expansion"
    );
    assert!(
        pose.settings[2] > rest.settings[2] * 2.0,
        "the settings icon visibly grows"
    );
    assert!(
        pose.pill[2] > rest.pill[2] + g.icon,
        "the row widens around the settings icon"
    );
    assert!(
        pose.bell.iter().any(|&bell| bell > 1.0),
        "the neighbouring app icons magnify with it"
    );
    assert!(
        inside(pose.settings, g.surface_w(), g.window_h()),
        "the magnified settings square fits"
    );

    // A magnified settings icon still receives its own click.
    let launcher = Arc::new(apps::launch::Fake::default());
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(7))
        .with_launcher(launcher.clone());
    dock.settle(Some(cx));
    let drawn = dock.settings_slot;
    assert!(drawn[2] > g.icon * 2.0, "the settled slot is magnified");
    dock.pointer = Some(drawn[0] + drawn[2] / 2.0);
    dock.press(false);
    assert_eq!(
        launcher.jobs(),
        vec![Job::Shell("omn-settings-app".to_owned())]
    );
}

#[test]
fn the_settings_icon_magnifies_in_the_rendered_row() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(3, 4)
        .with_message("OMN");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(7));
    dock.load_icons_blocking();
    let rest_settings = g.rest_settings_rect();
    let cx = rest_settings[0] + rest_settings[2] / 2.0;
    let y = g.headroom() + g.pill_h() / 2.0;
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let rest_icon = rt.presented("dock-settings-icon").expect("settings icon").0;
    assert!(close(rest_icon[2], g.icon), "rest size");
    rt.pointer_move(cx, y);
    settle_frames(&mut rt);
    let grown = rt.presented("dock-settings-icon").expect("settings icon").0;
    assert!(
        grown[2] > g.icon * 2.0,
        "the rendered cog magnifies: {} vs {}",
        grown[2],
        g.icon
    );
    assert!(
        grown[3] > g.icon * 2.0,
        "both dimensions scale"
    );
}

#[test]
fn the_separator_and_message_render_in_the_pill_with_their_fixed_tokens() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("OMN");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(2));
    dock.backdrop = true;
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let pill = rt.presented("dock-pill").expect("pill").0;
    let rule = rt.presented("dock-separator").expect("rule rect").0;
    let slot = rt.presented("dock-separator-slot").expect("rule slot").0;
    let message = rt.presented("dock-message").expect("OMN message").0;
    assert!(close(rule[2], 1.0), "1 pt hairline");
    assert!(
        close(rule[3], g.icon * 0.6),
        "about 60 % of the icon slot height"
    );
    assert!(rule[1] >= pill[1] && rule[1] + rule[3] <= pill[1] + pill[3]);
    assert!(slot[0] >= pill[0] && slot[0] + slot[2] <= pill[0] + pill[2]);
    assert!(close(message[2], 40.0), "the OMN message slot width");
    assert!(message[0] > rule[0], "the message is right of the rule");
    let label_el = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("dock-message-label"))
        .expect("the message label renders");
    let style = label_el.text_style.expect("the label has a resolved style");
    assert!(close(style.size, 10.0), "the OMN face is quieter: {style:?}");
    assert!(close(style.weight, 400.0));
    let ink = label_el.text_color.expect("the label has ink");
    assert!(close(ink.a, 0.60), "the OMN ink is muted: {ink:?}");
    let label = rt.presented("dock-message-label").expect("label").0;
    let label_cx = label[0] + label[2] / 2.0;
    let label_cy = label[1] + label[3] / 2.0;
    let message_cx = message[0] + message[2] / 2.0;
    let message_cy = message[1] + message[3] / 2.0;
    assert!(
        (label_cx - message_cx).abs() <= 0.5,
        "the label is centred horizontally: {label:?} in {message:?}"
    );
    assert!(
        (label_cy - message_cy).abs() <= 0.5,
        "the label is centred vertically: {label:?} in {message:?}"
    );
    let names = {
        let mut names = Vec::new();
        accessibility_names(&rt.accessibility_json(), &mut names);
        names
    };
    assert!(names.iter().any(|name| name == "OMN"), "{names:?}");
    let apps: Vec<&str> = names
        .iter()
        .filter_map(|name| name.strip_prefix("Fixture").map(|_| name.as_str()))
        .collect();
    assert!(!apps.is_empty());
}

#[test]
fn the_settings_icon_renders_right_of_the_rule_with_an_accessible_name() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("OMN");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(2));
    dock.backdrop = true;
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let pill = rt.presented("dock-pill").expect("pill").0;
    let rule = rt.presented("dock-separator").expect("rule").0;
    let slot = rt
        .presented("dock-settings-slot")
        .expect("settings slot renders")
        .0;
    let icon = rt
        .presented("dock-settings-icon")
        .expect("cog icon renders")
        .0;
    let message = rt.presented("dock-message").expect("message").0;
    assert!(
        slot[0] >= rule[0] + rule[2] - 0.01,
        "the settings slot is right of the rule: slot {slot:?}, rule {rule:?}"
    );
    assert!(close(icon[2], g.icon) && close(icon[3], g.icon));
    assert!(
        icon[0] >= slot[0] - 0.01 && icon[0] + icon[2] <= slot[0] + slot[2] + 0.01,
        "the drawing sits inside its slot"
    );
    assert!(
        icon[0] >= pill[0] && icon[0] + icon[2] <= pill[0] + pill[2],
        "the icon fits inside the pill"
    );
    assert!(
        message[0] >= slot[0] + slot[2] - 0.01,
        "the message follows the settings icon"
    );
    let glyph = rt
        .presented("dock-settings-glyph")
        .expect("the cog glyph renders")
        .0;
    assert!(
        glyph[2] < icon[2] * 0.85 && glyph[2] > icon[2] * 0.6,
        "the cog leaves air inside the tile: glyph {glyph:?}, tile {icon:?}"
    );
    assert!(
        glyph[0] > icon[0] + 0.5
            && glyph[0] + glyph[2] < icon[0] + icon[2] - 0.5
            && glyph[1] > icon[1] + 0.5
            && glyph[1] + glyph[3] < icon[1] + icon[3] - 0.5,
        "the cog is centred with air against the tile: glyph {glyph:?}, tile {icon:?}"
    );
    let settings_el = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("dock-settings-icon"))
        .expect("the settings icon element is drawn");
    let tile = theme::settings_icon_fill(theme::Theme::Dark);
    assert!(
        close(settings_el.fill.a, tile.a) && close(settings_el.fill.a, 0.14),
        "the translucent tile is painted behind the cog: {:?}",
        settings_el.fill
    );
    assert!(settings_el.radius > 0.0, "the tile has rounded corners");
    let names = {
        let mut names = Vec::new();
        accessibility_names(&rt.accessibility_json(), &mut names);
        names
    };
    assert!(
        names.iter().any(|name| name == "Settings"),
        "the settings button has an accessible name: {names:?}"
    );
}

#[test]
fn presses_on_the_settings_icon_and_ctrl_message_queue_omn_settings() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(2, 0)
        .with_message("OMN");
    let launcher = Arc::new(apps::launch::Fake::default());
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(2))
        .with_launcher(launcher.clone());
    dock.settle(None);
    let rule = dock.separator_hit_rect();
    let settings = dock.settings_hit_rect();
    let message = dock.message_hit_rect().expect("message hit");

    // Plain and Ctrl presses on the rule are now inert.
    dock.pointer = Some(rule[0] + rule[2] / 2.0);
    dock.press(false);
    assert!(launcher.jobs().is_empty(), "plain rule press does nothing");
    assert_eq!(dock.last_action, None);
    dock.pointer = Some(rule[0] + 0.5);
    dock.press(true);
    assert!(launcher.jobs().is_empty(), "Ctrl rule press does nothing");
    assert_eq!(dock.last_action, None);
    dock.set_ctrl_frozen(false);

    // Plain left press on the settings icon opens settings.
    dock.settle(None);
    dock.pointer = Some(settings[0] + settings[2] / 2.0);
    dock.press(false);
    assert_eq!(
        dock.last_action,
        Some(Action::Shell("omn-settings-app".to_owned()))
    );
    assert_eq!(
        launcher.jobs(),
        vec![Job::Shell("omn-settings-app".to_owned())]
    );

    // Ctrl+left on the settings icon opens settings too.
    let launcher = Arc::new(apps::launch::Fake::default());
    dock.launcher = Some(launcher.clone());
    dock.last_action = None;
    dock.pointer = Some(settings[0] + 0.5);
    dock.press(true);
    assert_eq!(
        launcher.jobs(),
        vec![Job::Shell("omn-settings-app".to_owned())]
    );
    dock.set_ctrl_frozen(false);

    // Plain left on the message is inert (reserved for About OMN).
    let launcher = Arc::new(apps::launch::Fake::default());
    dock.launcher = Some(launcher.clone());
    dock.last_action = None;
    dock.settle(None);
    dock.pointer = Some(message[0] + message[2] / 2.0);
    dock.press(false);
    assert!(launcher.jobs().is_empty());
    assert_eq!(dock.last_action, None);

    // Ctrl+left on the message opens settings.
    dock.press(true);
    assert_eq!(
        launcher.jobs(),
        vec![Job::Shell("omn-settings-app".to_owned())]
    );
    dock.set_ctrl_frozen(false);

    // Glass padding and a plain app still keep their old behaviour.
    let launcher = Arc::new(apps::launch::Fake::default());
    dock.launcher = Some(launcher.clone());
    dock.last_action = None;
    dock.settle(None);
    let pill = dock.geometry.pill_rect();
    dock.pointer = Some(pill[0] + 1.0);
    dock.press(true);
    assert!(launcher.jobs().is_empty());
    assert_eq!(dock.last_action, None);
    dock.set_ctrl_frozen(false);
    dock.settle(Some(dock.item_center(0)));

    dock.pointer = Some(dock.item_center(0));
    dock.press(false);
    assert_eq!(dock.last_action, Some(Action::Shell("fixture-a".to_owned())));
    assert_ne!(
        launcher.jobs(),
        vec![Job::Shell("omn-settings-app".to_owned())]
    );
}

#[test]
fn a_failed_settings_launch_logs_without_changing_visibility_or_pins() {
    struct Failing;
    impl apps::launch::Launcher for Failing {
        fn submit(&self, _job: Job) -> bool {
            false
        }
    }
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(1, 0)
        .with_message("OMN");
    let apps_before = apps::fixtures::apps(1);
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps_before.clone())
        .with_launcher(Arc::new(Failing));
    dock.settle(None);
    let settings = dock.settings_hit_rect();
    dock.pointer = Some(settings[0] + settings[2] / 2.0);
    dock.press(false);
    assert_eq!(
        dock.last_action,
        Some(Action::Shell("omn-settings-app".to_owned()))
    );
    assert_eq!(*dock.apps, *apps_before);
    assert!(!dock.auto_hidden);
    assert_eq!(dock.separator_label, "OMN");
}

#[test]
fn the_separator_preview_cells_pin_their_cases() {
    let find = |name: &str| {
        previews::SCENES
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"))
    };
    let mut dock = Dock::default();
    find("dock-separator")(&mut dock);
    assert_eq!(dock.geometry.items, 7);
    assert_eq!(dock.geometry.pinned, 3);
    assert_eq!(dock.geometry.dynamic(), 4);
    assert!(!dock.geometry.shows_message());
    assert!(dock.message_slot.is_none());

    find("dock-separator-pins")(&mut dock);
    assert_eq!(dock.geometry.dynamic(), 0);
    assert!(dock.geometry.shows_message());

    find("dock-separator-empty")(&mut dock);
    assert!(!dock.geometry.shows_message());
    assert_eq!(dock.geometry.message_w, 0.0);
    assert_eq!(dock.separator_label, "");

    find("dock-auto-hidden")(&mut dock);
    assert!(dock.auto_hidden);
    find("dock-auto-reveal")(&mut dock);
    assert!(!dock.auto_hidden);
    assert!(dock.pointer.is_some());
}

fn accessibility_names(node: &serde_json::Value, names: &mut Vec<String>) {
    if let Some(name) = node.get("name").and_then(serde_json::Value::as_str) {
        names.push(name.to_owned());
    }
    if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
        for child in children {
            accessibility_names(child, names);
        }
    }
}

#[test]
fn the_bell_continues_across_the_rule_and_settings_icon() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(3, 4)
        .with_message("OMN");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(7));
    dock.load_icons_blocking();
    let rest_pill = g.pill_w();
    let y = g.headroom() + g.pill_h() / 2.0;
    let rule = g.rest_separator_rect();
    let settings = g.rest_settings_rect();
    let first_dynamic = g.item_rects()[3];
    let points = [
        ("last pin", g.item_center(2)),
        ("rule", rule[0] + rule[2] / 2.0),
        ("settings", settings[0] + settings[2] / 2.0),
        ("first dynamic", first_dynamic[0] + first_dynamic[2] / 2.0),
    ];
    let mut rt = runtime(dock);
    rt.frame(0.0);
    for (name, x) in points {
        rt.pointer_move(x, y);
        settle_frames(&mut rt);
        let pill = rt.presented("dock-pill").expect("pill").0;
        assert!(
            pill[2] > rest_pill + 8.0,
            "the bell collapsed at the {name} (x={x}): pill {} vs rest {rest_pill}",
            pill[2]
        );
        assert!(
            rt.state.scales.iter().any(|scale| scale.get() > 1.05),
            "no app icon stays magnified at the {name}"
        );
    }
}




#[test]
fn ctrl_freezes_the_whole_dock_and_release_restores_magnification() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(5, 0)
        .with_message("OMN");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(5));
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;

    rt.pointer_move(g.item_center(2), y);
    settle_frames(&mut rt);
    let grown = rt.presented("dock-item-2").expect("item 2").0;
    assert!(grown[2] > g.icon * 1.5, "normal hover magnifies");
    assert!(
        rt.presented("dock-pill").expect("pill").0[2] > g.pill_w() + 1.0,
        "normal hover widens the pill"
    );

    // Hold Ctrl and move to x = 84: the rest slot of app 0, while a magnified row maps that
    // point onto app 1. The whole row must land at rest before the click.
    hold_ctrl(&mut rt, true);
    rt.pointer_move(84.0, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.magnify_frozen, "Ctrl freezes magnification");
    let pill = rt.presented("dock-pill").expect("pill").0;
    assert!(close(pill[2], g.pill_w()), "the pill is the rest width");
    let band = rt.presented("dock-band").expect("band").0;
    let rest = g.item_rects();
    let rest_pose = g.pose(None, Magnify::Full);
    assert!(close(band[2], rest_pose.band[2]), "the band rests too");
    for (i, rect) in rest.iter().enumerate() {
        let item = rt
            .presented(&format!("dock-item-{i}"))
            .unwrap_or_else(|| panic!("item {i}"))
            .0;
        assert!(close(item[2], g.icon), "item {i} is at rest scale");
        assert!(
            (item[0] - rect[0]).abs() <= 0.6 && (item[1] - rect[1]).abs() <= 0.6,
            "item {i} is at its rest position: {item:?} vs {rect:?}"
        );
    }
    assert_eq!(
        rt.state.slot_at(84.0),
        Some(0),
        "a press maps through the rest slots while frozen"
    );

    hold_ctrl(&mut rt, false);
    rt.pointer_move(84.25, y);
    settle_frames(&mut rt);
    assert!(!rt.state.magnify_frozen, "releasing Ctrl lifts the freeze");
    assert_eq!(rt.state.slot_at(84.25), Some(1));
    let resumed = rt.presented("dock-item-1").expect("item 1").0;
    assert!(
        resumed[2] > g.icon * 1.2,
        "the magnified slot under the pointer grows again"
    );
    assert!(
        rt.presented("dock-pill").expect("pill").0[2] > g.pill_w() + 1.0,
        "the pill widens again"
    );
}

#[test]
fn ctrl_left_press_lands_on_the_rest_item_and_every_item_stays_clickable() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(5, 0)
        .with_message("OMN");
    let launcher = Arc::new(apps::launch::Fake::default());
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(5))
        .with_launcher(launcher.clone());
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;
    hold_ctrl(&mut rt, true);

    // At x = 84 a normal magnified row puts app 1 under the pointer, but Ctrl shows app 0 at
    // rest there, and the press must follow what is visible.
    rt.pointer_move(84.0, y);
    rt.frame(1.0 / 60.0);
    let grown_slot = g.pose(Some(84.0), Magnify::Full).slots;
    let grown = grown_slot
        .iter()
        .rposition(|[c, w]| 84.0 >= c - w / 2.0 && 84.0 < c + w / 2.0);
    assert_eq!(grown, Some(1), "the unfrozen row would hit app 1");
    rt.pointer_down(84.0, y);
    rt.pointer_up(84.0, y);
    rt.frame(1.0 / 60.0);
    assert_eq!(
        rt.state.last_action,
        Some(Action::Shell("fixture-a".to_owned())),
        "Ctrl+left press activates the rest app under the pointer"
    );

    for i in 0..5 {
        let x = g.item_center(i);
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        let letter = (b'a' + i as u8) as char;
        assert_eq!(
            rt.state.last_action,
            Some(Action::Shell(format!("fixture-{letter}"))),
            "Ctrl+left press works on item {i}"
        );
        assert!(rt.state.magnify_frozen, "the row stays frozen after the press");
    }
    assert_eq!(launcher.jobs().len(), 6, "the boundary press plus all five");
}

fn rest_menu_anchor(g: Geometry, display_w: f32, slot: usize) -> (f32, f32, f32) {
    let pose = g.pose(None, Magnify::Full);
    let [centre, width] = pose.slots[slot];
    let rest = g.item_rects()[slot][1];
    let top = g.window_h() - (rest + g.icon - g.icon * pose.total[slot] - pose.rises[slot]);
    ((display_w - g.surface_w()) / 2.0 + centre - width / 2.0, width, top)
}

#[test]
fn ctrl_right_press_anchors_the_menu_to_the_rest_icon_for_every_item() {
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(5, 0)
        .with_message("OMN");
    let display = (800.0, 600.0);
    let (menu, _app) = menu_and_app();
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(5))
        .with_display(display)
        .with_menu(menu);
    dock.load_icons_blocking();
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let y = g.headroom() + g.pill_h() / 2.0;
    hold_ctrl(&mut rt, true);

    for i in 0..5 {
        let x = g.item_center(i);
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.magnify_frozen);
        let rest = rest_menu_anchor(g, display.0, i);
        let anchor = rt.state.menu_anchor(i, x);
        assert!(
            (anchor.0 - rest.0).abs() <= 0.01
                && (anchor.1 - rest.1).abs() <= 0.01
                && (anchor.2 - rest.2).abs() <= 0.01,
            "Ctrl+right press on item {i} anchors at rest: {anchor:?} vs {rest:?}"
        );
        let grown = g.pose(Some(x), Magnify::Full);
        let [gc, gw] = grown.slots[i];
        assert!(
            gw > rest.1 + 0.5 || (gc - x).abs() > 0.01,
            "the unfrozen anchor would be magnified for item {i}"
        );

        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.menu_open, "Ctrl+right press opens the menu on item {i}");
        assert_eq!(rt.state.pointer, Some(x));
        let item = rt.presented(&format!("dock-item-{i}")).expect("item").0;
        assert!(
            close(item[2], g.icon),
            "item {i} stays at rest under the open card"
        );
        assert!(rt.state.resume(), "close the card before the next item");
        rt.frame(1.0 / 60.0);
    }
}


#[test]
fn a_control_modifier_key_freezes_and_restores_without_pointer_motion() {
    use rune::{Key, KeyEvent, Modifier, Mods, Tx};
    let g = Geometry::from_icon_size(24.0, EXPANSION)
        .with_row(5, 0)
        .with_message("OMN");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_separator_label("OMN")
        .with_apps(apps::fixtures::apps(5));
    let x = g.item_center(2);
    dock.settle(Some(x));
    assert!(dock.total_scale(2) > 1.0);

    let press = KeyEvent {
        key: Key::Modifier {
            modifier: Modifier::ControlLeft,
            pressed: true,
        },
        mods: Mods {
            ctrl: true,
            cmd: true,
            ..Mods::default()
        },
    };
    let mut tx = Tx::default();
    assert!(on_key(&mut dock, &press, &mut tx), "Ctrl is taken by the dock");
    assert!(dock.magnify_frozen);
    assert!(close(dock.total_scale(2), 1.0), "the row lands at rest");

    let release = KeyEvent {
        key: Key::Modifier {
            modifier: Modifier::ControlLeft,
            pressed: false,
        },
        mods: Mods::default(),
    };
    let mut tx = Tx::default();
    assert!(on_key(&mut dock, &release, &mut tx));
    assert!(!dock.magnify_frozen, "releasing Ctrl resumes magnification");
    dock.settle(Some(x));
    assert!(dock.total_scale(2) > 1.0);

    let shift = KeyEvent {
        key: Key::Modifier {
            modifier: Modifier::ShiftLeft,
            pressed: true,
        },
        mods: Mods {
            shift: true,
            ..Mods::default()
        },
    };
    let mut tx = Tx::default();
    assert!(!on_key(&mut dock, &shift, &mut tx), "other modifiers pass through");
}




