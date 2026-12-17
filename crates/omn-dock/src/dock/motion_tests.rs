//! Motion-gate cells for the row: a pointer that enters and leaves must move the row smoothly
//! and then stop asking for frames, and the running dot must travel with its icon.

use rune::motion_gate::{self, AllowRow, Job, Run};
use rune::{Env, Runtime};

use super::layout::*;
use super::view::view;
use super::*;

/// Nothing is expected to fail: a row that shakes, reverses or keeps waking fails the gate.
const ALLOW: &[AllowRow] = &[
    // The input band opens in one frame on entry and closes in one on exit by design: a region
    // that eased open would let the pointer leave first and flicker (`anim_band`). These cells
    // are the first to record the centred row, so the decision shows up here as its four edges,
    // not as a dot finding.
    AllowRow::new(
        "jump",
        "dock-band",
        "dock/dot-entry",
        "the band is instant by design on entry",
    )
    .max(4),
    AllowRow::new(
        "jump",
        "dock-band",
        "dock/dot-exit",
        "the band is instant by design on exit",
    )
    .max(4),
];

/// One pointer gesture on a 15-item dock at 1.5×, recorded at the row's own 60 Hz cadence.
///
/// `enter` starts at rest and the pointer arrives; otherwise the dock starts settled under the
/// pointer and it leaves. `tx.live_only` and `request_poll` mirror `view::moved` and
/// `view::changed`, so the poll runs in the input's own frame.
fn record(mut dock: Dock, geometry: Geometry, enter: bool) -> motion_gate::Recording {
    let size = (geometry.surface_w(), geometry.window_h());
    let x = geometry.item_center(7);
    if !enter {
        dock.settle(Some(x));
    }
    let mut rt = Runtime::new(dock, view, size, Env::new(true, 1.5));
    rt.poll = Some(poll);
    let mut r = Run::new(rt, 60.0);
    r.idle(0.2);
    r.step();
    if enter {
        r.act("pointer enters", move |rt| {
            rt.update(|s, tx| {
                s.move_pointer(x);
                tx.live_only();
                tx.request_poll();
            });
        });
    } else {
        r.act("pointer leaves", |rt| {
            rt.update(|s, tx| {
                s.rest();
                tx.live_only();
                tx.request_poll();
            });
        });
    }
    r.play(0.8);
    r.quiet();
    r.play(0.3);
    r.rec
}

/// The pointer row: the whole row travels through one global gain.
fn cell(enter: bool) -> motion_gate::Recording {
    let geometry = Geometry::from_icon_size(24.0, Anchor::Pointer.ambient()).with_items(15);
    let dock = Dock::new(geometry, Magnify::Full).with_anchor(Anchor::Pointer);
    record(dock, geometry, enter)
}

/// The centred row with a running app under the pointer: the dot shares its icon's slide, so the
/// same gesture must not shake it, leave it behind or keep waking for it.
fn dot_cell(enter: bool) -> motion_gate::Recording {
    let geometry = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let mut dock = Dock::new(geometry, Magnify::Full).with_apps(apps::fixtures::apps(15));
    dock.set_windows(vec![crate::wm::Window {
        id: "1".to_owned(),
        app_id: "fixture-h".to_owned(),
        title: "Untitled".to_owned(),
        focused: false,
        urgent: false,
        output: Some("DP-1".to_owned()),
    }]);
    record(dock, geometry, enter)
}

#[test]
fn pointer_entry_and_exit_pass_the_motion_gate() {
    let cells: Vec<(String, Job)> = vec![
        ("dock/pointer-entry".into(), Box::new(|| cell(true)) as Job),
        ("dock/pointer-exit".into(), Box::new(|| cell(false)) as Job),
        ("dock/dot-entry".into(), Box::new(|| dot_cell(true)) as Job),
        ("dock/dot-exit".into(), Box::new(|| dot_cell(false)) as Job),
    ];
    motion_gate::gate_rows(cells, ALLOW);
}
