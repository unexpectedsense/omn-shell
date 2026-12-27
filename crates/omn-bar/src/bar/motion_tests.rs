//! Motion-gate cells for the usage block: collapsing the expanded CPU/RAM wheels into the compact
//! stack and expanding back must move the matched labels and wheel faces smoothly and then stop
//! asking for frames.

use rune::motion_gate::{self, AllowRow, Job, Run};
use rune::{Env, Runtime};

use super::view::view;
use super::*;
use crate::*;

/// Nothing is expected to fail: a jump, reversal or continued wake fails the gate.
const ALLOW: &[AllowRow] = &[];

/// A settled real bar with a pinned clock and resting wheels on the fixed reading, so `poll`
/// cannot trigger a clock tick or a wheel spin.
fn settled_bar(collapsed: bool) -> Bar {
    let mut bar = init();
    bar.clock = Clock {
        pinned: true,
        minute: 29_935_301,
        time: "11:41".to_owned(),
        weekday: "TUE".to_owned(),
        month: "DEC".to_owned(),
        day: "01".to_owned(),
    };
    bar.wheels = wheel::Deck::new(wheel::CPU_VALUE, wheel::RAM_VALUE);
    bar.wheels.set_collapsed(collapsed);
    bar.usage = usage::Reading {
        cpu: Some(wheel::CPU_VALUE),
        ram: Some(wheel::RAM_VALUE),
    };
    bar
}

/// One label tap recorded at 60 Hz: `key` is the pressed label, starting from either the expanded
/// bar or the collapsed stack.
fn record(key: &str, collapsed: bool) -> motion_gate::Recording {
    let bar = settled_bar(collapsed);
    let mut rt = Runtime::new(bar, view, (1280.0, WINDOW_H), Env::new(true, 1.0));
    rt.poll = Some(poll);
    let mut r = Run::new(rt, 60.0);
    r.idle(0.2);
    r.step();
    r.act("tap a usage label", |rt| Run::tap(rt, key));
    r.play(0.8);
    r.quiet();
    r.play(0.3);
    r.rec
}

fn collapse_cell() -> motion_gate::Recording {
    record("label-cpu", false)
}

fn expand_cell() -> motion_gate::Recording {
    record("label-cpu-compact", true)
}

#[test]
fn usage_collapse_and_expand_pass_the_motion_gate() {
    let cells: Vec<(String, Job)> = vec![
        ("bar/usage-collapse".into(), Box::new(collapse_cell) as Job),
        ("bar/usage-expand".into(), Box::new(expand_cell) as Job),
    ];
    motion_gate::gate_rows(cells, ALLOW);
}
