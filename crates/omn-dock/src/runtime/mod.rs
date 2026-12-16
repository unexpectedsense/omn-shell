//! The dock's runtime: one bottom overlay per display and the watcher that follows `dock.jsonc`.

mod pins;
mod row;

use std::sync::Arc;
use std::time::Duration;

use rune::{
    Align, AnyWindowSpec, App, AppSpec, Display, DisplayTarget, ExclusiveZone, OverlayHandle,
    OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer,
    WindowBackdrop, WindowSpec,
};

use crate::apps;
use crate::dock::config::Config;
use crate::dock::{self, Anchor, Dock};
use crate::wm;
use crate::wm::Wm;

/// Whether the dock has anything to draw. An empty `pinnedApps` hides the overlays instead of
/// leaving an empty pill on the bottom edge.
fn visible(config: &Config) -> bool {
    !config.pinned.is_empty()
}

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
fn overlay(
    app: &mut App<Dock>,
    display: &Display,
    config: &Config,
    wm: Option<&Arc<dyn wm::Wm>>,
) -> OverlayHandle<Dock> {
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
    // The icons decode at this display's scale, and `setup` hands the dock the overlay's waker
    // so a decode that lands repaints the frame it appears in.
    let mut dock = config.dock().with_scale(display.scale as f32);
    if let Some(wm) = wm {
        dock = dock.with_wm(wm.clone());
    }
    let handle = app.overlay(spec.setup(Dock::setup), dock);
    // An empty `pinnedApps` hides the dock. The surface is still created (the specs above
    // prewarm), so `setup` runs and the watcher's first resolution lands through it; `apply`
    // shows the dock again when a config edit adds pins.
    if visible(config) {
        handle.show();
    }
    handle
}

pub(crate) fn run(start_wm: bool) {
    rune::run_windows_with(RunOptions { accessory: true }, move |displays| {
        let (config, warnings) = Config::load();
        for warning in warnings {
            eprintln!("omn-dock: {warning}");
        }
        let (backend, niri) = if start_wm {
            let (detected, warnings) =
                wm::detect(&|key| rune::env::var(key), &|path| path.exists());
            for warning in warnings {
                eprintln!("omn-dock: {warning}");
            }
            let (selection, warnings) = detected.backend();
            for warning in warnings {
                eprintln!("omn-dock: {warning}");
            }
            (Some(selection.wm), selection.niri)
        } else {
            (None, None)
        };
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
            .map(|display| overlay(&mut app, display, &config, backend.as_ref()))
            .collect();
        watch_config(&docks, config);
        if let Some(wm) = &backend {
            deliver_windows(&docks, wm.windows());
        }
        if let Some(niri) = niri {
            let weak = Arc::downgrade(&niri);
            let docks = docks.clone();
            niri.subscribe(Box::new(move |_| {
                if let Some(niri) = weak.upgrade() {
                    deliver_windows(&docks, niri.windows());
                }
            }));
        }
        let windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-dock", app).into()];
        windows
    });
}

/// Hand the backend's current windows to every display's dock. `set_windows` commits only when the
/// list differs, so a repeated event costs a comparison and no frame.
fn deliver_windows(docks: &[OverlayHandle<Dock>], windows: Vec<wm::Window>) {
    for dock in docks {
        let windows = windows.clone();
        dock.update_if(move |s, _| s.set_windows(windows));
    }
}

/// Follows `dock.jsonc` while the dock runs. The file is only touched here, on this thread: a
/// press never stats or reads it, and a handler that only moves a `Live` never sees it.
///
/// The first resolution runs before the loop, so the built-in settings (or a file that is already
/// there) reach the docks without waiting two seconds. A later edit re-resolves only when the
/// pinned list or the icon overrides moved; the other keys still apply through [`apply`].
fn watch_config(docks: &[OverlayHandle<Dock>], applied: Config) {
    let docks = docks.to_vec();
    let path = Config::path();
    std::thread::spawn(move || {
        let mut applied = applied;
        resolve_and_deliver(&docks, &applied);
        // No path: the first resolution was the whole job. The dock keeps its built-in row, and
        // there is no file to follow.
        let Some(path) = path else {
            return;
        };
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
            let lists_changed = next.pinned != applied.pinned || next.special != applied.special;
            let next = keep_startup_keys(next, &mut applied);
            if lists_changed {
                resolve_and_deliver(&docks, &next);
            }
            apply(&docks, next);
        }
    });
}

/// Resolve the pinned apps and hand the result to every display's dock. This runs on the watcher
/// thread: the `.desktop` and icon-theme scans never touch the event thread.
fn resolve_and_deliver(docks: &[OverlayHandle<Dock>], config: &Config) {
    let (entries, warnings) = apps::resolve_env(&config.pinned, &config.special);
    for warning in warnings {
        eprintln!("omn-dock: {warning}");
    }
    deliver(docks, entries);
}

/// Replace the row on every display's dock. `set_apps` decodes only when the list, the icon size
/// or the scale moved, so a dock already drawing these entries commits nothing.
fn deliver(docks: &[OverlayHandle<Dock>], entries: Vec<apps::Entry>) {
    let entries = Arc::new(entries);
    for dock in docks {
        let entries = entries.clone();
        dock.update_if(move |s, _| s.set_apps(entries));
    }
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
    *applied = next.clone();
    next
}

/// What a reloaded configuration asks of one overlay. It is a plain value so a test can check the
/// resize and the show/hide decision without a live overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Plan {
    size: (f32, f32),
    zone: u32,
    backdrop: WindowBackdrop,
    shown: bool,
}

fn plan(config: &Config) -> Plan {
    let geometry = config.geometry();
    Plan {
        size: (geometry.surface_w(), geometry.window_h()),
        zone: (geometry.pill_h() + geometry.bottom_gap) as u32,
        backdrop: if config.blur {
            WindowBackdrop::Blur
        } else {
            WindowBackdrop::None
        },
        shown: visible(config),
    }
}

/// Push one reloaded configuration to every display's dock. The geometry keys resize the surface,
/// the exclusive zone and the backdrop; the state update re-runs the view; and an empty pinned
/// list hides the overlay (or brings it back when pins are added).
///
/// The interim bridge until the row hub carries the dynamic row: the reloaded file's geometry and
/// the dock's current row land in one `update`, so the keys and the pose cannot disagree for a
/// frame. Its item count still comes from the pin count, not from the row.
fn apply(docks: &[OverlayHandle<Dock>], config: Config) {
    let plan = plan(&config);
    for dock in docks {
        dock.resize(plan.size);
        dock.set_exclusive_zone(ExclusiveZone::Reserve(plan.zone));
        dock.set_window_backdrop(plan.backdrop);
        let config = config.clone();
        dock.update(move |s, _| {
            let apps = s.apps.clone();
            let windows = s.windows.clone();
            let geometry = config.geometry();
            // `update` repaints either way, so the two `bool`s are dropped, not short-circuited:
            // both calls run, so the keys and the pose land in one frame.
            s.set_config(&config);
            s.set_state(apps, windows, geometry);
        });
        if plan.shown {
            dock.show();
        } else {
            dock.hide();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apps;

    fn pins(n: usize) -> Vec<apps::Pin> {
        (0..n)
            .map(|index| apps::Pin {
                id: format!("fixture-{index}"),
                cmd: None,
            })
            .collect()
    }

    #[test]
    fn an_empty_pinned_list_hides_the_dock() {
        assert!(!visible(&Config::default()));
        let one = Config {
            pinned: vec![apps::Pin {
                id: "fixture-a".into(),
                cmd: None,
            }],
            ..Config::default()
        };
        assert!(visible(&one));
    }

    #[test]
    fn an_empty_list_hides_and_resizes_to_one_item() {
        use crate::dock::layout;

        let empty = plan(&Config::default());
        assert!(!empty.shown);
        assert_eq!(
            Config::default().geometry().items,
            layout::ITEMS_MIN,
            "the hidden surface still has a legal size"
        );

        let one = plan(&Config {
            pinned: pins(1),
            ..Config::default()
        });
        assert!(one.shown);
        assert_eq!(
            one.size, empty.size,
            "a one-item row is the same legal size as the hidden surface"
        );

        let two = plan(&Config {
            pinned: pins(2),
            ..Config::default()
        });
        assert!(two.shown);
        assert!(two.size.0 > empty.size.0);
        assert!(two.zone >= empty.zone);
    }

    #[test]
    fn a_reload_keeps_the_anchor_the_surface_was_built_with() {
        let mut applied = Config::default();
        let next = Config {
            anchor: Anchor::Pointer,
            pinned: pins(9),
            ..Config::default()
        };
        let kept = keep_startup_keys(next, &mut applied);
        assert_eq!(kept.anchor, Anchor::Center);
        assert_eq!(kept.items(), 9, "the other keys still apply");
        assert_eq!(applied.anchor, Anchor::Center);
        assert_eq!(applied.items(), 9);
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
