//! The dock's runtime: one bottom overlay per display and the watcher that follows `dock.jsonc`.

use std::time::Duration;

use rune::{
    Align, AnyWindowSpec, App, AppSpec, Display, DisplayTarget, ExclusiveZone, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer,
    WindowBackdrop, WindowSpec,
};

use crate::dock::config::Config;
use crate::dock::{self, Anchor, Dock};

/// Maps a display to the target Rune places an overlay on: its id, or the primary output.
fn target(display: &Display) -> DisplayTarget {
    match &display.id {
        Some(id) => DisplayTarget::Id(id.clone()),
        None => DisplayTarget::Primary,
    }
}

/// This display's dock: the pill anchored to the bottom edge, centred on the display, with the
/// row itself anchored to the centre or the pointer. The overlay is exactly as wide as the
/// worst-case magnified row, so no pointer position can outgrow it.
fn overlay(app: &mut App<Dock>, display: &Display, config: Config) -> OverlayHandle<Dock> {
    let geometry = config.geometry();
    let spec = OverlaySpec {
        name: "omn-dock",
        size: (geometry.surface_w(), geometry.window_h()),
        edge: ScreenEdge::Bottom,
        margin: 0.0,
        align: Align::Center,
        inset: 0.0,
        interactive: true,
        view: dock::view::view,
    }
    .options(OverlayOptions {
        display: target(display),
        // Input is only where the view marks `.hit()`: the band, never the headroom.
        input: OverlayInput::Regions,
        prewarm: true,
        ..Default::default()
    })
    // Above ordinary windows, like the bar, so toasts and notifications can cover it.
    .wayland_layer(WaylandLayer::Top)
    // The visible pill and the gap under it reserve space along the bottom edge; the
    // transparent headroom above stays out of the zone.
    .exclusive_zone(ExclusiveZone::Reserve(
        (geometry.pill_h() + geometry.bottom_gap) as u32,
    ));
    // `style.blur`: ask the compositor for a blurred backdrop behind the translucent glass
    // (`ext_background_effect_v1`, with the KDE blur fallback). niri 26.04 advertises the protocol
    // and receives `set_blur_region`, but only blurs a namespace whose `layer-rule` enables it; the
    // dock's namespace is `omn-dock`, and the block is documented in the design note, not applied.
    let spec = if config.blur {
        spec.window_backdrop(WindowBackdrop::Blur)
    } else {
        spec
    };
    // The centred row is driven by `.hit()` handlers, so with no sweep it registers no poll at all
    // and rests between gestures. The pointer row animates one gain and snaps the bound values from
    // it, and the cost measurement's sweep drives the curve itself, so both register the poll;
    // while no ramp is running the poll returns false without a wake and costs nothing.
    let spec = if config.sweep || config.anchor == Anchor::Pointer {
        spec.poll(dock::poll)
    } else {
        spec
    };
    let handle = app.overlay(spec, config.dock());
    handle.show();
    handle
}

pub(crate) fn run() {
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let (config, warnings) = Config::load();
        for warning in warnings {
            eprintln!("omn-dock: {warning}");
        }
        let geometry = config.geometry();
        let mut app = App::new(AppSpec {
            scenes: dock::previews::SCENES,
            ..AppSpec::new(
                "omn-dock",
                (geometry.surface_w(), geometry.window_h()),
                dock::init,
                dock::view::view,
            )
        })
        .windowless();
        let docks: Vec<OverlayHandle<Dock>> = displays
            .iter()
            .map(|display| overlay(&mut app, display, config))
            .collect();
        watch_config(&docks, config);
        let windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-dock", app).into()];
        windows
    });
}

/// Follows `dock.jsonc` while the dock runs. The file is only touched here, on this thread: a
/// press never stats or reads it, and a handler that only moves a `Live` never sees it.
fn watch_config(docks: &[OverlayHandle<Dock>], applied: Config) {
    let Some(path) = Config::path() else {
        return;
    };
    let docks = docks.to_vec();
    std::thread::spawn(move || {
        let mut applied = applied;
        let mut last = Config::stamp(Some(&path));
        loop {
            std::thread::sleep(Duration::from_secs(2));
            let stamp = Config::stamp(Some(&path));
            if stamp == last {
                continue;
            }
            last = stamp;
            let (next, warnings) = match Config::read() {
                Ok(result) => result,
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                    // Removed while running: fall back to the built-in settings, but never write
                    // the file again behind the user's back.
                    (Config::default(), Vec::new())
                }
                Err(err) => {
                    eprintln!("omn-dock: {err}");
                    continue;
                }
            };
            for warning in warnings {
                eprintln!("omn-dock: {warning}");
            }
            let next = keep_startup_keys(next, &mut applied);
            apply(&docks, next);
        }
    });
}

/// The two keys the surfaces were built with. `anchor` sizes the overlay and, with `sweep`,
/// decides whether it registers a poll, so a change needs a restart.
fn keep_startup_keys(mut next: Config, applied: &mut Config) -> Config {
    if next.anchor != applied.anchor {
        let name = match applied.anchor {
            Anchor::Center => "center",
            Anchor::Pointer => "pointer",
        };
        eprintln!("omn-dock: `magnify.anchor` changes need a restart; keeping {name}");
        next.anchor = applied.anchor;
    }
    if next.sweep != applied.sweep {
        eprintln!(
            "omn-dock: `sweep` changes need a restart; keeping {}",
            applied.sweep
        );
        next.sweep = applied.sweep;
    }
    *applied = next;
    next
}

/// Push one reloaded configuration to every display's dock. The geometry keys resize the surface,
/// the exclusive zone and the backdrop; the state update re-runs the view.
fn apply(docks: &[OverlayHandle<Dock>], config: Config) {
    let geometry = config.geometry();
    let backdrop = if config.blur {
        WindowBackdrop::Blur
    } else {
        WindowBackdrop::None
    };
    for dock in docks {
        dock.resize((geometry.surface_w(), geometry.window_h()));
        dock.set_exclusive_zone(ExclusiveZone::Reserve(
            (geometry.pill_h() + geometry.bottom_gap) as u32,
        ));
        dock.set_window_backdrop(backdrop);
        dock.update(move |s, _| s.reload(&config));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reload_keeps_the_anchor_the_surface_was_built_with() {
        let mut applied = Config::default();
        let next = Config {
            anchor: Anchor::Pointer,
            items: 9,
            ..Config::default()
        };
        let kept = keep_startup_keys(next, &mut applied);
        assert_eq!(kept.anchor, Anchor::Center);
        assert_eq!(kept.items, 9, "the other keys still apply");
        assert_eq!(applied.anchor, Anchor::Center);
        assert_eq!(applied.items, 9);
    }

    #[test]
    fn a_reload_keeps_the_sweep_the_poll_was_registered_with() {
        let mut applied = Config::default();
        let next = Config {
            sweep: true,
            glass: true,
            ..Config::default()
        };
        let kept = keep_startup_keys(next, &mut applied);
        assert!(!kept.sweep);
        assert!(kept.glass);
        assert!(!applied.sweep);
    }
}
