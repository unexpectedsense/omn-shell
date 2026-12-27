//! `omn-dock`: a bottom dock for the niri compositor.
//!
//! One `wlr-layer-shell` surface per display, anchored to the bottom edge and centred, drawing a
//! rounded pill with the pinned apps' icons in `pinnedApps` order. Every length derives from one
//! icon size with the AGS proportions: gap 4/24, horizontal padding 7/24, 7/24 above the row and
//! 6/24 below it (the running-app dot strip), a 5/24 radius and a flush bottom edge.
//!
//! Each pin is an app id. Its `.desktop` entry is looked up by `<id>.desktop` (case-insensitively)
//! in `$XDG_DATA_HOME/applications` and then every `$XDG_DATA_DIRS/*/applications`, falling back
//! to a matching `Name` and then a matching `StartupWMClass`; the entry supplies `Name`, `Icon`,
//! `Exec` and `StartupWMClass`. The `Icon` name travels through the GTK icon theme
//! (`gtk-icon-theme-name` from `gtk-4.0`, then `gtk-3.0` `settings.ini`, else
//! `org.gnome.desktop.interface icon-theme` from GSettings, else `hicolor`), its `Inherits`
//! chain, then `$XDG_DATA_HOME/icons`, `~/.icons`, `<XDG_DATA_DIRS>/icons` and their `pixmaps`,
//! probing the theme's own `index.theme` directories (scalable first, then rasters largest first,
//! flat `apps` last) or the freedesktop layout when it declares none. The icon is drawn in its
//! theme box into the item square, with no per-pixel ink crop, exactly where AGS draws it; a
//! `specialIcon` entry for the id (or its `StartupWMClass`, ignoring case and a `.desktop`
//! suffix) overrides the theme name. An id that resolves to nothing draws its first letter on a
//! muted tint instead, so the slot never goes blank. The scans run on the watcher thread, not
//! during a frame, and the decoded images are cached by list, decode size and display scale; a
//! decode in flight paints nothing rather than moving the row. An SVG rasterizes at the size the
//! magnified square reaches (`2.2 * 1.12` times the icon size), capped at 256 device pixels, so
//! the zoom never upscales a rest-size bitmap; at rest the raster is minified through its mips.
//!
//! Under the pointer the row magnifies with the AGS curve: the icon under the pointer reaches
//! `2.2`, its neighbours less, all icons grow another `1.12` on a slower easing, and the tallest
//! icon rises by `0.12 * width * t^1.5`. `Magnify::Full` spreads the row and widens the pill;
//! `"mode": "in-place"` keeps the icons on their slots and only scales them.
//!
//! `"anchor": "pointer"` changes what the spreading row is anchored to: instead of staying
//! centred, the rest point under the pointer keeps its screen position through one continuous map,
//! every icon draws the post-image of its rest interval, and the pill's borders are the post-image
//! of the first and last rest edges. A truncated end contracts only its near border. Pointer mode
//! has no ambient `1.12` growth, so its pointwise peak is `2.2` and its surface is the smaller
//! `623.8 x 101.136` at 15 items and 24 pt with the hover label's headroom (the rest pill plus the
//! bell's `50.4` area on each side); the rest pill is 523 wide in both modes. Only one gain
//! is animated, at 60 fps while it ramps. Each entry with a running window gets a dot in the
//! indicator strip, and the entry under the pointer shows its name above the peak.
//!
//! The surface is exactly as wide as the worst-case magnified row and taller than the pill: the
//! extra space above is transparent except for the hover label's one-line panel, takes no input
//! and reserves no zone, so a magnified icon grows upward without resizing the surface. Input is
//! the union of the pill, the drawn icons and their rise, so a magnified icon above the pill keeps
//! the curve alive instead of flickering; the band opens instantly and stays armed for 120 ms
//! after the pointer leaves, so a re-entry in the headroom does not restart from rest. The row
//! then returns to rest in 150 ms and the shared expansion in 200 ms. Only the pill is reserved
//! (`exclusive_zone(ExclusiveZone::Reserve(PILL_H))`).
//!
//! The settings live in `~/.config/omynix/apps/omn-dock/dock.jsonc`, or `$OMN_DOCK_CONFIG`:
//! JSONC, written with documented defaults on the first run and followed while the dock runs. It
//! holds `pinnedApps` (an ordered array of `{ "id", "cmd"? }`, 0..=60), `specialIcon` (app id to
//! icon-theme name), one dot per entry with a window (`dots.show`, on by default), the hover
//! label and the 36 pt of headroom it reserves (`tooltip.enabled`, on by default), the icon size
//! (16..=96, default 24), the magnification mode, the anchor, the three exit timings, the glass
//! and blur fills, the theme and the internal sweep. An invalid value warns once and keeps its
//! default; an out-of-range one clamps. The anchor and the sweep are read at start-up because
//! they size the surface and decide whether the overlay registers a poll; every other key applies
//! to a running dock, including a changed pinned list, which re-resolves and resizes the row
//! without a restart. The dock hides when there is neither a pin nor an open window.
//!
//! The dock detects its compositor from the environment (`wm::detect`) and, on niri, follows
//! `niri msg --json event-stream` from a background thread: a snapshot at connect, then events,
//! with a growing wait before a reconnect. The window set feeds the join (`Entry::matches`, one
//! function for the dot, the menu and the click): a left press focuses the entry's first
//! window, or else runs the pin's `cmd`, the `.desktop` `Exec` (its parsed arguments, with the raw
//! text as the fallback) and the id, in that order, and every path only queues its work. Each
//! entry with a window gets its dot in the indicator strip, and the entry under the pointer shows
//! its name above the peak, inside the headroom the label reserves.
//!
//! A secondary press opens that entry's window menu, its own overlay per display: a snapshot at
//! open of the entry's windows, the focused one marked, then `Pin It`/`Unpin It` and, with
//! windows, `Close`. Escape, a press outside, a change in the entry's window count, a row
//! change, a reload, a hide or any action closes it, and a focus change only moves the mark.
//! The row is dynamic — the pins in `pinnedApps` order, then one entry per unpinned app that has
//! a window — so an opening window widens the surface and its close narrows it again. `Pin It` is
//! the only file write on a press path: one read of `dock.jsonc` and one atomic rewrite of the
//! `pinnedApps` array, after which the watcher reloads it. A scene, a headless run or a session
//! with no window manager starts none of it.
//!
//! ```sh
//! cargo run -p omn-dock
//! OMN_DOCK_CONFIG=/tmp/dock.jsonc cargo run -p omn-dock
//! omn-dock --migrate-ags            # carry the AGS pinned list into dock.jsonc.new
//! cargo run -p omn-dock -- --scene dock-pointer-8 \
//!   --snap crates/omn-dock/snapshots/dock-pointer-8.png \
//!   --size 623.8x101.136 --scale 2 --theme dark --at 1.0
//! scripts/verify-dock-snapshots.sh
//! ```

#![forbid(unsafe_code)]

mod apps;
mod dock;
mod runtime;
mod visibility;
mod wm;

const ABOUT: &str = "A bottom dock for the niri compositor.";

const HELP: &str = "\
Usage:
  omn-dock
  omn-dock [COMMAND]
  omn-dock --migrate-ags [SOURCE]
  omn-dock [OPTIONS]

No command starts the dock.

Commands:
  show       Show the dock on every display
  hide       Hide the dock on every display
  toggle     Toggle the dock on every display
  status     Print whether the dock is shown or hidden
  help       Show this help
  version    Show the version

Options:
      --migrate-ags [SOURCE]  Copy the AGS pinned list into dock.jsonc.new
                              (default source: ~/.config/omn-dock-ags/config.json)
  -h, --help                  Show this help (also: help)
  -v, --version               Show the version (also: version)

Environment:
  OMN_DOCK_CONFIG  Dock configuration file
  OMN_DOCK_SOCKET  Control socket (default: $XDG_RUNTIME_DIR/omn-dock.sock)
";

fn main() {
    if omn_config::cli::handle_meta("omn-dock", env!("CARGO_PKG_VERSION"), ABOUT, HELP) {
        return;
    }
    // The migration is a one-shot file operation, dispatched before any window exists: a
    // `--migrate-ags` run on a headless box must never wait for a compositor.
    let mut args = std::env::args_os().skip(1);
    if let Some(first) = args.next()
        && first == "--migrate-ags"
    {
        let source = args.next();
        match apps::migrate::run(source.as_deref()) {
            Ok(path) => println!("wrote {}", path.display()),
            Err(err) => {
                eprintln!("omn-dock: {err}");
                std::process::exit(1);
            }
        }
        return;
    }
    // `omn-dock show|hide|toggle|status` talks to the running dock before any window exists.
    if let Some(command) = std::env::args().nth(1).filter(|arg| !arg.starts_with('-')) {
        std::process::exit(runtime::control::client_mode(&command));
    }
    runtime::run(wm::starts(rune::is_headless(), std::env::args()));
}
