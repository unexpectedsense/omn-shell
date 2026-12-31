# Bar control-centre settings icon Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [x]`) syntax for tracking.

**Goal:** Add a compact, dock-style Rune-drawn settings cog to the bar control card header that launches `omn-settings-app` off the UI thread and closes the card.

**Architecture:** A new `bar::settings_icon` module draws Lucide's `cog` with `Shape::stroke_with`/`canvas`. `bar::control_center::State` carries an injectable launch closure defaulting to the bar's existing thread-backed `widgets::launch`; the view puts the 24 pt tile at the right of the title row. A new localized `control.settings` key names the button and tooltip.

**Tech Stack:** Rust 2024, Rune `El`/`Shape`/`canvas`, existing bar i18n, control-centre preview and snapshot scripts; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-30-bar-control-settings-icon-design.md`

## Global Constraints

- Work on branch `development`; do not commit or push.
- `omn-bar` must not import `omn-dock` or `omn-settings-app`; only launch `omn-settings-app` by name.
- Built-in bar glyphs stay Rune `Shape`/`canvas` with primitive polylines/arcs, never `stroke_svg` or SVG assets.
- Tests must inject a fake launcher and never start a process.
- Do not change card dimensions or non-control snapshots; only the six `controls-*` captures may change.
- Respond to the user in Spanish; leave changes uncommitted unless asked.

## Review Focus

- The button sits in the header right of `Control Center`, 24×24, without changing card height.
- Only the cog is drawn: no tile fill, radius or hover wash.
- Pressing the button requests exactly `omn-settings-app`, closes the card, and never blocks the UI thread.
- Accessible label/tooltip follow the active catalog (`Settings` / `Configuración`).

---

### Task 1: Rune cog glyph

**Files:**
- Create: `crates/omn-bar/src/bar/settings_icon.rs`
- Modify: `crates/omn-bar/src/bar/mod.rs`

**Interfaces:**
- `settings_icon::shape(size: f32, color: Color) -> Shape` draws Lucide's cog (12 rays, inner ring,
  outer ring) with `Shape::stroke_with`/`LineCap::Round`/`view_box(24, 24)`.
- `settings_icon::view(size: f32, color: Color) -> El` wraps `shape(size * 0.75, color)` in an
  18 pt canvas for a 24 pt tile.
- Constants: grid 24, stroke 1.75, glyph ratio 0.75.

- [x] **Step 1: Write failing glyph tests** covering fourteen stroke ops, non-empty shapes at
  16/24/48/96 pt, and a source scan forbidding `stroke_svg`, `fill_svg`, `<svg` and `.svg"`.

- [x] **Step 2: Run focused test** `nix develop -c cargo test -p omn-bar settings_icon` and
  confirm it fails because the module is absent.

- [x] **Step 3: Implement the module and register `pub(crate) mod settings_icon;`.**

- [x] **Step 4: Run focused test and confirm PASS.**

---

### Task 2: Card header button, launcher injection, i18n and tests

**Files:**
- Modify: `crates/omn-bar/src/bar/control_center.rs`
- Modify: `crates/omn-bar/src/bar/widgets.rs` (expose `launch` to sibling `bar`)
- Modify: `crates/omn-bar/src/i18n.rs`
- Modify: `crates/omn-bar/assets/lang/en.jsonc`, `crates/omn-bar/assets/lang/es.jsonc`
- Tests: inline in `control_center.rs`, `i18n.rs` coverage remains automatic

**Interfaces:**
- `const SETTINGS_BUTTON: f32 = 24.0; const SETTINGS_RADIUS: f32 = 6.72; const SETTINGS_COMMAND: &str = "omn-settings-app";`
- `State` gains a private `launch: Arc<dyn Fn(Vec<String>) + Send + Sync>` defaulting to
  `Arc::new(widgets::launch)`; tests replace it directly in the module.
- `fn settings_button(colors) -> El` keyed `control-settings`, role `button`, localized label +
  tooltip, transparent, hit-testable, containing the cog canvas with no tile fill or hover wash.
- Header row: title text grows and the settings button is appended on the right.
- `Msg::ControlSettings` -> key `control.settings`, English `Settings`, Spanish `Configuración`.

- [x] **Step 1: Write failing tests**:
  - render/accessibility test finds `control-settings` with role `button`, label and help
    `Settings`, its 24×24 rect inside the header top region, and transparent fill/radius with no
    hover wash.
  - click test with fake launcher opens a card, clicks `control-settings` through
    `Runtime::pointer_*`, asserts one recorded `["omn-settings-app"]` and `state.open == false`.

- [x] **Step 2: Run focused tests** `nix develop -c cargo test -p omn-bar control_center` and
  confirm failure.

- [x] **Step 3: Implement launcher field, helpers, button, header layout and catalog keys.**

- [x] **Step 4: Run focused tests** and confirm PASS.

---

### Task 3: Snapshots, docs and verification

**Files:**
- Modify: `README.md` (Control centre section)
- Modify: `AGENTS.md` (bar layout/control-centre notes)
- Regenerate: `crates/omn-bar/snapshots/controls-*.png` and `SHA256SUMS` via
  `nix develop -c bash -c 'UPDATE=1 scripts/verify-snapshots.sh'` (only controls differ)

- [x] **Step 1: Document the header settings cog and its launch/close behavior.**

- [x] **Step 2: Run full workspace tests** `nix develop -c cargo test --workspace`.

- [x] **Step 3: Regenerate snapshots once, inspect/inspect hashes, then run
  `nix develop -c scripts/verify-snapshots.sh`.** Confirm only the six `controls-*` captures
  changed and the verifier says all identical.

- [x] **Step 4: Run clippy on touched targets** if available, checking no new findings in touched
  files; report pre-existing network errors if encountered.
