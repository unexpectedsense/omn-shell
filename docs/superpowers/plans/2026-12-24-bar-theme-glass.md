# Bar theme and glass Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Add independent light/dark and glass controls for `omn-bar` (bar and popups) in `settings.jsonc`, with theme-aware `colors.jsonc` overrides, controls in `omn-settings` Bar page and the bar's control centre, and live repainting.

**Architecture:** `omn-theme::palette` gains a `Tone` override set for light behind `Palette.light` while top-level fields remain dark overrides, with light built-in pill colours. `omn-bar::theme::settings` parses `theme`/`style.glass` into shared handles with change notification; bar/panel/control-centre views use the handle (and conditional glass material). `omn-settings` reads/writes the same keys through its existing worker and adds Bar-page switches. Snapshots add light/solid scenes.

**Tech Stack:** Rust 2024, Rune UI, `omn-config` surgical JSONC edits, existing `omn-theme` palette and workspace test harness; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-24-bar-theme-glass-design.md`

## Global Constraints

- `omn-bar` must not import `omn-dock`/`omn-settings`; shared code stays in `omn-theme`/`omn-config`. No new dependencies.
- No file reads/writes/stats on UI frames or presses beyond the existing control-centre/settings save paths; the watcher owns external reloads.
- Preserve comments, key order and unknown keys in `omn-bar/settings.jsonc` and `colors.jsonc`; malformed files warn and keep defaults.
- Existing dark bar snapshots (`bar-dark.png`, dark panels/controls) remain byte-identical; new captures are added and all are checked by `scripts/verify-snapshots.sh`.
- Do not run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Leave changes uncommitted unless asked; rebuild and relaunch live binaries under `nix develop -c` with PID verification.

## Review Focus

- A legacy `colors.jsonc` with all keys at top level must not make light mode dark/unreadable; a light section overrides only light and top-level only dark.
- Invalid `theme`/`style.glass` values warn and keep dark/glass defaults without panicking; missing `style` edits still work through `set_path`.
- Glass off must remove blur material and paint an opaque solid tint on the bar and every popup; glass on without compositor blur uses the dense fallback.
- Control-centre theme/glass presses must update the bar, Wi-Fi, sound and control centre immediately and save `settings.jsonc` off the press of any other path (targeted edit).
- External `settings.jsonc` edits must update all live surfaces through the watcher; a failed save restores only the changed switch in `omn-settings`.
- The settings window's own palette must stay driven by the dock theme while Bar page switches edit bar settings only.

---

### Task 1: Theme-aware palette in `omn-theme`

**Files:**
- Modify: `crates/omn-theme/src/palette.rs`

**Interfaces:**
- `pub struct Palette` keeps its existing top-level fields as dark legacy overrides and adds `pub light: Tone` (`Tone` has the same optional colour fields plus `Default`/`Copy`/`PartialEq`).
- `Palette::colors(dark: bool) -> Colors` resolves dark from top-level + dark built-ins and light from `palette.light` + light built-ins; `Palette::tint(dark, glass_enabled)` uses the selected tone's background and mode/glass alphas.
- `from_json` reads top-level legacy keys and an optional `"light"` object (invalid `"light"` warns; bad keys inside warn with `light.<key>`).

- [x] **Step 1: Write failing palette tests**

Add tests: legacy top-level `"base"` changes dark colours but leaves `colors(false).base` on the light built-in; `"light": {"base": "#..."}` changes only light; dark built-ins equal the current dark literals; light pill fills are light and readable; six-digit background tint alphas are `.42/.78` dark and `.50/.86` light; eight-digit keeps its alpha in both; invalid `"light"`/light fields warn and keep defaults; `FIRST_RUN` parses clean.

- [x] **Step 2: Run palette tests to verify they fail**

Run: `nix develop -c cargo test -p omn-theme palette`
Expected: FAIL on missing light overrides/light built-ins.

- [x] **Step 3: Implement `Tone`, light built-ins and theme-aware resolution**

Keep dark constants unchanged. Add light built-in constants for `clock_fill`, `clock_border`, `app_fill`, `app_border`, `app_fill_alone`, etc. Update `colors` to select the tone and mode defaults; update `tint` to select the tone and mode alpha. Extend `from_json` for `"light"`.

- [x] **Step 4: Update first-run comments and run palette tests**

Document dark top-level vs optional `light` object in comments (`FIRST_RUN` and module docs), then run
`nix develop -c cargo test -p omn-theme palette` — PASS.

### Task 2: Bar settings, live theme/glass handle and control centre

**Files:**
- Modify: `crates/omn-config/src/defaults.rs` (`BAR_SETTINGS`)
- Modify: `crates/omn-bar/src/theme/settings.rs`
- Modify: `crates/omn-bar/src/theme/mod.rs`, `crates/omn-bar/src/bar/mod.rs`, `crates/omn-bar/src/runtime/{mod,overlays,config_watch}.rs`, `crates/omn-bar/src/bar/{view,control_center,previews,tests}.rs`, `crates/omn-bar/src/modules/{network/panel,audio/panel,audio/previews,network/previews}.rs`, `crates/omn-bar/src/i18n.rs`, `crates/omn-bar/assets/lang/{en,es}.jsonc`
- Add tests in settings/control/view modules.

**Interfaces:**
- `settings::Saved` gains `theme: Theme` and `glass: bool`; `Theme { Dark, Light }`.
- `settings::Borders` gains `dark() -> bool`, `glass() -> bool`, `set_theme(bool)`, `set_glass(bool)` (saving targeted leaves and notifying a global appearance hook), and `remember_theme`/`remember_glass`.
- `BAR_SETTINGS` gains documented `theme` and `style` blocks.
- `Bar`, `network::panel::State`, `audio::panel::State` and `control_center::State` carry `settings::Borders` (or equivalent shared handle); views use `dark = borders.dark()`, `glass_on = borders.glass()`, `blur = cx.window_backdrop_supported(...) && glass_on`, attach `SystemMaterial::Glass` only when `glass_on`, and pass `blur` to `palette.tint`.
- Control centre Look and feel gains `Light theme` and `Glass` switches; `en`/`es` keys added.

- [x] **Step 1: Write failing settings/provider tests**

Test parse defaults/custom/warnings/preservation and targeted edits for `theme`/`style.glass`; test control centre switches update the shared handle and save; test view rendering uses configured dark/light and glass on/off for bar and popups; test watcher reload updates all surfaces.

- [x] **Step 2: Run focused bar tests to verify they fail**

Run: `nix develop -c cargo test -p omn-bar theme::settings dock::` (or the newly named tests).
Expected: FAIL.

- [x] **Step 3: Implement settings, handle, hook and view wiring**

Parse/save keys with `set_path`; add appearance notification hook registered in runtime to update bars, panels, controls and sounds; replace every `cx.system_dark()` in bar surfaces with the configured theme; conditionally apply glass material and blur; add control-centre rows + i18n; update preview init scenes.

- [x] **Step 4: Run bar tests**

Run: `nix develop -c cargo test -p omn-bar`
Expected: PASS.

### Task 3: `omn-settings` Bar page and worker

**Files:**
- Modify: `crates/omn-settings/src/app.rs`, `worker.rs`, `view.rs`, `previews.rs`
- Tests in those modules.

**Interfaces:**
- `App` gains `bar_light_theme`, `saved_bar_light_theme`, `bar_glass`, `saved_bar_glass` (defaults false/true), toggles and `JobKind::{BarTheme, BarGlass}`/`Job::{BarTheme, BarGlass}`/`Saved::{BarTheme, BarGlass}`.
- `DiskState` gains `bar_light_theme`/`bar_glass`, parsing `theme`/`style.glass` from bar settings with warnings (theme dark default, glass true default).
- Bar page adds `light-theme-switch`/`glass-switch` keys scoped to the page (e.g. `bar-light-theme-switch`, `bar-glass-switch`), shown with `switch_row`.
- Worker saves `theme` and `style.glass` into `settings.jsonc` via `save_bar_key_with`, preserving comments/unknown keys; failed saves restore only the affected field.

- [x] **Step 1: Write failing App/worker/view tests**

Cover independent bar toggles, disk parse defaults/warnings, worker round-trips/preservation/glass default, failure restore, external refresh, Bar page switch semantics and new preview scenes.

- [x] **Step 2: Run settings tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings bar_`
Expected: FAIL.

- [x] **Step 3: Implement App/Disk/worker/UI/previews**

Add fields/toggles/jobs/worker arms and read/write functions; render Appearance switches on the Bar page; add `settings-bar-light`, `settings-bar-solid`, `settings-bar-light-solid` scenes (with default bar glass true).

- [x] **Step 4: Run settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

### Task 4: Previews, snapshots, documentation and live verification

**Files:**
- Modify: `crates/omn-bar/src/bar/previews.rs`, `crates/omn-bar/src/modules/network/previews.rs`, `crates/omn-bar/src/modules/audio/previews.rs`, `scripts/verify-snapshots.sh`, `README.md`, `AGENTS.md`, `docs/dock-roadmap.md` (if relevant)

- [x] **Step 1: Add light/solid preview scenes and update scripts/docs**

Add bar/panel/control preview scenes/scenes for light and solid states using explicit `Borders` values (independent of CLI `--theme` for bar views); update snapshot commands and README/AGENTS docs including `colors.jsonc` light-section documentation; ensure existing dark snapshots stay identical.

- [x] **Step 2: Regenerate snapshots and verify**

Run: `nix develop -c scripts/verify-snapshots.sh` and `UPDATE=1 scripts/verify-snapshots.sh` where new captures need adding; inspect new captures; expect `snapshots: all identical` after committing/hashing the intended captures.

- [x] **Step 3: Full verification and live launch**

Run: `nix develop -c cargo test --workspace`, `nix develop -c cargo clippy --all-targets -p omn-theme -p omn-bar -p omn-settings`, build both binaries, relaunch live under `nix develop -c` with PID checks and `omn-bar status`/`omn-settings focus`; leave changes uncommitted.
