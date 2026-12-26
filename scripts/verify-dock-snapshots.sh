#!/usr/bin/env bash
# Regenerate the dock's snapshots and compare them with
# `crates/omn-dock/snapshots/SHA256SUMS`.
#
# Run it inside the development shell, because the binary needs the Wayland,
# GL/EGL and fontconfig libraries. The script finds the repository root, so it
# works from the root and from inside `crates/omn-dock`:
#
#     nix develop
#     scripts/verify-dock-snapshots.sh
#     cd crates/omn-dock && ../../scripts/verify-dock-snapshots.sh
#
# After an intended visual change, `UPDATE=1 scripts/verify-dock-snapshots.sh`
# rewrites `SHA256SUMS` for the captures it just rendered; commit the PNGs and the
# new list together.
#
# Every scene turns on a fixed opaque backdrop: the dock's headroom above the
# pill is transparent in the live dock, and without a wallpaper behind it the
# capture would be unreadable and its pixels under the transparent area unstable.
#
# The sizes are the scene's own worst-case surface (`Geometry::surface_w()` by
# `Geometry::window_h()`), so the capture matches the live overlay exactly:
# 15 items at 24 pt is 613.848 x 108.23232, the 20 pt scene is 511.70667 x
# 96.1936, the 32 pt scene is 818.1307 x 132.30975, 5 items is 305.04803 wide and
# 30 items is 1077.048 wide. Every height carries the hover label's 36 pt
# headroom above the peak. The separator's 9 pt slot (4 pt air on both sides of
# the 1 pt rule) and the settings icon's 24 pt slot are included; the
# separator-pins scene uses the optional 5-character label slot (56 pt).

set -uo pipefail

cd "$(dirname "$0")/.."

BIN=./target/debug/omn-dock
SNAPSHOTS=crates/omn-dock/snapshots
fail=0

cargo build --quiet -p omn-dock || exit 1

run() {
  "$@" >/dev/null 2>&1 || {
    echo "verify-dock-snapshots: failed to render: $*" >&2
    fail=1
  }
}

shot() {
  local name=$1 scene=$2 size=$3
  run "$BIN" --scene "$scene" --snap "$SNAPSHOTS/$name.png" \
    --size "$size" --scale 2 --theme dark --at 1.0
}

# 15 items at 24 pt: rest, the centre (item 8), near the left end (item 2) and
# the last one. The two ends are where the bell is truncated by the surface.
shot dock-dark    dock-dark     613.848x108.23232
shot dock-rest    dock-rest     613.848x108.23232
shot dock-near-end dock-near-end 613.848x108.23232
shot dock-last    dock-last     613.848x108.23232

# The size range around the 24 pt default.
shot dock-small   dock-small    511.70667x96.1936
shot dock-large   dock-large    818.1307x132.30975

# The item-count range: five is shorter than the falloff, thirty is the AGS row.
shot dock-5       dock-5        305.04803x108.23232
shot dock-5-rest  dock-5-rest   305.04803x108.23232
shot dock-30-rest dock-30-rest  1077.048x108.23232

# The separator and optional label message: both sides, pins + custom label, and the empty label.
shot dock-separator       dock-separator       366.808x108.23232
shot dock-separator-pins  dock-separator-pins  303.28802x108.23232
shot dock-separator-empty dock-separator-empty 243.28801x108.23232

# Auto-hide states: the collapsed trigger strip surface and the revealed row.
shot dock-auto-hidden dock-auto-hidden 613.848x108.23232
shot dock-auto-reveal dock-auto-reveal 613.848x108.23232

# The opt-in glass, at the same pose as dock-dark: `style.glass` is this fill, and
# `style.blur` sits the same fill over the compositor blur (not part of a headless frame,
# so dock-blur is byte-identical to dock-glass and pins the fill, not a simulated blur).
shot dock-glass   dock-glass    613.848x108.23232
shot dock-blur    dock-blur     613.848x108.23232

# The exit, on a controlled 1 ms clock at the default 120 ms grace and 150/200 ms tweens:
# 0 and 60 ms still hold the peak, 120 ms is the last grace frame, then the row descends.
shot dock-exit-0   dock-exit-0   613.848x108.23232
shot dock-exit-60  dock-exit-60  613.848x108.23232
shot dock-exit-120 dock-exit-120 613.848x108.23232
shot dock-exit-180 dock-exit-180 613.848x108.23232
shot dock-exit-240 dock-exit-240 613.848x108.23232
shot dock-exit-300 dock-exit-300 613.848x108.23232

# The opt-in pointer anchor (`magnify.anchor` = "pointer"), 15 items at 24 pt on its own
# `571.8 x 101.136` surface: no ambient expansion, the rest pill is 471 wide, and the
# continuous map keeps the rest point under the pointer fixed, so the pill fills the surface
# across the full bell and only the near border contracts on the end items.
# Items 8/5/3 are the full 571.8; item 2 is 561.398, item 1 is 535.5608, and 15/14/13 sit at the other end.
shot dock-pointer-8  dock-pointer-8  571.8x101.136
shot dock-pointer-5  dock-pointer-5  571.8x101.136
shot dock-pointer-3  dock-pointer-3  571.8x101.136
shot dock-pointer-2  dock-pointer-2  571.8x101.136
shot dock-pointer-1  dock-pointer-1  571.8x101.136
shot dock-pointer-15 dock-pointer-15 571.8x101.136
shot dock-pointer-14 dock-pointer-14 571.8x101.136
shot dock-pointer-13 dock-pointer-13 571.8x101.136

if [ "${UPDATE:-0}" = 1 ]; then
  sha256sum "$SNAPSHOTS"/*.png > "$SNAPSHOTS/SHA256SUMS"
  echo "dock snapshots: rewritten"
  exit 0
fi

if sha256sum -c --quiet "$SNAPSHOTS/SHA256SUMS"; then
  echo "dock snapshots: all identical"
else
  echo "dock snapshots: the capture differs (see above)" >&2
  fail=1
fi

# A capture the list forgot is a diff too: the hash check only sees listed files.
listed=$(awk '{print $2}' "$SNAPSHOTS/SHA256SUMS" | sort)
present=$(find "$SNAPSHOTS" -maxdepth 1 -type f -name '*.png' -printf '%p\n' | sort)
if [ "$listed" != "$present" ]; then
  echo "dock snapshots: the folder and SHA256SUMS disagree:" >&2
  diff <(printf '%s\n' "$listed") <(printf '%s\n' "$present") >&2 || true
  fail=1
fi

exit "$fail"
