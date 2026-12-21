//! The dock's runtime: one bottom overlay and one menu overlay per display, the row hub that
//! feeds them and the watcher that follows `dock.jsonc`.

pub(crate) mod control;
mod menu;
mod pins;
mod row;

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::time::Duration;

use rune::{
    Align, AnyWindowSpec, App, AppSpec, Display, DisplayTarget, ExclusiveZone, KeyPolicy,
    OverlayHandle, OverlayInput, OverlayOptions, OverlaySpec, RunOptions, ScreenEdge, WaylandLayer,
    WindowBackdrop, WindowSpec,
};

use crate::apps;
use crate::dock::config::Config;
use crate::dock::menu::Menu;
use crate::dock::{self, Anchor, Dock};
use crate::wm;
use crate::wm::Wm;
use pins::PinBoard;
use row::Hub;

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
    menu: &OverlayHandle<Menu>,
    wm: Option<&Arc<dyn Wm>>,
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
        // Modifiers such as Ctrl are only sent to the focused surface on Wayland. Exclusive
        // starts unheld (so mapping never steals focus); the dock asks for the keys on pointer
        // enter and releases them on leave.
        keys: KeyPolicy::Exclusive,
        // A dock that starts with no pin is hidden, and prewarming it would map a surface
        // before the first push can hide it. Rune prewarms a hidden overlay again while its
        // availability is still unknown — the startup hide cancels the pending layer before its
        // first configure — so the surface would stay mapped and reserve its strip with nothing
        // drawn. Without prewarm the first `show` makes it at the geometry the push already
        // resized to. A pinned dock starts shown, so it keeps the prewarmed surface.
        prewarm: !config.pinned.is_empty(),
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
    // Modifier keys reach `on_key` so Ctrl freezes or restores the row even while the pointer
    // stays still; the poll runs every overlay so auto-hide deadlines and reveal/collapse work
    // while enabled, and the pointer row and the cost sweep keep their own wake rules. An idle
    // poll returns false without asking for a wake, so a resting dock still draws nothing.
    let spec = spec
        .modifier_keys()
        .on_key(dock::on_key)
        .poll(dock::poll);
    // The icons decode at this display's scale, and `setup` hands the dock the overlay's waker
    // so a decode that lands repaints the frame it appears in. The menu, the launcher and the
    // display's size are this display's; only the row and the visibility come from the hub.
    let mut dock = config
        .dock()
        .with_scale(display.scale as f32)
        .with_menu(menu.clone())
        .with_display(menu::logical_size(display))
        .with_launcher(Arc::new(apps::launch::Spawn));
    if let Some(wm) = wm {
        dock = dock.with_wm(wm.clone());
    }
    // The hub's first push decides whether the dock shows. A dock that starts with pins is
    // prewarmed here and shown by that push; an empty one starts with no surface at all and is
    // hidden before it can reserve its strip, its first show making the surface on demand.
    let handle = app.overlay(spec.setup(Dock::setup), dock);
    // The dock asks for this handle's keyboard focus while the pointer is over its band, so
    // Wayland delivers the modifier state used by the Ctrl freeze.
    let keyed = handle.clone();
    handle.update_if(move |s, _| {
        s.attach_keys(keyed.clone());
        false
    });
    // The menu freezes this dock while its card is up and resumes it when the card closes. The
    // link is completed here, after both surfaces exist, and commits nothing while it is hidden.
    let installed = handle.clone();
    menu.update_if(move |m, _| {
        m.set_dock(installed.clone());
        false
    });
    handle
}

pub(crate) fn run(start_wm: bool) {
    let serve_control = !std::env::args().any(|arg| arg == "--scene" || arg == "--snap");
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
        // The menus' pin toggles write the file and wake the watcher through this one channel.
        // The board is shared, so two displays can never interleave a read-modify-write.
        let (wake, rx) = mpsc::channel();
        let board: Arc<dyn apps::pins::Pins> = Arc::new(PinBoard::new(Config::path(), wake));
        // The menus are created first: each dock's state carries its display's handle.
        let menus: Vec<OverlayHandle<Menu>> = displays
            .iter()
            .map(|display| {
                menu::overlay(
                    &mut app,
                    display,
                    &config,
                    backend.as_ref(),
                    Some(board.clone()),
                )
            })
            .collect();
        let docks: Vec<OverlayHandle<Dock>> = displays
            .iter()
            .zip(&menus)
            .map(|(display, menu)| overlay(&mut app, display, &config, menu, backend.as_ref()))
            .collect();
        let names: Vec<Option<String>> = displays.iter().map(|display| display.name.clone()).collect();
        let hub = Hub::new(docks.clone(), menus, names, config.clone());
        // Each dock state reaches the hub for pointer/menu notifications and its auto-hide poll.
        let link = hub.link();
        for (index, dock) in docks.iter().enumerate() {
            let link = link.clone();
            dock.update_if(move |s, _| {
                s.attach_visibility(link, index);
                false
            });
        }
        if serve_control {
            let control: Arc<dyn control::Control> = hub.clone();
            control::start(control);
        }
        watch_config(hub.clone(), config, rx);
        if let Some(wm) = &backend {
            hub.set_windows(wm.windows());
        }
        if let Some(niri) = niri {
            let weak = Arc::downgrade(&niri);
            niri.subscribe(Box::new(move |_| {
                if let Some(niri) = weak.upgrade() {
                    hub.set_windows(niri.windows());
                }
            }));
        }
        let windows: Vec<AnyWindowSpec> = vec![WindowSpec::from_app("omn-dock", app).into()];
        windows
    });
}

/// Follows `dock.jsonc` while the dock runs. This thread is where the file is read while the dock
/// runs; the one exception is the pin toggle, which does its read plus its atomic rewrite inline
/// on the press that flips it, and a handler that only moves a `Live` never sees the file.
///
/// The first resolution runs before the loop, so the built-in settings (or a file that is already
/// there) reach the hub without waiting two seconds. A later edit re-resolves only when the
/// pinned list or the icon overrides moved; every other key still applies through
/// [`Hub::set_config`]. The pin board wakes this thread after a toggle, so a pin's own edit
/// re-resolves at once instead of on the next poll.
fn watch_config(hub: Arc<Hub>, applied: Config, rx: Receiver<()>) {
    let path = Config::path();
    std::thread::spawn(move || {
        let mut applied = applied;
        let (first, warnings) = apps::resolve_env(&applied.pinned, &applied.special);
        for warning in warnings {
            eprintln!("omn-dock: {warning}");
        }
        hub.set_pins(first, &applied);
        // No path: the first resolution was the whole job. The dock keeps its built-in row, and
        // there is no file to follow.
        let Some(path) = path else {
            return;
        };
        let mut last = Config::stamp(Some(&path));
        loop {
            if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(Duration::from_secs(2)) {
                // Nothing can wake us any more. Wait out the interval so the file is still read
                // on the same cadence, and the loop never becomes a spin.
                std::thread::sleep(Duration::from_secs(2));
            }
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
            // `keep_startup_keys` overwrites `applied`, so the comparison has to happen first.
            let lists_changed = next.pinned != applied.pinned || next.special != applied.special;
            let next = keep_startup_keys(next, &mut applied);
            if lists_changed {
                let (entries, warnings) = apps::resolve_env(&next.pinned, &next.special);
                for warning in warnings {
                    eprintln!("omn-dock: {warning}");
                }
                hub.set_pins(entries, &next);
            } else {
                hub.set_config(&next);
            }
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
    *applied = next.clone();
    next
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
