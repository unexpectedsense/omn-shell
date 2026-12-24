# Settings window follows the dock theme

## Intent

The Dock page's `Light theme` switch edits `theme` in `dock.jsonc` and changes the dock pill,
tooltip and menu, but `omn-settings` still picks its own palette with `Cx::system_dark()`. Toggling
the switch therefore leaves the settings window unchanged. Make the settings window follow the
same dark/light choice live so the switch visibly recolours the settings panel as well.

## Decision

- `view()` chooses the palette from `!s.light_theme` instead of `cx.system_dark()`.
- `App::load` already reads `theme` from `dock.jsonc`, so the window opens in the dock's saved
  palette; a failed save or external refresh restores the displayed palette with the state.
- The `Glass` switch remains dock-only; the settings window keeps its compositor blur governed by
  `window_backdrop_supported`.
- The preview scenes `settings-dock-light` and `settings-dock-light-glass` now render the light
  settings palette, while the dark and glass-only scenes keep the dark palette.

## Non-goals

- No new configuration key, no change to the dock or bar, no new dependency.
- No change to the settings window's blur or glass switch behaviour.

## Verification

- A view test presses `light-theme-switch` and asserts the settings card content and sidebar fills
  switch from the dark palette to the light palette and back.
- The preview-scene test asserts each Dock appearance scene paints the palette matching its
  `Light theme` state.
- `cargo test --workspace`, `cargo clippy --all-targets -p omn-settings -p omn-dock`, build and
  relaunch the live `omn-settings` binary under `nix develop -c` with PID verification.
