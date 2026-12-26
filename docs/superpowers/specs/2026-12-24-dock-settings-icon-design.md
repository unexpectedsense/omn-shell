# Dock settings cog icon and continuous bell

## Intent

The dock's separator rule currently launches `omn-settings` on a plain or Ctrl press, while its
zone deflates the whole magnification row to rest whenever the pointer crosses it. Replace that
launch target with a settings icon drawn by Rune from Lucide's `cog` SVG, placed immediately
to the right of the always-present vertical rule as the first item after it, and keep the bell
alive continuously as the pointer crosses the rule, the icon, the message and gaps between items.

## Goals

- Keep the 1 pt separator rule always visible between pinned apps on the left and the dynamic
  (or message) side on the right, with no click action of its own.
- Draw Lucide `cog` as Rune strokes on its 24×24 grid with the SVG's path data, 1.75 pt
  stroke, round caps/joins, scaled to the dock's icon size and coloured from the dock theme
  (`text`), inside a 75 % glyph canvas centred over a rounded-square translucent tile. The tile
  is `theme::text` at 14 % alpha in dark and a near-white `oklcha(0.99, 0.002, 255.0, 0.62)` in
  light so it stays light over the light pill.
- Place a synthetic settings slot immediately to the right of the rule, before the `OMN` message
  and the dynamic running apps: `pins · rule · settings icon · (OMN when no dynamic) · dynamic`.
- The settings icon has the app icon slot's width/height alignment, key `dock-settings-icon`,
  accessibility label `Settings`, magnifies under the pointer with the same bell, shared
  expansion and rise as app icons, and carries no dot or hover label.
- Plain left press or Ctrl+left press on the settings icon queues `omn-settings` through the
  existing launcher, with the same failure logging; pressing or Ctrl+pressing the rule is inert.
  Ctrl+left on `OMN` still opens settings; plain left on `OMN` remains inert.
- The bell is computed from the pointer's x wherever it is in the band: over the rule, settings
  icon, `OMN` message or gaps, neighbouring app slots magnify continuously instead of the row
  collapsing to rest. Only leaving the band or holding Ctrl freezes/rests the row.
- Press routes for the synthetic settings/message slots use their current drawn slot (with a small
  hit margin) so clicking a shifted slot still lands on it.
- Dock visibility (`content = pins or windows`) and auto-hide are unchanged; the settings icon is
  always present whenever the surface is shown, including zero pins and zero dynamic apps.

## Non-goals

- The icon does not join the app list, `slot_at`, running dots, the window menu, pin state or
  config/JSONC keys.
- No new dependency, no image file, no SVG rasterization, no new settings control.
- No change to `omn-bar`, `omn-settings` or bar snapshots.

## Drawing

`crates/omn-dock/src/dock/settings_icon.rs` holds Lucide `cog` path data as fourteen
`Shape::stroke_svg` strokes (twelve rays plus two circles written as arc paths) with stroke
`1.75 * size / 24.0`, round caps, `view_box(24, 24)` and a `canvas` sized `size × size`. The
`dock-settings-icon` square paints `theme::settings_icon_fill(theme)` behind the glyph with the
dock item radius: text at 14 % alpha in dark, near-white at 62 % alpha in light. The glyph canvas
is 75 % of the tile so the cog has air against the tile.

## Layout and motion

- `Geometry` gains a synthetic settings slot of width `icon` after the separator slot whose
  width follows the bell (`icon * settings_bell * expansion`), included in `extra_count`,
  `rest_content_w`, `max_content_w`, `rest_layout`, centred-row and warped poses, preserving the
  existing gap rhythm and no-clipping guarantees. Its peak enters the worst-case surface and the
  input band like an app icon; `Pose` carries its bell, offset and drawn square.
- `Pose`, `RestLayout`, `Dock` (`settings_rect`/`settings_slot`) and `Capture` carry the settings
  slot like the separator/message slots; `view.rs` binds it with the row's live rect and draws
  the cog inside.
- Remove the `in_separator_zone`/`in_message_zone` rest shortcuts from `move_pointer_with`,
  `set_ctrl_frozen` and `press` routing: no automatic `aim(None)` over synthetic zones. The bell
  is always evaluated from the pointer x and app rest centres.
- Ctrl still freezes magnification and restores the curve on release.

## Verification

- Glyph tests assert the cog shape draws all fourteen strokes and a themed canvas renders.
- Layout/pose tests assert the settings slot sits after the rule and before message/dynamic apps,
  is never an app slot index, participates in surface width reservations, and stays inside the
  surface in every pose.
- Render/accessibility tests assert `dock-settings-icon` is drawn inside the pill with the Settings
  label; press tests assert rule clicks are inert, settings icon plain/Ctrl clicks queue
  `omn-settings`, Ctrl+message still queues it and app clicks are unchanged.
- Magnification tests pin the settings icon's bell at rest/peak, its drawn size and row widening,
  its rendered square growing under the pointer, and its click still landing when magnified.
- Continuity tests move the pointer across the last pin, rule, settings icon and first dynamic app
  and assert the bell/pill remains magnified smoothly rather than collapsing at the rule.
- Update README/AGENTS/docs, regenerate every dock snapshot with
  `UPDATE=1 scripts/verify-dock-snapshots.sh` and update `scripts/verify-dock-snapshots.sh` sizes
  for the wider surface, inspect captures, run workspace tests and clippy, build and relaunch the
  live dock under `nix develop -c` with PID verification.
