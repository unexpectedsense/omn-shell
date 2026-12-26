# Bar light/dark theme and glass

## Intent

`omn-dock` already exposes independent `Light theme` and `Glass` controls, and the settings window
follows the dock theme. Extend the same appearance control to `omn-bar` (the bar itself and all
three popup cards: Wi-Fi, sound and control centre), with its own configuration in
`omn-bar/settings.jsonc` and independent controls on the `Bar` page of `omn-settings`. The bar's
control centre also gets both switches because a user may install `omn-bar` alone.

## Decisions

- **Independent bar settings:** `omn-bar/settings.jsonc` gains `"theme": "dark" | "light"`
  (default `"dark"`) and `"style.glass": true | false` (default `true`, preserving the current
  frosted bar). Missing/invalid values warn and keep the default; edits preserve comments, key
  order and unknown keys.
- **Palette overrides are theme-aware:** top-level keys in `omn-bar/colors.jsonc` are the legacy
  **dark** overrides; a new optional `"light": { ... }` object accepts the same keys for light.
  Top-level keys never affect light, so existing dark-generated files do not leak into light; if
  `"light"` is absent or omits a key, the light theme uses coherent built-in light colours.
  Dark built-ins stay byte-compatible with the current snapshots.
- **Theme and glass are shared live:** `Bar`, the network panel, the sound panel and the control
  centre read a shared `settings::Borders` handle (`dark()` / `glass()`), updated by the settings
  watcher and by the control centre switches; a change repaints every surface immediately.
- **Glass off:** no `SystemMaterial::Glass` and no compositor blur request; the bar and all popup
  cards paint an opaque solid tint (`Palette::tint_with_glass`, ignoring even an eight-digit
  background alpha). Glass on keeps the current frosted path (tint alpha `0.42`/`0.50` when blur
  is supported, dense fallback `0.78`/`0.86` without blur).
- **`omn-settings` Bar page:** adds an `Appearance` section with `Light theme` and `Glass`
  switches (`bar-light-theme-switch`, `bar-glass-switch`) editing `settings.jsonc`; the settings
  window's own palette still follows the dock theme.
- **Control centre:** Look and feel gains `Light theme` and `Glass` switches with English/Spanish
  catalog keys; pressing them saves through the same `Borders` handle and repaints every surface.
- Defaults preserve the existing dark bar snapshots; new preview scenes cover light and solid
  appearance.

## Palette format documentation

`colors.jsonc` comments and README document:
- top-level keys are dark overrides;
- `"light"` contains the same optional keys for the light theme;
- a six-digit `"background"` takes the mode's glass alpha, an eight-digit value keeps its alpha;
- any omitted key keeps the built-in colour for that theme;
- `settings.jsonc` documents `theme` and `style.glass`.

## Non-goals

- No change to dock theme/glass behavior, bar layout, module providers, bar snapshots of default
  dark scenes, or the bar's other configuration files.
- No automatic system-theme following; the setting is explicit `dark`/`light` as agreed.

## Verification

- `omn-theme` palette tests: dark legacy overrides, light overrides, built-in light fallback,
  tint alphas for both themes/glass states and invalid inputs.
- `omn-bar` settings/parse/write/watch tests; view tests for bar/control/Wi-Fi/sound with the four
  theme×glass combinations; control-centre switch tests; previews for light and solid states.
- `omn-settings` state, worker, disk parse/read, Bar page switches and preview scenes tests.
- Workspace tests, clippy, regenerated/added bar snapshots via `scripts/verify-snapshots.sh`,
  live `omn-bar` and `omn-settings` relaunch under `nix develop -c` with PID checks.
