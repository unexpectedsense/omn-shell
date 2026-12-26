# Dock light/dark theme and glass switches

## Intent

The dock's `dock.jsonc` already stores `theme` (`dark` or `light`) and `style.glass`, and the
palette already has dark/light variants for the pill, tooltip and context menu. Today those keys
are only editable by hand, the menu keeps the theme it had at start-up after a reload, and glass
only paints the dock's background pill, not the tooltip or the context menu. Expose both axes in
`omn-settings` so the dock offers four distinct appearance variants, and apply both the theme and
the glass treatment consistently to the dock background, the hover tooltip and the right-click
window menu.

## Goals

- The Dock page in `omn-settings` gains an `Appearance` section with two independent switches:
  - `Light theme` (`light-theme-switch`) writes `theme` as `"light"` or `"dark"`.
  - `Glass` (`glass-switch`) writes `style.glass` as `true` or `false`.
- The four combinations are visually distinct on all three dock surfaces:
  - dark: dark slate surface
  - light: light surface
  - dark glass: dark translucent glass surface with its own hairline
  - light glass: light/white translucent glass surface with its own hairline
- `theme` and `glass` reach the hover tooltip and the context menu as well as the dock pill.
- A reload of `dock.jsonc` updates the running dock pill, tooltip and menu state; the menu uses
  the reloaded look on its next open (a reload still closes any open menu).
- `style.blur` remains the existing compositor-backdrop opt-in; turning `Glass` off also clears
  `style.blur` because blur implies glass in the dock parser. Turning Glass on writes
  `style.glass` and leaves `style.blur` unchanged.
- Comments, unknown keys and unrelated values in `dock.jsonc` survive both edits.

## Non-goals

- No new dependency or shared theme file; the dock keeps its built-in dark/light/glass tokens.
- No change to the bar, its snapshots or its control card.
- No new monitor, language, dock behaviour or blur implementation in the menu overlay.

## Dock palette and surfaces

`dock::theme::pill(glass, theme)` and `border(glass, theme)` get four branches:

- dark, solid: existing dark slate fill and border;
- light, solid: existing light fill and border;
- dark, glass: dark translucent fill with a cool translucent hairline;
- light, glass: existing white 18 % fill and white hairline.

The dock pill, hover tooltip and menu bubble all call the same `pill`/`border` pair with the
dock's current `theme` and `glass`. Text, dividers, hover wash, dots and accents keep following
`theme` (near-white ink in dark, near-black ink in light). The menu state carries `theme` and
`glass`; the row hub updates both on every config push before closing the menu on a reload.

## Settings and save contract

- `App` gains `light_theme`, `glass`, `saved_light_theme` and `saved_glass`, defaulting to
  `false` (dark, solid). Toggling either updates only the displayed value and queues the existing
  save worker job; failure restores only that field. External watcher refreshes update both.
- Reading `dock.jsonc`: `theme` defaults to `dark`; `"light"` sets `light_theme`, `"dark"` clears
  it, other values warn and keep dark. `glass` is the effective value `style.glass ||
  style.blur`; invalid booleans warn and keep the default. A missing file keeps dark and solid.
- Worker jobs `Job::Theme { value: bool }` (true = light) and `Job::Glass { value: bool }` write
  leaves in `dock.jsonc` through `set_path`, preflighting the edited object. Glass `false` also
  sets `style.blur` to `false` in the same edited text; Glass `true` writes only `style.glass`.
- Both switches use the window's existing switch row and `switch_words()`.

## Previews and verification

- Dock preview scenes gain light and light-glass poses (and `dock-glass`/`dock-blur` pin the new
  dark-glass fill); the dock snapshot list is regenerated for the changed glass captures.
- `omn-settings` preview scenes gain the four Dock appearance states so each can be captured.
- Tests cover the four theme/glass colour branches, tooltip and menu surface selection, menu
  appearance update on reload, settings reads/writes and worker round-trips.
- Run `cargo test --workspace`, `cargo clippy --all-targets -p omn-settings -p omn-dock`,
  dock snapshot verification, build and relaunch `omn-settings`/`omn-dock` live under
  `nix develop -c` with PID checks.
