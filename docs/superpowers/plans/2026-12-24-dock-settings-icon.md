# Dock settings cog icon and continuous bell Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [x]`) syntax.

**Goal:** Replace the dock separator's settings click with a Rune-drawn Lucide cog icon immediately right of the rule, and make the magnification bell continuous across the rule, icon, message and gaps.

**Architecture:** Add `dock::settings_icon` for the Rune stroke drawing; extend `dock::layout`'s synthetic elements with a settings slot between separator and dynamic/message, carried through `Pose`/`RestLayout`/`Dock`/`Capture`/`view`; remove the automatic rest-aim shortcuts over separator/message zones so the pointer x always drives the bell, and route clicks on the settings/message synthetic slots against their current drawn rects. Separator plain/Ctrl presses become inert.

**Tech Stack:** Rust 2024, Rune `Shape::stroke_svg`/`canvas`/`Live`, existing dock layout/tests/previews; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-24-dock-settings-icon-design.md`

## Global Constraints

- `omn-dock` must not import `omn-bar` or `omn-settings`; no new dependencies.
- Never run live compositor commands in tests; tests drive the runtime/fakes.
- Keep the press path free of file I/O; settings launch stays through `Launcher`.
- Bar snapshots and bar verifier stay untouched; dock snapshots regenerate only with
  `UPDATE=1 scripts/verify-dock-snapshots.sh` and are inspected.
- Do not run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Leave changes uncommitted unless asked; rebuild and relaunch the live dock under
  `nix develop -c` with PID verification.

## Review Focus

- Pointer motion across the separator/settings/message zones must never call `aim(None)`; Ctrl
  freeze and pointer leave still rest the row.
- Settings-icon press routing must work on the drawn slot even when the row has magnified and
  shifted it, and must not steal presses from adjacent app slots or the message.
- The settings icon must stay inside the pill/surface at every size, item count, focus and
  pointer-anchor pose, and toggling `OMN` ↔ dynamic apps must not clip the wider row.
- A press on the separator rule (plain or Ctrl) must queue nothing and not alter app state.
- Lucide cog strokes must parse and paint non-empty inside the icon canvas in both themes.

---

### Task 1: Rune cog glyph

**Files:**
- Create: `crates/omn-dock/src/dock/settings_icon.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs`

**Interfaces:**
- `settings_icon::shape(size: f32, color: Color) -> Shape`
- `settings_icon::view(size: f32, color: Color) -> El`
- Constants: 24×24 grid, 1.75 pt stroke based on the 24 grid, Lucide `cog` path data (twelve rays plus two arc-path circles).

- [x] **Step 1: Write failing glyph tests**

In `settings_icon.rs` tests assert `shape(24.0, Color::WHITE)` is not empty and contains four
stroke ops, and that `view(24.0, Color::WHITE)` produces a 24×24 canvas.

- [x] **Step 2: Run the focused test to verify it fails**

Run: `nix develop -c cargo test -p omn-dock settings_icon`
Expected: FAIL because the module/function does not exist.

- [x] **Step 3: Implement `settings_icon.rs` and register `mod settings_icon;`**

Use `Shape::new().stroke_svg(path, stroke, LineCap::Round, color)` for each path and
`.view_box(24.0, 24.0)`, with `stroke = 2.0 * size / 24.0`; `view` wraps it in
`canvas(shape).size(size, size)`.

- [x] **Step 4: Run glyph tests**

Run: `nix develop -c cargo test -p omn-dock settings_icon`
Expected: PASS.

---

### Task 2: Settings slot layout, drawing, continuous bell and press routing

**Files:**
- Modify: `crates/omn-dock/src/dock/layout.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs`
- Modify: `crates/omn-dock/src/dock/view.rs`
- Modify: `crates/omn-dock/src/dock/previews.rs`
- Modify: `crates/omn-dock/src/dock/tests.rs`
- Modify: `README.md`, `AGENTS.md`, `crates/omn-dock/src/main.rs`, `scripts/verify-dock-snapshots.sh`

**Interfaces:**
- `Geometry` gains `rest_settings_rect() -> [f32; 4]`; `RestLayout`/`Pose` gain
  `settings: [f32; 4]`; synthetic order is `separator`, `settings`, `message`.
- `Dock` gains `settings_rect: Live<[f32; 4]>`, `settings_slot: [f32; 4]`;
  `Dock::on_settings(x) -> bool` and `Dock::on_message(x) -> bool` use current drawn slots with a
  half-gap margin; test helper `settings_hit_rect() -> [f32; 4]` reads the rest slot.
- `view` draws `dock-settings-slot`/`dock-settings-icon` (Rune cog, `theme::text(theme)`,
  `.role("button").label("Settings")`) after the separator slot with the app-icon bell/expansion/
  rise animation bindings; capture stores its total scale and offset.
- `present("dock-separator")` stays; separator plain/Ctrl presses are inert; settings icon
  plain/Ctrl presses launch `omn-settings`; message plain inert, Ctrl launches.
- `move_pointer_with` and `set_ctrl_frozen` no longer special-case separator/message zones.

- [x] **Step 1: Write failing layout, rendering, press and continuity tests**

Add/adjust in `layout`/`tests.rs`:
- Settings slot is present with zero pins/dynamic, sits right of separator and before message or
  first dynamic app, is skipped by `slot_at`, and all poses fit the surface for sizes/counts.
- Exact size expectations grow by `icon + gap` per scene (e.g. 30 items pill `943.0`, surface
  `1126.168`; 15 items rest row `523.0`; pointer surface `623.8`).
- Render test finds `dock-settings-icon` inside the pill, right of the rule, with accessible name
  `Settings`; message slot sits right of the icon.
- Press test: rule plain/Ctrl queues nothing; settings icon plain/Ctrl queues `omn-settings`;
  message plain inert/Ctrl queues it; app press still runs fixture app; failing launcher logs only.
- Continuity test: with row(3,4), moving pointer to last pin, rule, settings icon, first dynamic
  keeps the pill wider than rest and adjacent bell values > 1 instead of collapsing; moving off
  the band still rests.

- [x] **Step 2: Run focused dock tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock`
Expected: FAIL on missing settings slot/icon/press/continuity.

- [x] **Step 3: Implement layout, pose, capture, view and press/continuity changes**

- In `layout.rs`: add settings width `icon` and count `+1` in `extra_elements`; place settings
  slot in `rest_layout`, `centred_row` and `warped`; add to `Pose`/`RestLayout`; keep gap rhythm.
- In `mod.rs`: add `settings_rect`/`settings_slot` and `Capture.settings`; update
  `new`/`rebuild`/`apply_pose`; remove separator/message rest shortcuts from pointer motion and
  Ctrl unfreeze; add `on_settings`/`on_message` drawn-slot hit checks; press routing: settings
  starts settings, rule and plain message inert, Ctrl+message starts settings, otherwise
  `activate()`.
- In `view.rs`: render the settings slot (capture/settled/live rect, motion cut, no scale/rise)
  with the cog canvas and accessible label; update preview `exit_scene` capture.
- Update existing width/press/freeze tests to the new layout/behaviour; keep Ctrl freeze tests.

- [x] **Step 4: Run dock tests**

Run: `nix develop -c cargo test -p omn-dock`
Expected: PASS.

- [x] **Step 5: Update docs, scene sizes and dock snapshots**

Update README/AGENTS/main.rs docs and the verify script's size comments/arguments for the wider
row; run `nix develop -c bash -c 'UPDATE=1 scripts/verify-dock-snapshots.sh'`, inspect the
separator/icon captures, then run `nix develop -c scripts/verify-dock-snapshots.sh` and expect
`all identical`.

- [x] **Step 6: Verify workspace, clippy, build and live relaunch**

Run: `nix develop -c cargo test --workspace`
Expected: PASS.
Run: `nix develop -c cargo clippy --all-targets -p omn-settings -p omn-dock`
Expected: no findings.
Build `omn-dock`, restart the live `./target/debug/omn-dock` under `nix develop -c`, verify new
PID and `omn-dock status` answers `shown`.
