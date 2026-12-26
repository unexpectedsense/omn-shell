# Portable Effects, Settings and Named Profiles Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make bar, popup and dock glass effects configurable with portable backends and saved, named, apply/unapply profiles in `omn-settings`.

**Architecture:** `omn-config` owns the pure effect schema and profile library. Bar and dock parse the active `effects` blocks, resolve a portable backend (`auto`/`compositor`/`simulated`/`opaque`) and keep the component JSONC files as the live source of truth. `omn-settings` edits effects and applies/unapplies profiles through its existing serialized worker and atomic two-file transaction; profile actions also update the profile library.

**Tech Stack:** Rust 2024, Rune UI, `omn-config` JSONC editing/files, existing `omn-theme` palette, `omn-settings` worker/watcher; no new external dependencies.

**Spec:** `docs/superpowers/specs/2026-12-26-effects-backends-profiles-design.md`

## Global Constraints

- `omn-bar`, `omn-dock` and `omn-settings` remain binary crates and never import one another; shared code lives in `omn-config`/`omn-theme`.
- No file reads, stats or writes on UI frames or presses, except the existing dock pin toggle and bar control-centre exception; Settings uses its worker/watcher.
- Preserve comments, key order and unknown keys in `dock.jsonc` and `settings.jsonc`; malformed files warn and keep defaults.
- Never run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Default appearance and existing bar/dock snapshots must remain unchanged unless the user explicitly enables a new effect mode.
- Profiles store effect settings only, never themes or palette colours; colours stay in the existing theming.
- Leave changes uncommitted unless asked; live binaries are rebuilt/relaunched under `nix develop -c` with PID verification.

## Review Focus

- Applying a profile must write both component files atomically; if either write fails, neither file may remain partially changed and `active`/`base` stay unchanged.
- Unapplying with no active profile is a no-op; deleting the active profile is rejected with a clear inline error.
- A profile name with outer spaces is trimmed; empty, >40 scalar values or duplicate names fail without corrupting the store or active state.
- Applying a second profile while one is active must keep the original `base` so one `Unapply` restores the pre-profile state.
- External edits to `dock.jsonc`, `settings.jsonc` or `effect-profiles.jsonc` must refresh the Settings state without clobbering a newer queued local edit.
- `auto` on a compositor without blur must fall back cleanly to a readable dense tint; `simulated` must never claim or request desktop blur.
- Legacy `style.glass`/`style.blur` configurations must keep their current look and be preserved when new `effects` blocks are written.

---

### Task 1: Shared effect schema in `omn-config`

**Files:**
- Create: `crates/omn-config/src/effects.rs`
- Modify: `crates/omn-config/src/lib.rs`
- Test: inline `#[cfg(test)]` module in `effects.rs`

**Interfaces:**
- `pub enum EffectMode { Auto, Compositor, Simulated, Opaque }` with `Default = Auto` and `as_str()`/`parse()` helpers.
- `pub struct SurfaceEffects { pub mode: EffectMode, pub opacity: f32, pub radius: f32, pub border: f32, pub blur_sigma: f32, pub frost: f32 }` with component defaults: `bar_defaults()`, `popups_defaults()`, `dock_defaults()`.
- `pub struct Effects { pub bar: SurfaceEffects, pub popups: SurfaceEffects, pub dock: SurfaceEffects }` with `Default`.
- `pub fn parse_effects(object: &serde_json::Map<String, Value>, defaults: Effects, warnings: &mut Vec<String>) -> Effects`.
- `pub fn parse_surface(value: &Value, default: SurfaceEffects, path: &str, warnings: &mut Vec<String>) -> SurfaceEffects`.
- `pub fn legacy_mode(glass: Option<bool>, blur: Option<bool>, default: EffectMode) -> EffectMode` implementing the spec mapping.

- [ ] **Step 1: Write failing parsing tests**

Add tests for defaults, valid round-trip, clamping (`opacity` to `0.05..=1.0`, `radius` `0..=64`, `border` `0..=4`, `blur_sigma` `0..=80`, `frost` `0..=1`), invalid mode/numbers warnings, missing sections, and legacy mapping (`style.blur=true → Compositor`, `style.glass=false → Opaque`, otherwise default).

- [ ] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-config effects`
Expected: FAIL because `effects` module/types do not exist.

- [ ] **Step 3: Implement `effects.rs` and export it from `lib.rs`**

Keep parsing pure with `serde_json::Value`; path in warnings uses `effects.bar.mode` style names. Export the types from `omn-config`.

- [ ] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-config effects`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-config/src/effects.rs crates/omn-config/src/lib.rs
git commit -m "feat(config): add portable effect settings model"
```

### Task 2: Named profile store in `omn-config`

**Files:**
- Create: `crates/omn-config/src/profiles.rs`
- Modify: `crates/omn-config/src/lib.rs`
- Test: inline `#[cfg(test)]` module in `profiles.rs`

**Interfaces:**
- `pub struct EffectProfile { pub name: String, pub effects: Effects }`.
- `pub struct ProfileStore { pub active: Option<String>, pub base: Option<Effects>, pub profiles: Vec<EffectProfile> }` with `Default`.
- `pub enum ProfileError { EmptyName, TooLong, Duplicate, NotFound, Active }` implementing `Display`.
- `ProfileStore::parse(text: &str) -> Result<ProfileStore, String>` (normalizes JSONC, validates version/entries).
- `ProfileStore::render(&self) -> String` (pretty JSON version `1`).
- `ProfileStore::validate_name(raw: &str) -> Result<String, ProfileError>` (trim; 1..=40 Unicode scalars).
- `ProfileStore::add_profile(&mut self, raw_name: &str, effects: Effects) -> Result<String, ProfileError>`.
- `ProfileStore::update_profile(&mut self, name: &str, effects: Effects) -> Result<(), ProfileError>`.
- `ProfileStore::delete_profile(&mut self, name: &str) -> Result<(), ProfileError>` (rejects `active`).
- `ProfileStore::apply(&mut self, name: &str, current: Effects) -> Result<Effects, ProfileError>` (captures `base` only when `active` is `None`; keeps original base on later applies).
- `ProfileStore::unapply(&mut self) -> Option<Effects>` (returns and clears `base`, clears `active`).
- `ProfileStore::profile(&self, name: &str) -> Option<&Effects>`.

- [ ] **Step 1: Write failing profile tests**

Cover trim/multibyte length limits, duplicate add, update, delete active rejection, apply captures base, second apply preserves base, unapply restores base and clears state, render→parse round-trip, malformed JSON/version warnings or errors.

- [ ] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-config profiles`
Expected: FAIL because `profiles` module does not exist.

- [ ] **Step 3: Implement `profiles.rs` and export it from `lib.rs`**

Use `omn_theme::jsonc::normalize`, `serde_json`, `Effects` parsers from Task 1, and preserve profile order from the file.

- [ ] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-config profiles`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-config/src/profiles.rs crates/omn-config/src/lib.rs
git commit -m "feat(config): add named effect profile store"
```

### Task 3: Bar effect configuration and backend

**Files:**
- Modify: `crates/omn-config/src/defaults.rs` (`BAR_SETTINGS`)
- Modify: `crates/omn-bar/src/theme/settings.rs`
- Create: `crates/omn-bar/src/theme/effects.rs`
- Modify: `crates/omn-bar/src/theme/mod.rs`, `crates/omn-bar/src/bar/view.rs`, `crates/omn-bar/src/bar/control_center.rs`, `crates/omn-bar/src/modules/network/panel.rs`, `crates/omn-bar/src/modules/audio/panel.rs`, `crates/omn-bar/src/bar/previews.rs`, `crates/omn-bar/src/modules/{network,audio}/previews.rs`
- Tests in the modified modules.

**Interfaces:**
- `settings::Saved` gains `bar_effects: Effects`, `popups_effects: Effects`; `Borders` stores them behind `RwLock` and exposes `bar_effects()`, `popups_effects()`, `set_bar_effects`, `set_popups_effects`, `remember_effects`.
- `Borders::glass()` remains the effective bar glass boolean (`bar_effects.mode != Opaque`) and `set_glass` writes the legacy `style.glass` mirror plus `effects.bar.mode` (`Opaque` or `Auto`) through one atomic edit.
- `theme::effects::resolve(mode: EffectMode, supported: bool) -> Backend` where `Backend { Compositor, Simulated, Opaque }`.
- `theme::effects::apply_panel`/underlay helper returns the panel with configured `opacity`/`border` and, for `Simulated`, `El::backdrop_blur(blur_sigma)` over a themed in-surface gradient/pattern; `Compositor` attaches `SystemMaterial::Glass`; `Opaque` uses the dense tint.

- [ ] **Step 1: Write failing bar tests**

Test parse precedence (`effects` over legacy), legacy defaults preserving current bar/popups, `set_glass` mirroring, mode→backend resolution for supported/unsupported compositors, views rendering material only for compositor modes, simulated applying `backdrop_blur` without material, and opaque using no blur/material. Add preview scene assertions for new simulated/opaque scenes.

- [ ] **Step 2: Run focused bar tests to verify they fail**

Run: `nix develop -c cargo test -p omn-bar effects`
Expected: FAIL on missing schema/handles/views.

- [ ] **Step 3: Implement bar/popups config, handle and view wiring**

Update `BAR_SETTINGS` with documented `effects.bar`/`effects.popups` defaults; parse and save through targeted edits; replace `tint_with_glass(dark, glass, blur)` with effect opacity inputs derived from palette; keep existing default snapshots unchanged when no explicit `effects` are set.

- [ ] **Step 4: Run bar tests**

Run: `nix develop -c cargo test -p omn-bar`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-config/src/defaults.rs crates/omn-bar/src
git commit -m "feat(bar): configure portable glass effect backends"
```

### Task 4: Dock effect configuration and backend

**Files:**
- Modify: `crates/omn-dock/src/dock/config.rs`, `crates/omn-dock/src/dock/mod.rs`, `crates/omn-dock/src/dock/view.rs`, `crates/omn-dock/src/runtime/mod.rs`, `crates/omn-dock/src/runtime/row.rs`, `crates/omn-config/src/defaults.rs` (`DOCK`), dock tests/previews.

**Interfaces:**
- `Config` gains `effects: SurfaceEffects` (default `dock_defaults()`); legacy parser maps old `style.glass`/`style.blur` exactly as in the spec; renderer documents `effects.dock`.
- `Style`/`Dock` carries the effective surface effects; pill fill/border use configured opacity/border and `WindowBackdrop::Blur` is requested only for `Auto`/`Compositor`.
- `Dock::set_effects` or config push updates live row state; runtime sync sets `WindowBackdrop::Blur` vs `None` when the effective mode changes.
- `view`: `Auto` requests compositor material; `Compositor` same; `Simulated` renders a themed underlay in the pill and applies `El::backdrop_blur`; `Opaque` uses dense fill with no blur/material.

- [ ] **Step 1: Write failing dock tests**

Cover legacy mapping, new `effects.dock` parse/clamp/precedence, runtime `WindowBackdrop` set/clear on reload, view assertions for all four modes, and unchanged default snapshots.

- [ ] **Step 2: Run focused dock tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock effects`
Expected: FAIL.

- [ ] **Step 3: Implement dock config/runtime/view wiring**

Keep geometry/layout unchanged; apply radius only where it does not move slots. Use `tok::theme` colours for simulated underlay and dense fallback.

- [ ] **Step 4: Run dock tests**

Run: `nix develop -c cargo test -p omn-dock`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-config/src/defaults.rs crates/omn-dock/src
git commit -m "feat(dock): configure portable glass effect backends"
```

### Task 5: Settings worker jobs and transactional apply/unapply

**Files:**
- Modify: `crates/omn-settings/src/worker.rs`, `crates/omn-settings/src/app.rs`
- Tests in `worker.rs` and `app.rs`

**Interfaces:**
- `app::profile_path() -> Option<PathBuf>` (`$OMN_SETTINGS_PROFILES`, else `~/.config/omynix/apps/omn-settings/effect-profiles.jsonc`).
- `DiskState` gains `effects: Effects` and `profiles: ProfileStore`; `read_disk_from_paths` gains `profiles_path: Option<&Path>` and parses effects from both configs and the profile file, with warnings.
- `Job`/`JobKind`/`Saved` gain:
  - `Effects { generation, effects: Effects }` writes `effects.bar` + `effects.popups` into `settings.jsonc` and `effects.dock` into `dock.jsonc` using the existing preflight/rollback transaction.
  - `ProfileAdd { generation, name, effects }`, `ProfileUpdate { generation, name, effects }`, `ProfileDelete { generation, name }` update the profile file atomically and return the new `ProfileStore`.
  - `ProfileApply { generation, name }` reads the current active effects from both configs and the profile store, applies `ProfileStore::apply`, writes both component files and the profile file with full rollback on any failure.
  - `ProfileUnapply { generation }` reads the store, gets `unapply`, writes both component files and clears the store; no-op when inactive.
- `Watcher` adds the profile path stamp and reports `DiskState` when any of the three files changes.

- [ ] **Step 1: Write failing worker tests**

Extend `FaultFs` tests for: effect edits preserve comments/unknown keys and create missing defaults; apply writes both files and profile store; second write failure rolls back first file and leaves `active`/`base` unchanged; unapply without active is no-op; delete active rejected; external profile edit is observed by watcher.

- [ ] **Step 2: Run focused worker tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings profile`
Expected: FAIL on new jobs/fields.

- [ ] **Step 3: Implement jobs, profile IO and three-file transaction**

Factor the existing two-file preflight into a reusable ordered writer that restores previously written files on failure; use `omn_theme::jsonc::normalize` for profile reads and pretty JSON for writes.

- [ ] **Step 4: Run settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-settings/src/worker.rs crates/omn-settings/src/app.rs
git commit -m "feat(settings): save effects and apply named profiles transactionally"
```

### Task 6: Settings Effects page and Profiles UI

**Files:**
- Modify: `crates/omn-settings/src/app.rs`, `crates/omn-settings/src/view.rs`, `crates/omn-settings/src/icons.rs`, `crates/omn-settings/src/previews.rs`
- Tests in `app.rs`/`view.rs`/`previews.rs`

**Interfaces:**
- `Page::Effects` added to sidebar between Dock and Lens.
- `App` gains `effects: Effects`, `saved_effects: Effects`, `surface_effects(surface)`, `set_surface_effects(surface, value)`, `profile_name: TextEdit`, `profiles: ProfileStore`, `saved_profiles: ProfileStore`, and actions `save_profile`, `update_profile`, `apply_profile(name)`, `delete_profile(name)`, `unapply_profile`.
- Existing Bar/Dock `Glass` switches update `mode` (`Opaque` on off, `Auto` on on) and queue `Job::Effects`; controls are mirrored with the same state.
- Effects page widgets use stable keys: `effects-bar-mode-*`, `effects-popups-mode-*`, `effects-dock-mode-*`, opacity/border/blur/frost sliders with keys `effects-<surface>-opacity`, `effects-<surface>-border`, `effects-<surface>-blur`, `effects-<surface>-frost`; profile controls `profile-name`, `profile-save`, `profile-update`, `profile-apply-<name>`, `profile-delete-<name>`, `profile-unapply`, `profile-active`.
- Capability note reads `cx.window_backdrop_supported(WindowBackdrop::Blur)` and renders `Compositor blur: available/unavailable`.

- [ ] **Step 1: Write failing UI/state tests**

Test new sidebar page, defaults, mode controls, keyboard/text editing of profile name, save/update/apply/delete/unapply action queues and failure restore, disabled delete-active/unapply states, and accessibility names for all controls.

- [ ] **Step 2: Run focused settings tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings effects`
Expected: FAIL.

- [ ] **Step 3: Implement App actions, Effects page and Profiles section**

Use existing `switch_row`, slider/control styles and text input; keep all press handlers state-only (bump generation + queue job). Add `Effects` icon or reuse the closest existing sidebar icon. Add preview scenes `effects-default`, `effects-simulated`, `effects-profiles` for headless capture.

- [ ] **Step 4: Run settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-settings/src
git commit -m "feat(settings): add effects page and named profile controls"
```

### Task 7: Previews, snapshots, docs and end-to-end verification

**Files:**
- Modify: `crates/omn-bar/src/bar/previews.rs`, `crates/omn-bar/src/modules/{network,audio}/previews.rs`, `crates/omn-dock/src/dock/previews.rs` only if new scenes need them
- Modify: `README.md`, `AGENTS.md`
- Tests: existing preview/snapshot tests plus `scripts/verify-dock-snapshots.sh`

- [ ] **Step 1: Add/verify preview coverage**

Confirm default bar and dock snapshots are byte-identical; add new preview scenes for simulated and opaque effects without changing existing default captures. Add settings preview scenes from Task 6 to headless tests.

- [ ] **Step 2: Document the effect schema and profiles**

Update `README.md` and `AGENTS.md` with `effects` keys, mode meanings, `effect-profiles.jsonc`, `OMN_SETTINGS_PROFILES`, apply/unapply semantics and the compositor dependency boundary.

- [ ] **Step 3: Run full verification**

Run:
```sh
nix develop -c cargo test --workspace
nix develop -c scripts/verify-dock-snapshots.sh
```
Expected: all tests pass; `dock snapshots: all identical` unless an explicit new scene was added to the verifier.

- [ ] **Step 4: Live check on niri**

Build and relaunch `omn-settings`, `omn-bar` and `omn-dock` under `nix develop -c` with PID verification; exercise saving a profile, applying it, changing a control, unapplying, and confirming the bar/dock update live through the watchers.

- [ ] **Step 5: Commit**

```bash
git add README.md AGENTS.md crates/omn-bar/src crates/omn-dock/src crates/omn-settings/src
git commit -m "docs: document portable effects and named profiles"
```
