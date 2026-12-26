# Dock theme and glass switches Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [x]`) syntax.

**Goal:** Add `Light theme` and `Glass` switches to the `omn-settings` Dock page and make both independent axes apply live and consistently to the dock pill, hover tooltip and right-click window menu, producing four distinct variants.

**Architecture:** `omn-dock::dock::theme` gains theme-specific dark/light glass branches; the pill, tooltip and menu bubble all use `pill(glass, theme)`/`border(glass, theme)`, and `Menu` stores/updates `theme` and `glass` through `Hub::sync_visibility`. `omn-settings` reads/writes `theme` and `style.glass` in `dock.jsonc` through new worker jobs, exposes two switches in a new `Appearance` section of the Dock page, and adds preview scenes.

**Tech Stack:** Rust 2024, Rune, `omn-config`, `omn-theme`, `serde_json`; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-dock-theme-glass-design.md`

## Global Constraints

- `omn-settings` must not import `omn-bar` or `omn-dock`; the dock must not import `omn-settings`. No new dependencies.
- No file reads, writes or stats on UI frames/presses; all saves go through the existing worker jobs.
- Preserve comments, key order and unknown keys in `dock.jsonc`; a missing file uses documented defaults.
- Never run live compositor commands in tests; tests use fixtures/fakes/Rune headless runtimes.
- Bar snapshots and the bar verifier stay untouched. Dock snapshots are regenerated only for changed captures.
- Do not run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Leave changes uncommitted unless asked; rebuild and relaunch affected live binaries under `nix develop -c` with PID verification.

## Review Focus

- A `glass: false` save when `style.blur` is true must clear both so the dock really turns solid.
- A config reload while a menu exists must leave the next-open menu on the new theme/glass even though the reload closes the open menu.
- Invalid or missing `theme` / `style.glass` / `style.blur` values in `dock.jsonc` keep dark/solid with a warning and never panic.
- The four combinations must remain distinguishable when glass is enabled with either theme, and tooltip/menu ink must stay legible on each surface.
- Worker saves must create a missing `dock.jsonc` from defaults, preserve comments and preflight the edited JSON.

---

### Task 1: Dock palette and application to pill, tooltip and menu

**Files:**
- Modify: `crates/omn-dock/src/dock/theme.rs`
- Modify: `crates/omn-dock/src/dock/view.rs`
- Modify: `crates/omn-dock/src/dock/menu.rs`
- Modify: `crates/omn-dock/src/runtime/menu.rs`
- Modify: `crates/omn-dock/src/runtime/row.rs`
- Modify: `crates/omn-dock/src/dock/tests.rs`, `motion_tests.rs`
- Modify: `crates/omn-dock/src/dock/previews.rs`

**Interfaces:**
- `theme::pill(glass: bool, theme: Theme) -> Color` and `theme::border(glass: bool, theme: Theme) -> Color` — four combinations, dark glass distinct from light glass and from dark solid.
- `Menu::new(wm, pins, theme: Theme, glass: bool)`; `Menu::set_appearance(&mut self, theme: Theme, glass: bool) -> bool`.
- Tooltip in `view::hover_label` uses `theme::pill(s.style.glass, s.theme)` and `theme::border(s.style.glass, s.theme)`.
- `Menu::view` bubble uses `theme::pill(s.glass, s.theme)` and `theme::border(s.glass, s.theme)`.

- [x] **Step 1: Write failing palette and menu tests**

In `theme.rs` tests replace `glass_paints_the_same_white_in_both_themes` with a test that asserts four distinct fill/border pairs for `(false, Dark)`, `(false, Light)`, `(true, Dark)`, `(true, Light)` and that dark glass is darker than light glass.
In `menu.rs` tests add `set_appearance` updates a menu's theme/glass and `view` uses the themed glass bubble (assert via `rt.elements()` fill/border after reopening/frame, or through a helper exposing `Menu.theme`/`glass`).
In `view.rs` tests assert the dock tooltip root fill/border uses the dock's glass/theme (e.g. build a glass light dock scene or a small test through `hover_label`? Use the existing scene frames and `rt.presented`/`rt.elements()` fill on `dock-tooltip`).

- [x] **Step 2: Run dock tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock theme::tests menu::tests`
Expected: FAIL (wrong glass colors / missing `set_appearance` or constructor arg).

- [x] **Step 3: Implement palette branches, tooltip/menu glass and menu appearance updates**

- `pill`: dark solid and light solid unchanged; dark glass e.g. `oklcha(0.18, 0.012, 265.0, 0.52)`; light glass `oklcha(1.0, 0.0, 0.0, 0.18)`.
- `border`: dark solid and light solid unchanged; dark glass e.g. `oklcha(0.58, 0.014, 265.0, 0.36)`; light glass `oklcha(1.0, 0.0, 0.0, 0.30)`.
- Tooltip and menu use the current dock `theme` + `glass`.
- `runtime/menu.rs` passes `config.theme, config.glass` to `Menu::new`.
- `Hub::sync_visibility` updates each menu appearance from `config` in the same `menu.update` as `on_windows`.
- Update all `Menu::new` call sites in tests.
- Add/update dock preview scenes `dock-light` and `dock-light-glass` (and update `view.rs` backdrop fill to use a theme-aware snapshot backdrop so light captures read correctly); keep existing scene names.

- [x] **Step 4: Run dock tests**

Run: `nix develop -c cargo test -p omn-dock`
Expected: PASS.

---

### Task 2: Settings state and worker jobs for theme and glass

**Files:**
- Modify: `crates/omn-settings/src/app.rs`
- Modify: `crates/omn-settings/src/worker.rs`

**Interfaces:**
- `App` fields `light_theme: bool`, `glass: bool`, `saved_light_theme: bool`, `saved_glass: bool`; methods `toggle_light_theme(&mut self)`, `toggle_glass(&mut self)`.
- `JobKind::Theme`, `JobKind::Glass`; `Job::Theme { generation, value: bool }` (true = light), `Job::Glass { generation, value: bool }`; `Saved::Theme(bool)`, `Saved::Glass(bool)`.
- `DiskState` gains `light_theme: bool` and `glass: bool`.
- `read_dock_settings` reads `theme` (`"dark"` default, `"light"` -> true, invalid warns and keeps dark) and effective `glass = style.glass || style.blur` (invalid booleans warn/default false).

- [x] **Step 1: Write failing state and worker tests**

In `app.rs` tests:
- `theme_and_glass_default_off_and_toggle_without_file_work` (queue jobs, flags flip, saved values unchanged until completion);
- `loading_reads_dock_theme_and_glass_with_warnings` (file with `"theme":"light"`, `"style":{"glass":true}`; invalid `"sepia"` and non-bool style warn and fall back; `blur:true` reads as glass on);
- `external_refresh_updates_theme_and_glass`;
- `failing_theme_or_glass_restores_only_that_field`.
In `worker.rs` tests:
- `theme_and_glass_jobs_write_dock_keys_and_preserve_comments` (theme light/dark string, glass true/false, fresh file creation);
- `glass_off_also_clears_blur` (existing `"style":{"glass":true,"blur":true}` becomes both false);
- include theme/glass in queued job generation test.

- [x] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings app::tests worker::tests`
Expected: FAIL (missing fields/methods/jobs/reads).

- [x] **Step 3: Implement state, reads, jobs and saves**

- Add fields and toggles; queue `JobKind::Theme`/`Glass`; apply `Saved`/failure restores; `apply_external` updates both; `load_from_paths` copies disk values.
- Add `read_dock_settings` parsing: top-level `theme` string, nested booleans `style.glass`/`style.blur`; keep warnings.
- Add worker job arms: `save_dock_key_with(fs, dock, "theme", &Value::String("light"/"dark"))`; for glass use a helper `save_dock_glass_with` that sets `style.glass` and, when false, also sets `style.blur` false before validation/atomic write.
- Update `Job::generation`, `run_job_with`, `apply_completion` matches exhaustively.

- [x] **Step 4: Run settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS (view/preview tests may still need Task 3).

---

### Task 3: Settings Dock page switches, previews and docs

**Files:**
- Modify: `crates/omn-settings/src/view.rs`
- Modify: `crates/omn-settings/src/previews.rs`
- Modify: `README.md`, `AGENTS.md` (only where the Dock page/config docs list switches)
- Modify: `crates/omn-settings/src/main.rs` docs only if stale (do not reformat)

**Interfaces:**
- `dock_page` gains an `Appearance` section with `switch_row("light-theme-switch", "Light theme", s.light_theme, ...)` and `switch_row("glass-switch", "Glass", s.glass, ...)` before/alongside the existing dots/tooltip switches, wired to `toggle_light_theme`/`toggle_glass`.
- Preview scenes: `settings-dock-light`, `settings-dock-glass`, `settings-dock-light-glass` (plus existing default dark/solid).

- [x] **Step 1: Write failing render/preview tests**

In `view.rs`:
- `dock_page_shows_light_theme_and_glass_switches`: open Dock page, find switches by role/name `Light theme` and `Glass`, both unchecked by default, keys `light-theme-switch` and `glass-switch`.
- Clicking each flips their checked state and `rt.state.light_theme`/`glass`; toggling light does not change glass and vice versa.
- Invalid/light state loaded via `App::load_from_paths` or preview state reflects checked.
- `the_four_dock_appearance_preview_scenes_render_their_switches`: scene list contains all four appearance scenes (or expected names) and each renders the expected switch states.
In `previews.rs`: register the three new Dock scenes.

- [x] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings view::tests`
Expected: FAIL (switches/scenes absent).

- [x] **Step 3: Implement switches, scenes and docs**

- Add section label `Appearance` and the two switch rows (keep existing `Show dots`/`Show tooltip`).
- Update previews with light/glass combinations.
- Update `README.md` Dock page/config docs and `AGENTS.md` component summary where it lists the settings controls.

- [x] **Step 4: Run settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

---

### Task 4: Full verification, snapshots and live relaunch

- [x] **Step 1: Workspace tests and clippy**

```sh
nix develop -c cargo test --workspace
nix develop -c cargo clippy --all-targets -p omn-settings -p omn-dock
```

Expected: all tests pass; no new clippy warnings in touched files.

- [x] **Step 2: Regenerate changed dock glass snapshots and inspect light variants**

```sh
nix develop -c cargo build -p omn-dock -p omn-settings
UPDATE=1 scripts/verify-dock-snapshots.sh
```
Check `git status` shows only the expected glass captures and `SHA256SUMS` changed. Render the new light/light-glass dock scenes and the four settings appearance scenes to `/tmp/opencode/` and inspect them.

- [x] **Step 3: Relaunch live binaries**

Under `nix develop -c`, stop only the running `./target/debug/omn-settings` and `./target/debug/omn-dock` (leave the bar alone), launch the rebuilt ones, verify new PIDs and that `omn-dock status` / `omn-settings focus` respond.

- [x] **Step 4: Leave changes uncommitted**

Report changed files, tests, snapshot updates and visual caveats. Do not commit or push unless asked.
