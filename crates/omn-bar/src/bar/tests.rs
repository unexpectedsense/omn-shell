//! Render and layout tests for the bar, read from the accessibility tree.

use rune::time::LocalTime;

use super::layout::*;
use super::view::view;
use super::*;
use crate::i18n::Msg;
use crate::*;
use crate::modules::audio::panel::{PANEL_GAP, placement, visible_arcs};

#[test]
fn a_wheel_away_from_the_user_raises_the_volume_and_toward_it_lowers() {
    assert!(matches!(
        wheel_step(1.0),
        Some(audio::provider::Command::WheelUp)
    ));
    assert!(matches!(
        wheel_step(-1.0),
        Some(audio::provider::Command::WheelDown)
    ));
    assert!(wheel_step(0.0).is_none(), "no movement, no command");
}

#[test]
fn the_icon_shows_three_arcs_when_audio_is_unavailable() {
    assert_eq!(
        bar_arcs(audio::Level {
            volume: 0.0,
            muted: true,
            available: false
        }),
        3
    );
}

#[test]
fn the_icon_follows_the_same_ranges_as_the_panel() {
    for volume in [0.0, 1.0, 33.0, 34.0, 66.0, 67.0, 100.0, 120.0] {
        assert_eq!(
            bar_arcs(audio::Level {
                volume,
                muted: false,
                available: true
            }),
            visible_arcs(volume, false),
            "volume {volume}"
        );
    }
    assert_eq!(
        bar_arcs(audio::Level {
            volume: 80.0,
            muted: true,
            available: true
        }),
        0
    );
}

#[test]
fn every_card_hangs_the_same_gap_below_the_bar() {
    // An icon's rect sits inside the bar, shorter than the 33 pt glass; the strip spans it.
    let rect = [1292.2, 6.0, 24.0, 24.0];
    let strip = under_bar(rect);
    assert_eq!(strip, [rect[0], 0.0, rect[2], SURFACE]);

    let placed = [
        network::panel::placement(strip, 1920.0),
        control_center::placement(strip, 1920.0),
        placement(strip, 1920.0),
    ]
    .map(|p| match p {
        rune::OverlayPlacement::Rect { x, y, width, .. } => (x.round(), y.round(), (x + width).round()),
        _ => panic!("the cards open as rects"),
    });
    for (_x, y, right) in placed {
        assert_eq!(y, (SURFACE + PANEL_GAP).round(), "same gap");
        assert_eq!(right, placed[0].2, "same right inset");
        assert_eq!(right, (1920.0 - PANEL_GAP).round());
    }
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
fn the_wheels_are_inset_and_sit_just_left_of_the_sound_icon() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let cpu = rt
        .presented("wheel-cpu")
        .expect("the CPU wheel renders")
        .0;
    let ram = rt
        .presented("wheel-ram")
        .expect("the RAM wheel renders")
        .0;
    let cpu_label = rt
        .presented("label-cpu")
        .expect("the CPU label renders")
        .0;
    let ram_label = rt
        .presented("label-ram")
        .expect("the RAM label renders")
        .0;
    let sound = rt
        .presented("sound")
        .expect("the sound icon renders")
        .0;
    assert_eq!(
        cpu[1],
        wheel::WHEEL_V_MARGIN,
        "the CPU wheel leaves the top margin"
    );
    assert_eq!(
        cpu[1] + cpu[3],
        SURFACE - wheel::WHEEL_V_MARGIN,
        "the CPU wheel leaves the same margin below"
    );
    assert_eq!(cpu[3], wheel::WHEEL_H, "the CPU window is BAR_H less both margins");
    assert_eq!(
        ram[1],
        wheel::WHEEL_V_MARGIN,
        "the RAM wheel leaves the top margin"
    );
    assert_eq!(
        ram[1] + ram[3],
        SURFACE - wheel::WHEEL_V_MARGIN,
        "the RAM wheel leaves the same margin below"
    );
    assert_eq!(ram[3], wheel::WHEEL_H, "the RAM window is BAR_H less both margins");
    assert!(
        (ram[0] - (cpu[0] + cpu[2]) - wheel::WHEEL_WHEEL_GAP).abs() < 1e-3,
        "the two wheels meet at the centre with the hairline gap"
    );
    assert!(
        (cpu[0] - (cpu_label[0] + cpu_label[2]) - wheel::WHEEL_LABEL_GAP).abs() < 1e-2,
        "the CPU label sits left of its wheel at the label gap"
    );
    assert!(
        (ram_label[0] - (ram[0] + ram[2]) - wheel::WHEEL_LABEL_GAP).abs() < 1e-2,
        "the RAM label sits right of its wheel at the label gap"
    );
    assert!(
        cpu_label[0] > 640.0,
        "the block sits in the right status zone"
    );
    assert!(
        ram_label[0] + ram_label[2] < sound[0],
        "the wheels stay left of the sound icon"
    );
    assert!(
        sound[0] - (ram_label[0] + ram_label[2]) < 16.0,
        "the wheels sit immediately left of the sound icon"
    );
}

#[test]
fn the_control_button_closes_the_status_row_right_of_the_battery() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.state.battery.reading = Some(battery::Reading {
        capacity: 85,
        status: battery::Status::Discharging,
        power: 6.2,
    });
    rt.frame(0.0);
    let battery = rt.presented("battery").expect("the battery renders").0;
    let controls = rt.presented("controls").expect("the control button renders").0;
    assert!(
        controls[0] >= battery[0] + battery[2],
        "the control button sits right of the battery"
    );
    assert!(
        controls[0] + controls[2] > battery[0] + battery[2],
        "the control button is the rightmost status item"
    );
    assert!(
        (controls[0] + controls[2] - (1280.0 - EDGE_X)).abs() < 1.0,
        "the control button ends at the bar's right inset"
    );
}

#[test]
fn the_day_sits_left_of_the_stacked_month_and_weekday() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    // 2026-12-01T09:41:00Z, so the group reads DEC / TUE / 01.
    let clock = Clock::from(
        1_796_118_060_000 / 60_000,
        LocalTime::at_offset(1_796_118_060_000, 0),
    );
    rt.state.clock = clock;
    rt.frame(0.0);
    let day = rt.presented("date-day").expect("the day renders").0;
    let month = rt.presented("date-month").expect("the month renders").0;
    let weekday = rt.presented("date-weekday").expect("the weekday renders").0;
    assert!(
        day[0] + day[2] < month[0],
        "the day sits left of the stacked labels"
    );
    assert!(
        month[1] + month[3] <= weekday[1],
        "the month sits above the weekday"
    );
    assert!(
        (month[0] - weekday[0]).abs() < 0.5,
        "the month and weekday share a left edge"
    );
}

#[test]
fn the_month_is_quieter_and_tighter_than_the_weekday() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.state.clock = Clock::from(
        1_796_118_060_000 / 60_000,
        LocalTime::at_offset(1_796_118_060_000, 0),
    );
    rt.frame(0.0);
    let month = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("date-month"))
        .expect("the month renders");
    let weekday = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("date-weekday"))
        .expect("the weekday renders");
    let month_ink = month.text_color.expect("the month has ink");
    let weekday_ink = weekday.text_color.expect("the weekday has ink");
    assert!(
        month_ink.luminance() < weekday_ink.luminance(),
        "the month ink is dimmer than the weekday's"
    );
    let month_h = month.text_size.expect("the month has a text box")[1];
    let weekday_h = weekday.text_size.expect("the weekday has a text box")[1];
    assert_eq!(month_h, weekday_h, "both labels share one line height");
    assert!(
        month_h < 11.0,
        "the two lines sit closer than the default leading"
    );
}

#[test]
fn the_status_row_has_no_date_between_bluetooth_and_the_cpu() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let texts: Vec<String> = rt
        .elements()
        .into_iter()
        .filter(|element| element.role == "text")
        .filter_map(|element| element.text)
        .collect();
    let bluetooth = texts
        .iter()
        .position(|text| text == &i18n::t(Msg::BarBluetooth))
        .expect("the bluetooth button renders");
    assert_eq!(
        texts.get(bluetooth + 1).map(String::as_str),
        Some(wheel::CPU_LABEL),
        "the CPU label follows the bluetooth button, texts: {texts:?}"
    );
    assert!(
        rt.presented("status-divider").is_some(),
        "one divider still separates the button from the wheels"
    );
}

#[test]
fn toggling_usage_flips_the_wheels_and_emits_one_demand_edge() {
    use std::sync::mpsc::TryRecvError;

    use crate::modules::usage::provider::{Command, Demand};

    let (commands, rx) = usage::provider::channel();
    let demand = Demand::new(commands);
    let mut bar = init();
    bar.usage_demand = demand.display(0);

    // A fresh bar starts expanded, and registering its display is not an edge.
    assert!(!bar.wheels.collapsed(), "a bar starts expanded");
    assert_eq!(rx.try_recv(), Err(TryRecvError::Empty), "no command at start");

    bar.toggle_usage();
    assert!(bar.wheels.collapsed(), "the first toggle collapses");
    assert_eq!(rx.try_recv(), Ok(Command::Hidden));
    assert_eq!(
        rx.try_recv(),
        Err(TryRecvError::Empty),
        "one edge, not a repeated command"
    );

    bar.toggle_usage();
    assert!(!bar.wheels.collapsed(), "the second toggle expands");
    assert_eq!(rx.try_recv(), Ok(Command::Shown));
    assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));

    bar.toggle_usage();
    assert!(bar.wheels.collapsed(), "the third toggle collapses again");
    assert_eq!(rx.try_recv(), Ok(Command::Hidden));
    assert_eq!(
        rx.try_recv(),
        Err(TryRecvError::Empty),
        "a duplicate demand state queues nothing"
    );
}

/// Clicks the centre of a presented key: move, down, up, then one frame to run the handler.
fn click_key(rt: &mut rune::Runtime<Bar>, key: &str) {
    let rect = rt
        .presented(key)
        .unwrap_or_else(|| panic!("no presented element keyed {key:?}"))
        .0;
    let x = rect[0] + rect[2] / 2.0;
    let y = rect[1] + rect[3] / 2.0;
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

/// Advances enough frames for presence transitions and matched handovers to finish (one second).
fn settle(rt: &mut rune::Runtime<Bar>) {
    for _ in 0..60 {
        rt.frame(1.0 / 60.0);
    }
}

fn assert_rect_close(actual: [f32; 4], expected: [f32; 4], key: &str) {
    for i in 0..4 {
        assert!(
            (actual[i] - expected[i]).abs() <= 0.5,
            "{key} rect {actual:?} differs from restored {expected:?}"
        );
    }
}

#[test]
fn clicking_the_cpu_label_collapses_to_the_compact_stack_and_signals_demand() {
    use std::sync::mpsc::TryRecvError;

    use crate::modules::usage::provider::{Command, Demand};

    // 2026-12-01T00:00:30Z: away from any minute boundary.
    let _clock = crate::bar::clock::freeze(1_796_083_230_000);
    let (commands, rx) = usage::provider::channel();
    let demand = Demand::new(commands);
    let mut bar = init();
    bar.usage_demand = demand.display(0);
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert_eq!(rx.try_recv(), Err(TryRecvError::Empty));

    click_key(&mut rt, "label-cpu");
    assert!(rt.state.wheels.collapsed(), "the click collapses the wheels");
    assert_eq!(rx.try_recv(), Ok(Command::Hidden));
    assert_eq!(
        rx.try_recv(),
        Err(TryRecvError::Empty),
        "one demand edge for the collapse"
    );

    settle(&mut rt);
    assert!(rt.presented("wheel-cpu").is_none(), "the CPU wheel exits");
    assert!(rt.presented("wheel-ram").is_none(), "the RAM wheel exits");
    assert!(rt.presented("label-cpu").is_none(), "the expanded CPU label exits");
    assert!(rt.presented("label-ram").is_none(), "the expanded RAM label exits");
    let cpu = rt
        .presented("label-cpu-compact")
        .expect("the compact CPU label renders")
        .0;
    let ram = rt
        .presented("label-ram-compact")
        .expect("the compact RAM label renders")
        .0;
    assert!(
        cpu[1] + cpu[3] <= ram[1],
        "CPU sits above RAM: cpu {cpu:?}, ram {ram:?}"
    );
    let stack_gap = ram[1] - (cpu[1] + cpu[3]);
    assert!(
        stack_gap.abs() < 0.5,
        "CPU and RAM almost touch: cpu {cpu:?}, ram {ram:?}, gap {stack_gap}"
    );
    assert!(
        (cpu[3] - wheel::WHEEL_COMPACT_LABEL_H).abs() < 0.5
            && (ram[3] - wheel::WHEEL_COMPACT_LABEL_H).abs() < 0.5,
        "each compact label takes its line height: cpu {cpu:?}, ram {ram:?}"
    );
    for (name, rect) in [("CPU", cpu), ("RAM", ram)] {
        assert!(
            rect[1] >= 0.0 && rect[1] + rect[3] <= SURFACE,
            "{name} sits inside the bar: {rect:?}"
        );
    }
    let cpu_center = cpu[0] + cpu[2] / 2.0;
    let ram_center = ram[0] + ram[2] / 2.0;
    assert!(
        (cpu_center - ram_center).abs() < 0.5,
        "the compact labels share a horizontal centre: {cpu_center} vs {ram_center}"
    );

    let tree = rt.accessibility_json();
    let mut names = Vec::new();
    accessibility_names(&tree, &mut names);
    let mut distinct = Vec::new();
    for name in names
        .into_iter()
        .filter(|name| name == wheel::CPU_LABEL || name == wheel::RAM_LABEL)
    {
        if distinct.last() != Some(&name) {
            distinct.push(name);
        }
    }
    assert_eq!(
        distinct,
        vec![wheel::CPU_LABEL.to_owned(), wheel::RAM_LABEL.to_owned()],
        "the compact accessibility names read CPU then RAM"
    );
}

#[test]
fn both_labels_collapse_and_both_compact_labels_restore_expanded_geometry() {
    let _clock = crate::bar::clock::freeze(1_796_083_230_000);
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let keys = [
        "wheel-cpu",
        "wheel-ram",
        "label-cpu",
        "label-ram",
        "sound",
        "status-divider",
        "controls",
    ];
    let baseline: Vec<[f32; 4]> = keys
        .iter()
        .map(|key| {
            rt.presented(key)
                .unwrap_or_else(|| panic!("{key} renders in the expanded bar"))
                .0
        })
        .collect();

    for (entry, exit) in [
        ("label-cpu", "label-cpu-compact"),
        ("label-cpu", "label-ram-compact"),
        ("label-ram", "label-cpu-compact"),
        ("label-ram", "label-ram-compact"),
    ] {
        click_key(&mut rt, entry);
        assert!(rt.state.wheels.collapsed(), "{entry} collapses");
        settle(&mut rt);
        assert!(
            rt.presented("label-cpu-compact").is_some()
                && rt.presented("label-ram-compact").is_some(),
            "{entry} leaves the compact labels"
        );
        assert!(
            rt.presented("wheel-cpu").is_none() && rt.presented("wheel-ram").is_none(),
            "{entry} removes the wheels"
        );

        click_key(&mut rt, exit);
        assert!(!rt.state.wheels.collapsed(), "{exit} expands");
        settle(&mut rt);
        for (key, expected) in keys.iter().zip(baseline.iter()) {
            let actual = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} returns after clicking {exit}"))
                .0;
            assert_rect_close(actual, *expected, key);
        }
        assert!(
            rt.presented("label-cpu-compact").is_none()
                && rt.presented("label-ram-compact").is_none(),
            "the compact labels exit after clicking {exit}"
        );
    }
}

#[test]
fn hiding_and_showing_the_bar_keeps_the_usage_stack_collapsed() {
    let _clock = crate::bar::clock::freeze(1_796_083_230_000);
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    click_key(&mut rt, "label-cpu");
    assert!(rt.state.wheels.collapsed(), "the click collapses");
    settle(&mut rt);

    rt.update(|s, tx| motion::hide_target(s, tx));
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert!(rt.state.wheels.collapsed(), "hiding keeps the stack collapsed");
    assert!(
        rt.presented("label-cpu-compact").is_some()
            && rt.presented("label-ram-compact").is_some(),
        "the compact labels stay rendered while hidden"
    );

    rt.update(|s, tx| motion::show_target(s, tx));
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert!(rt.state.wheels.collapsed(), "showing keeps the stack collapsed");
    assert!(
        rt.presented("label-cpu-compact").is_some()
            && rt.presented("label-ram-compact").is_some(),
        "showing renders the compact labels, not the wheels"
    );
    assert!(
        rt.presented("wheel-cpu").is_none() && rt.presented("wheel-ram").is_none(),
        "showing does not expand the wheels"
    );
}

#[test]
fn a_collapsed_bar_stores_the_latest_reading_and_shows_it_on_expansion() {
    let _clock = crate::bar::clock::freeze(1_796_083_230_000);
    let mut bar = init();
    bar.clock.pinned = true;
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    rt.frame(0.0);

    let first = usage::Reading {
        cpu: Some(20),
        ram: Some(40),
    };
    assert!(
        usage::provider::apply_reading(&mut rt.state, first),
        "an expanded bar redraws for a new reading"
    );
    rt.frame(1.0 / 60.0);
    settle(&mut rt);
    assert_eq!(rt.state.wheels.cpu.meter().value, 20);
    assert_eq!(rt.state.wheels.ram.meter().value, 40);

    rt.state.toggle_usage();
    assert!(rt.state.wheels.collapsed(), "the bar collapses");
    settle(&mut rt);

    let latest = usage::Reading {
        cpu: Some(70),
        ram: Some(80),
    };
    assert!(
        !usage::provider::apply_reading(&mut rt.state, latest),
        "a collapsed bar stores a reading without requesting a redraw"
    );
    assert_eq!(
        rt.state.usage, latest,
        "the collapsed bar keeps the latest reading"
    );

    // No publish follows the expansion; the next poll applies the stored reading itself.
    rt.state.toggle_usage();
    assert!(!rt.state.wheels.collapsed(), "the bar expands");
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.wheels.cpu.meter().value, 70);
    assert_eq!(rt.state.wheels.ram.meter().value, 80);
}

#[test]
fn a_collapsed_bar_does_not_redraw_for_late_usage_readings() {
    let _clock = crate::bar::clock::freeze(1_796_083_230_000);
    let mut bar = init();
    bar.clock.pinned = true;
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    rt.frame(0.0);
    rt.state.usage = usage::Reading {
        cpu: Some(40),
        ram: Some(50),
    };
    rt.frame(1.0 / 60.0);
    settle(&mut rt);

    click_key(&mut rt, "label-cpu");
    assert!(rt.state.wheels.collapsed(), "the click collapses");
    settle(&mut rt);
    let commits = rt.stats.commits;
    let cpu = rt.state.wheels.cpu.meter();
    let ram = rt.state.wheels.ram.meter();

    rt.state.usage = usage::Reading {
        cpu: Some(95),
        ram: Some(88),
    };
    for _ in 0..30 {
        rt.frame(1.0 / 60.0);
    }
    assert_eq!(
        rt.stats.commits, commits,
        "a collapsed bar ignores late readings without a redraw"
    );
    assert_eq!(
        rt.state.wheels.cpu.meter(),
        cpu,
        "the collapsed CPU wheel keeps its target and position"
    );
    assert_eq!(
        rt.state.wheels.ram.meter(),
        ram,
        "the collapsed RAM wheel keeps its target and position"
    );
}

#[test]
fn the_bar_starts_blank_until_the_sampler_publishes() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    rt.frame(0.0);
    assert_eq!(rt.state.usage, usage::Reading::default());
    assert!(rt.state.wheels.cpu.meter().blank, "the CPU starts on --");
    assert!(rt.state.wheels.ram.meter().blank, "the RAM starts on --");

    rt.state.usage = usage::Reading {
        cpu: Some(20),
        ram: Some(69),
    };
    rt.frame(0.1);
    let cpu = rt.state.wheels.cpu.meter();
    let ram = rt.state.wheels.ram.meter();
    assert!(!cpu.blank && !ram.blank);
    assert_eq!((cpu.value, ram.value), (20, 69));
}

#[test]
fn a_resting_bar_does_not_redraw_for_the_wheels() {
    // 2026-12-01T00:00:30Z: half a minute away from any boundary, so the wall clock cannot tick
    // mid-test and add a redraw the wheels did not ask for.
    let _clock = crate::bar::clock::freeze(1_796_083_230_000);
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    for step in 0..10 {
        rt.frame(step as f64 / 60.0);
    }
    let commits = rt.stats.commits;
    for step in 10..40 {
        rt.frame(step as f64 / 60.0);
    }
    assert_eq!(rt.stats.commits, commits, "no wheel animates at rest");
}

#[test]
fn a_minute_tick_redraws_the_clock_once() {
    let mut clock = crate::bar::clock::freeze(1_796_083_230_000);
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    for step in 0..10 {
        rt.frame(step as f64 / 60.0);
    }
    let commits = rt.stats.commits;

    clock.set(1_796_083_290_000);
    rt.frame(0.2);
    assert_eq!(rt.stats.commits, commits + 1, "the new minute repaints once");

    rt.frame(0.3);
    assert_eq!(rt.stats.commits, commits + 1, "and not again");
}

#[test]
fn a_pinned_clock_survives_the_poll_without_asking_for_a_redraw() {
    // The scene's clock is a fixed value; the wall clock moves past it in every frame.
    let mut wall = crate::bar::clock::freeze(1_796_083_230_000);
    let mut bar = init();
    bar.clock = Clock {
        pinned: true,
        minute: 29_935_301,
        time: "11:41".to_owned(),
        weekday: "TUE".to_owned(),
        month: "DEC".to_owned(),
        day: "01".to_owned(),
    };
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.poll = Some(poll);
    for step in 0..5 {
        rt.frame(step as f64 / 60.0);
    }
    let commits = rt.stats.commits;

    for (index, ms) in [1_796_083_230_000, 1_796_083_290_000, 1_706_000_000_000]
        .into_iter()
        .enumerate()
    {
        wall.set(ms);
        rt.frame(0.2 + index as f64 / 60.0);
        assert_eq!(rt.state.clock.minute, 29_935_301, "pinned at {ms}");
        assert_eq!(rt.state.clock.time, "11:41", "pinned at {ms}");
        assert_eq!(rt.state.clock.weekday, "TUE", "pinned at {ms}");
        assert_eq!(rt.state.clock.month, "DEC", "pinned at {ms}");
        assert_eq!(rt.state.clock.day, "01", "pinned at {ms}");
        assert_eq!(
            rt.stats.commits, commits,
            "the pinned clock asks for no redraw at {ms}"
        );
    }
}

#[test]
fn the_rows_keep_their_places_while_the_belt_moves() {
    for (from, to) in [(99, 7), (24, 99), (75, 87), (63, 64)] {
        let mut bar = init();
        bar.wheels = wheel::Deck::new(from, from);
        assert!(bar.wheels.set(to, to, 0.0));
        let mut rt = rune::Runtime::new(
            bar,
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.poll = Some(poll);
        let mut now = 0.0;
        while now < 2.0 {
            rt.frame(now);
            // Read the rows from the element tree, not from keys, so the test also covers
            // the reconciler pairing each value with its own box.
            let mut rows: Vec<(f32, i32)> = rt
                .elements()
                .into_iter()
                .filter(|element| {
                    !element.exiting
                        && element.opacity > 0.0
                        && element.path.starts_with("wheel-cpu/")
                })
                .filter_map(|element| {
                    let value = element.text.as_deref()?.parse::<i32>().ok()?;
                    Some((element.rect[1], value))
                })
                .collect();
            rows.sort_by(|a, b| a.0.total_cmp(&b.0));
            for pair in rows.windows(2) {
                assert_eq!(
                    pair[1].1,
                    (pair[0].1 + 1) % wheel::WHEEL_VALUES,
                    "{from}->{to} at {now:.3}s: {} sits above {}",
                    pair[0].1,
                    pair[1].1
                );
            }
            now += 1.0 / 60.0;
        }
    }
}

#[test]
fn a_spin_redraws_until_it_lands_and_then_rests() {
    let mut bar = init();
    bar.wheels.cpu.set(64, 0.0);
    // The sampler is the source of truth the poll retargets from; keep it in step with the
    // wheel this test drives by hand.
    bar.usage.cpu = Some(64);
    let mut rt = rune::Runtime::new(bar, view, (1280.0, WINDOW_H), rune::Env::new(true, 1.0));
    rt.poll = Some(poll);
    rt.frame(0.0);
    let started = rt.stats.commits;
    let mut now = 0.1;
    rt.frame(now);
    assert!(rt.stats.commits > started, "the spin redraws while it runs");
    // The reel's own timing decides how long the spin takes; wait for it rather than assume.
    while rt.state.wheels.spinning() && now < 5.0 {
        now += 1.0 / 60.0;
        rt.frame(now);
    }
    assert!(!rt.state.wheels.spinning(), "the spin lands");
    let landed = rt.stats.commits;
    for step in 0..10 {
        rt.frame(now + 1.0 + step as f64 / 60.0);
    }
    assert_eq!(rt.stats.commits, landed, "once landed, the bar rests");
}

fn empty_model() -> niri::Model {
    niri::Model {
        workspaces: vec![niri::Workspace {
            id: 1,
            idx: 1,
            name: None,
            output: "eDP-1".to_owned(),
            active: true,
            focused: true,
            urgent: false,
        }],
        ..niri::Model::default()
    }
}

#[test]
fn an_empty_workspace_greets_with_helloworld() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.state.model = Arc::new(empty_model());
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    let mut names = Vec::new();
    accessibility_names(&tree, &mut names);
    assert!(names.iter().any(|name| name == "HelloWorld"), "{names:?}");
}

#[test]
fn the_bluetooth_icon_sits_immediately_before_the_wifi_fan() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let tree = rt.accessibility_json();
    let mut names = Vec::new();
    accessibility_names(&tree, &mut names);
    let bluetooth = names
        .iter()
        .position(|name| name == "Bluetooth")
        .expect("the Bluetooth icon renders");
    let fan = names
        .iter()
        .position(|name| {
            name.starts_with("Wi-Fi ")
                || name == "Wi-Fi off"
                || name == "Disconnected"
                || name == "NetworkManager unavailable"
        })
        .expect("the Wi-Fi fan renders");
    assert_eq!(
        fan,
        bluetooth + 1,
        "immediately before the fan, names: {names:?}"
    );
}

#[test]
fn the_temporary_bluetooth_button_launches_bluetuith_in_a_float() {
    assert_eq!(
        i18n::t(Msg::BarBluetooth),
        "bluetooth",
        "the English catalog keeps today's label"
    );
    assert_eq!(
        BLUETOOTH_COMMAND,
        [
            "alacritty",
            "--class",
            "bluetui-float",
            "-e",
            "bluetuith"
        ]
    );
}

#[test]
fn the_bluetooth_icon_is_a_button_that_opens_the_bluetooth_panel() {
    let mut rt = rune::Runtime::new(
        init(),
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let icon = rt
        .elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some("bluetooth-icon"))
        .expect("the Bluetooth icon renders");
    assert_eq!(icon.role, "button");
    assert_eq!(
        icon.label.as_deref(),
        Some(i18n::t(Msg::BarBluetoothAccessible).as_str())
    );
    let tree = rt.accessibility_json();
    let mut names = Vec::new();
    accessibility_names(&tree, &mut names);
    assert!(names.iter().any(|name| name == "Bluetooth"), "{names:?}");
    let rect = rt.state.bluetooth_rect;
    assert!(
        rect[2] > 0.0 && rect[3] > 0.0 && rect[0] > 0.0,
        "the icon reports its laid-out rect for anchoring: {rect:?}"
    );

    let before = rt.state.bluetooth_toggles;
    click_key(&mut rt, "bluetooth-icon");
    assert_eq!(
        rt.state.bluetooth_toggles,
        before + 1,
        "pressing the icon reaches toggle_bluetooth"
    );
}

#[test]
fn opening_one_popup_closes_the_other_three() {
    let popups = [Popup::Wifi, Popup::Controls, Popup::Sound, Popup::Bluetooth];
    for keep in popups {
        let closed: Vec<Popup> = popups
            .into_iter()
            .filter(|popup| popup.is_closed_by(keep))
            .collect();
        assert_eq!(closed.len(), 3, "opening {keep:?} closes the other three");
        assert!(!keep.is_closed_by(keep), "opening keeps its own popup");
    }
    // The pair that prompted the rule: the sound panel and the Wi-Fi panel never coexist.
    assert!(Popup::Wifi.is_closed_by(Popup::Sound));
    assert!(Popup::Sound.is_closed_by(Popup::Wifi));
    assert!(Popup::Bluetooth.is_closed_by(Popup::Wifi));
    assert!(Popup::Sound.is_closed_by(Popup::Bluetooth));
}

#[test]
fn the_bar_view_follows_the_configured_theme_and_glass() {
    let render = |light: bool, glass: bool| {
        let mut bar = init();
        bar.borders = settings::Borders::detached_with(true, light, glass);
        let mut rt = rune::Runtime::new(
            bar,
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, true);
        rt.frame(0.0);
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("bar"))
            .expect("the bar element renders")
            .fill
    };
    let dark_glass = render(false, true);
    let dark_solid = render(false, false);
    let light_glass = render(true, true);
    let light_solid = render(true, false);
    let palette = palette::Palette::default();
    assert_eq!(dark_glass, palette.tint_with_glass(true, true, true));
    assert_eq!(dark_solid, palette.tint_with_glass(true, false, true));
    assert_eq!(light_glass, palette.tint_with_glass(false, true, true));
    assert_eq!(light_solid, palette.tint_with_glass(false, false, true));
    assert!(!dark_solid.a.is_nan() && dark_solid.a == 1.0);
    assert_eq!(light_solid.a, 1.0, "glass off is an opaque solid");
    assert!(dark_glass.a < dark_solid.a, "glass is more translucent");
    assert!(light_glass.a < light_solid.a, "light glass is more translucent");
    assert!(light_solid.r > dark_solid.r, "light theme paints the light tint");
}

#[test]
fn the_bar_view_uses_the_configured_effect_backend() {
    use omn_config::{EffectMode, SurfaceEffects};

    let render = |mode: EffectMode, supported: bool| {
        let mut bar = init();
        let mut effects = SurfaceEffects::bar_defaults();
        effects.mode = mode;
        effects.blur_sigma = 24.0;
        let borders = settings::Borders::detached(true);
        borders.set_bar_effects(effects);
        bar.borders = borders;
        let mut rt = rune::Runtime::new(
            bar,
            view,
            (1280.0, WINDOW_H),
            rune::Env::new(true, 1.0),
        );
        rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, supported);
        rt.frame(0.0);
        let blur = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("bar"))
            .expect("the bar element renders")
            .backdrop_blur;
        (blur, !rt.system_materials().is_empty())
    };

    let (blur, material) = render(EffectMode::Auto, true);
    assert_eq!(blur, 0.0);
    assert!(material, "auto with support uses system_material");
    let (blur, material) = render(EffectMode::Auto, false);
    assert_eq!(blur, 0.0);
    assert!(!material, "auto without support falls back to opaque");
    let (blur, material) = render(EffectMode::Compositor, false);
    assert_eq!(blur, 0.0);
    assert!(material, "compositor always requests the material");
    let (blur, material) = render(EffectMode::Simulated, true);
    assert_eq!(blur, 24.0);
    assert!(!material, "simulated never requests the compositor material");
    let (blur, material) = render(EffectMode::Opaque, true);
    assert_eq!(blur, 0.0);
    assert!(!material, "opaque uses no blur or material");
}

#[test]
fn the_effect_preview_scenes_pin_simulated_and_opaque_modes() {
    use omn_config::EffectMode;

    let find = |name: &str| {
        previews::SCENES
            .iter()
            .find(|(scene_name, _)| *scene_name == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"))
    };
    for (name, mode) in [
        ("bar-simulated", EffectMode::Simulated),
        ("bar-opaque", EffectMode::Opaque),
    ] {
        let mut bar = init();
        find(name)(&mut bar);
        assert_eq!(bar.borders.bar_effects().mode, mode, "{name}");
        assert_eq!(bar.borders.popups_effects().mode, mode, "{name}");
    }

    let mut bar = init();
    find("bar-simulated")(&mut bar);
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, true);
    rt.frame(0.0);
    let elements = rt.elements();
    let bar_el = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("bar"))
        .expect("the bar element renders");
    assert_eq!(bar_el.backdrop_blur, 24.0);
    assert!(rt.system_materials().is_empty(), "simulated never asks the compositor");
    assert!(elements
        .iter()
        .any(|element| element.key.as_deref() == Some("simulated-bar-backdrop")));

    let mut bar = init();
    find("bar-opaque")(&mut bar);
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.set_window_backdrop_supported(rune::WindowBackdrop::Blur, true);
    rt.frame(0.0);
    let elements = rt.elements();
    let bar_el = elements
        .iter()
        .find(|element| element.key.as_deref() == Some("bar"))
        .expect("the bar element renders");
    assert_eq!(bar_el.backdrop_blur, 0.0);
    assert!(rt.system_materials().is_empty());
    assert!(!elements
        .iter()
        .any(|element| element.key.as_deref() == Some("simulated-bar-backdrop")));

    let find_control = |name: &str| {
        previews::CONTROL_SCENES
            .iter()
            .find(|(scene_name, _)| *scene_name == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"))
    };
    for (name, mode) in [
        ("controls-simulated", EffectMode::Simulated),
        ("controls-opaque", EffectMode::Opaque),
    ] {
        let mut state = previews::controls_preview_init();
        find_control(name)(&mut state);
        assert_eq!(state.borders.popups_effects().mode, mode, "{name}");
    }
}

#[test]
fn the_compact_scene_collapses_the_wheels_and_renders_the_stack() {
    let find = |name: &str| {
        previews::SCENES
            .iter()
            .find(|(scene_name, _)| *scene_name == name)
            .map(|(_, scene)| *scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"))
    };
    let mut bar = init();
    find("bar-dark-compact")(&mut bar);
    assert!(bar.wheels.collapsed(), "the scene collapses the wheels");
    let mut rt = rune::Runtime::new(
        bar,
        view,
        (1280.0, WINDOW_H),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(
        rt.presented("label-cpu-compact").is_some()
            && rt.presented("label-ram-compact").is_some(),
        "the compact stack renders"
    );
    assert!(
        rt.presented("wheel-cpu").is_none() && rt.presented("wheel-ram").is_none(),
        "the wheel windows do not render"
    );
}
