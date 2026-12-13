//! Motion-gate cells for the pointer row: a pointer that enters and leaves must move the row
//! smoothly and then stop asking for frames.

use rune::motion_gate::{self, AllowRow, Job, Run};
use rune::{Env, Runtime};

use super::layout::*;
use super::view::view;
use super::*;

/// Nothing is expected to fail: a row that shakes, reverses or keeps waking fails the gate.
const ALLOW: &[AllowRow] = &[];

/// One pointer gesture on a 15-item dock at 1.5×, recorded at the row's own 60 Hz cadence.
///
/// `enter` starts at rest and the pointer arrives; otherwise the dock starts settled under the
/// pointer and it leaves. `tx.live_only` and `request_poll` mirror `view::moved` and
/// `view::changed`, so the poll runs in the input's own frame.
fn cell(enter: bool) -> motion_gate::Recording {
    let geometry = Geometry::from_icon_size(24.0, Anchor::Pointer.ambient()).with_items(15);
    let size = (geometry.surface_w(), geometry.window_h());
    let x = geometry.item_center(7);
    let mut dock = Dock::new(geometry, Magnify::Full).with_anchor(Anchor::Pointer);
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

#[test]
fn pointer_entry_and_exit_pass_the_motion_gate() {
    let cells: Vec<(String, Job)> = vec![
        ("dock/pointer-entry".into(), Box::new(|| cell(true)) as Job),
        ("dock/pointer-exit".into(), Box::new(|| cell(false)) as Job),
    ];
    motion_gate::gate_rows(cells, ALLOW);
}
