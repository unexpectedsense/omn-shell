//! `omn-dock`: a bottom dock for the niri compositor.
//!
//! Step 3 of the dock spike: one `wlr-layer-shell` surface per display, anchored to the bottom
//! edge and centred, drawing a rounded pill with placeholder squares (1, 2, 3...) whose colours
//! cycle. Every length derives from one icon size with the AGS proportions: gap 4/24, horizontal
//! padding 7/24, 7/24 above the row and 6/24 below it (the running-app dot strip), a 5/24 radius
//! and a flush bottom edge.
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
//! `530.8 x 65.136` at 15 items and 24 pt (the rest row plus the bell's `50.4` area on each side);
//! the rest row is still 430 wide in both modes. Only one gain is animated, at 60 fps while it
//! ramps.
//!
//! The surface is exactly as wide as the worst-case magnified row and taller than the pill: the
//! extra space above is transparent, takes no input and reserves no zone, so a magnified icon
//! grows upward without resizing the surface. Input is the union of the pill, the drawn icons and
//! their rise, so a magnified icon above the pill keeps the curve alive instead of flickering;
//! the band opens instantly and stays armed for 120 ms after the pointer leaves, so a re-entry in
//! the headroom does not restart from rest. The row then returns to rest in 150 ms and the shared
//! expansion in 200 ms. Only the pill is reserved
//! (`exclusive_zone(ExclusiveZone::Reserve(PILL_H))`).
//!
//! The settings live in `~/.config/omynix/apps/omn-dock/dock.jsonc`, or `$OMN_DOCK_CONFIG`:
//! JSONC, written with documented defaults on the first run and followed while the dock runs. It
//! holds the icon size (16..=96, default 24), the placeholder count (1..=60, default 15), the
//! magnification mode, the anchor, the three exit timings, the glass and blur fills, the theme
//! and the internal sweep. An invalid value warns once and keeps its default; an out-of-range one
//! clamps. The anchor and the sweep are read at start-up because they size the surface and decide
//! whether the overlay registers a poll; every other key applies to a running dock.
//!
//! ```sh
//! cargo run -p omn-dock
//! OMN_DOCK_CONFIG=/tmp/dock.jsonc cargo run -p omn-dock
//! cargo run -p omn-dock -- --scene dock-pointer-8 \
//!   --snap crates/omn-dock/snapshots/dock-pointer-8.png \
//!   --size 530.8x65.136 --scale 2 --theme dark --at 1.0
//! scripts/verify-dock-snapshots.sh
//! ```

#![forbid(unsafe_code)]

mod dock;
mod runtime;

fn main() {
    runtime::run();
}
