# Collapsible CPU/RAM Wheels Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make a click on either the `CPU` or `RAM` label collapse both wheels into a compact vertical `CPU`/`RAM` stack with a short animation, pause the shared CPU/RAM sampler when no selected, manually shown display has expanded wheels, and restore the expanded wheels on a second click.

**Architecture:** `Deck` owns the per-display in-memory `collapsed` flag and freezes wheels while collapsed. `usage::provider` gains a cloneable demand gate that collapses per-display selection/expansion bits plus the process-wide manual-shown bit into edge-triggered `Shown`/`Hidden` commands for the existing sampler thread. `BarGroup` and each bar feed the gate; the control socket stops commanding the provider directly. The wheel view renders expanded and collapsed branches from the flag, using Rune presence transitions for the wheel windows and matched label buttons for the stack, with all press wiring in the bar layer.

**Tech Stack:** Rust 2024, Rune UI (`Transition`, `matched`, `hit`, `on_press`, `motion_gate`), existing `std::sync::mpsc` provider channel, existing `scripts/verify-snapshots.sh` captures.

**Spec:** `docs/superpowers/specs/2026-12-27-usage-wheel-collapse-design.md`

## Global Constraints

- Stay inside the existing layer rule: `runtime -> bar -> modules -> (ui, desktop) -> (theme, i18n)`. Wheel drawing in `modules` must not name `Bar`; pass a generic press callback or keep press wiring in `bar/view.rs`. Do not add an architecture exception.
- Scenes and previews start on the expanded layout. Do not persist the collapsed state to any config file; it lives only in each `Bar`'s `Deck`.
- Press handlers do no file work; the collapse press only flips the in-memory flag and sends through the existing in-memory provider channel.
- The sampler thread, its intervals, failure counters and `pause()` baseline rules stay unchanged. Pausing is process-wide and edge-triggered from the demand gate.
- Keep the expanded layout, geometry and pixels identical: existing `bar-dark`, `bar-light`, `bar-solid`, `bar-light-solid` and wheel snapshots must stay byte-identical.
- A motion change ships with `motion_gate` cells; fix findings rather than allowing them, unless an allowance has a written reason.
- Do not commit or push unless the user explicitly asks. The commit boundaries below are for when a commit is requested; otherwise leave all work in the working tree.
- `cargo clippy` has pre-existing failures in `crates/omn-bar/src/modules/network/`; do not add new findings in touched files.

## Review Focus

- Clicking the `CPU` label or the `RAM` label performs the same single toggle of both wheels; there is no independent per-wheel state.
- After the exit motion no wheel element is presented; the compact labels stack vertically with `CPU` above `RAM`, stay inside the 33 pt bar, and keep accessible names `CPU` then `RAM`.
- Clicking either compact label restores the wheels, including any spin in progress, at the original expanded geometry.
- Collapsed state is per display and survives the bar's hide/show path and monitor-selection reapplication.
- The sampler is paused when `manual_shown == false` or no selected display has expanded wheels, and resumes exactly once on the first effective demand edge; duplicate toggles emit no extra commands.
- A collapsed bar does not redraw or wake for wheel animations or late/in-flight sampler readings.
- Motion gate cells for collapse and expand settle without jump, reversal or continued waking.
- Existing snapshots remain byte-identical; only the new compact capture and its `SHA256SUMS` line are added.

---

### Task 1: Edge-triggered sampler demand gate

**Files:**
- Modify: `crates/omn-bar/src/modules/usage/service/provider.rs`
- Test: inline `#[cfg(test)] mod tests` in `provider.rs`

**Interfaces:**
- `Commands` gains a detached constructor for tests/previews: `pub fn detached() -> Self` (a channel with its receiver dropped; sends fail silently like the existing detached command handles).
- Add cloneable process-wide gate and per-display handle:
  ```rust
  #[derive(Clone)]
  pub struct Demand { /* Arc<Mutex<DemandState>> + Commands */ }
  #[derive(Clone)]
  pub struct DisplayDemand { /* Arc<Mutex<DemandState>> + Commands + index */ }

  impl Demand {
      pub fn new(commands: Commands) -> Self;
      pub fn detached() -> Self;
      pub fn display(&self, index: usize) -> DisplayDemand;
      pub fn set_manual_shown(&self, shown: bool);
      pub fn set_selected(&self, index: usize, selected: bool);
  }
  impl DisplayDemand {
      pub fn detached() -> DisplayDemand;
      pub fn set_expanded(&self, expanded: bool);
  }
  ```
- `DemandState` holds `manual_shown: bool` (default `true`), `displays: Vec<DisplayState>` (each default `selected: true, expanded: true`), and `effective: bool` starting `true` to match the provider thread's initial visible state. `display(index)` ensures the slot exists without emitting a command.
- Effective demand is `manual_shown && displays.iter().any(|d| d.selected && d.expanded)`.
- On each setter compute the new effective value; if it changed, send `Command::Shown`/`Command::Hidden` through `Commands` and store it. Send while the gate lock is held so two threads cannot reorder edges; the channel send is non-blocking.

- [ ] **Step 1: Write failing demand-gate tests**

In `provider.rs` tests, use `channel()` and `try_recv()` to prove:
- two displays at defaults emit no initial command; collapsing one while the other is expanded emits nothing; collapsing the second emits `Hidden`; repeating either state emits nothing; expanding one emits `Shown`.
- manual hide while expanded emits `Hidden`; collapse/expand operations while hidden emit nothing; manual show with one expanded emits `Shown`; manual show with all collapsed emits nothing; collapsing the last expanded display while manually shown emits `Hidden`.
- deselecting the only expanded display emits `Hidden`; reselecting it emits `Shown`; deselecting an already collapsed display emits nothing; reselecting while manually hidden emits nothing.
- a newly registered display defaults to selected/expanded and does not re-emit when effective demand is already true.

- [ ] **Step 2: Run the failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::usage::service::provider::tests`
Expected: FAIL because `Demand`, `DisplayDemand` and `Commands::detached` do not exist.

- [ ] **Step 3: Implement the demand gate**

Keep `Command`, `Commands::command`, `channel()`, `Handle`, `spawn` and `run` behavior intact. Lock-poison recovery follows existing codebase style (`unwrap_or_else(|p| p.into_inner())`). Do not add threads or timers to the gate.

- [ ] **Step 4: Run the provider tests**

Run: `nix develop -c cargo test -p omn-bar modules::usage::service::provider::tests`
Expected: PASS.

- [ ] **Step 5: Commit (only if requested)**

```bash
git add crates/omn-bar/src/modules/usage/service/provider.rs
git commit -m "feat(usage): gate the sampler on per-display demand"
```

### Task 2: Collapsed state in the wheel deck

**Files:**
- Modify: `crates/omn-bar/src/modules/usage/view/wheel/state.rs`
- Test: inline tests in `crates/omn-bar/src/modules/usage/view/wheel/tests.rs`

**Interfaces:**
- `Deck` gains a private `collapsed: bool` (initial `false`), a remembered last poll time, and:
  ```rust
  impl Deck {
      pub fn collapsed(&self) -> bool;
      pub fn set_collapsed(&mut self, collapsed: bool);
      pub fn toggle_collapsed(&mut self) -> bool; // returns the new collapsed value
      pub fn set_reading(&mut self, reading: Reading, now: f64) -> bool; // false while collapsed
      pub fn step(&mut self, now: f64) -> bool;                          // false while collapsed
      pub fn wait(&self, now: f64) -> Option<f64>;                       // None while collapsed
  }
  ```
- `Deck::new` stays expanded with rest values and no spins.
- While collapsed, `set_reading` ignores the reading, `step` advances nothing, and `wait` returns `None`; the wheel targets, rows, blank flags and positions stay as they were.
- Preserve the animation clock across the collapse: on collapsing, remember the last observed poll time (or the spin's start time if no poll has run); while collapsed do not advance it; on the first expanded call to `set_reading(now)` or `step(now)`, shift existing wheels' active `started` and finite `hold_until` deadlines by the time spent collapsed *before* applying the new reading or stepping, then mark the rebase done. A new spin started by that expanded reading keeps its own `now` start untouched. Add a small `Wheel` helper for the shift. A wheel resting has no deadlines to shift.

- [ ] **Step 1: Write failing deck tests**

Add tests in `wheel/tests.rs`:
- toggling returns `true` then `false` and ignores readings while collapsed, preserving both wheel targets and rows.
- a collapsed deck with a reading due emits `step == false` and `wait == None`; expanding lets the next `set_reading` start/queue normally.
- a wheel caught mid-spin stays at the same `pos()` through collapsed `step` calls and `wait` returns `None`; after expanding, its next step resumes from the same position and finishes after the remaining spin time instead of jumping to the landing.

- [ ] **Step 2: Run the failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::usage::view::wheel::tests`
Expected: FAIL on missing collapsed API.

- [ ] **Step 3: Implement deck collapse and clock preservation**

Keep `Wheel`'s existing spin math unchanged apart from the deadline shift helper. Do not add a progress clock or alter `WHEEL_MAX_TRAVEL`, spin durations, holds or `belts`.

- [ ] **Step 4: Run the wheel tests**

Run: `nix develop -c cargo test -p omn-bar modules::usage::view::wheel::tests`
Expected: PASS.

- [ ] **Step 5: Commit (only if requested)**

```bash
git add crates/omn-bar/src/modules/usage/view/wheel/state.rs crates/omn-bar/src/modules/usage/view/wheel/tests.rs
git commit -m "feat(usage): add a collapsed state to the wheel deck"
```

### Task 3: Wire demand into each bar and the visibility group

**Files:**
- Modify: `crates/omn-bar/src/bar/mod.rs` (`Bar`, `Setup`, `for_display`, `init`, toggle method)
- Modify: `crates/omn-bar/src/modules/usage/service/provider.rs` (`publish` skips collapsed bars)
- Modify: `crates/omn-bar/src/runtime/mod.rs` (create `Demand`, pass per-display handles and group handle)
- Modify: `crates/omn-bar/src/runtime/overlays.rs` (`BarGroup`)
- Modify: `crates/omn-bar/src/runtime/ipc/server.rs` (remove direct provider commands)
- Test: `crates/omn-bar/src/bar/tests.rs`

**Interfaces:**
- `Bar` gains `usage_demand: usage::provider::DisplayDemand`; `Setup` gains the same field. `bar::init()` uses `usage::provider::DisplayDemand::detached()`.
- `Bar` gets `pub(crate) fn toggle_usage(&mut self)`:
  ```rust
  let collapsed = self.wheels.toggle_collapsed();
  self.usage_demand.set_expanded(!collapsed);
  ```
- `runtime::run` creates `let usage_demand = usage::provider::Demand::new(usage_commands.clone());`, enumerates displays, gives display `index` a `usage_demand.display(index)` handle in its `bar::Setup`, and passes `usage_demand.clone()` to `BarGroup::new`.
- `BarGroup` stores `usage_demand: Demand`.
  - `BarGroup::apply` copies `Visibility::selected` into the gate via `set_selected` after releasing the visibility lock (selected copied first), then executes the mask plan.
  - `BarGroup::hide` calls `usage_demand.set_manual_shown(false)`; `BarGroup::show` calls `set_manual_shown(true)`.
  - `BarGroup::new` takes the demand handle. The gate starts at manual shown/selected/expanded defaults, matching the initial mapped overlays.
- `ipc::server::serve(group: BarGroup)` no longer takes `usage_commands`; `Show` calls `group.show()`, `Hide` calls `group.hide()`. `Toggle` remains resolved by `protocol::serve` into those two paths. Update the call in `runtime/mod.rs`.
- `usage::provider::publish`'s `update_if` returns `false` without changing `state.usage` when `state.wheels.collapsed()` is true, so a late in-flight sample cannot wake or re-render a collapsed bar. Its next reading after expansion updates normally.

- [ ] **Step 1: Write a failing bar-to-demand test**

In `bar/tests.rs`, construct `(commands, rx) = usage::provider::channel()`, build a `Demand::new(commands)` and `demand.display(0)`, assign that handle to a fresh `init()` bar's `usage_demand`, then:
- call `toggle_usage()`: `rx.try_recv()` yields `Command::Hidden`, and `wheels.collapsed()` is true;
- call `toggle_usage()` again: `rx.try_recv()` yields `Command::Shown`, and `wheels.collapsed()` is false;
- confirm a third call yields one `Hidden`, with no duplicate queued commands.

- [ ] **Step 2: Run the failing test**

Run: `nix develop -c cargo test -p omn-bar bar::tests::toggling_usage`
Expected: FAIL because the bar has no demand handle/toggle method yet.

- [ ] **Step 3: Implement runtime wiring and publish guard**

Thread the handle through all `Setup` construction sites (runtime and `bar::init`). Keep `runtime/mod.rs`'s provider start order: the channel exists before `Demand::new`, and `group.apply` queues any initial `Hidden` before `providers::start` consumes it. Do not change `Visibility`'s own tests or monitor rules.

- [ ] **Step 4: Run bar and demand tests**

Run: `nix develop -c cargo test -p omn-bar bar::tests`
Expected: PASS. Then run `nix develop -c cargo test -p omn-bar modules::usage::service::provider::tests` again. Both PASS.

- [ ] **Step 5: Commit (only if requested)**

```bash
git add crates/omn-bar/src/bar/mod.rs crates/omn-bar/src/modules/usage/service/provider.rs crates/omn-bar/src/runtime/mod.rs crates/omn-bar/src/runtime/overlays.rs crates/omn-bar/src/runtime/ipc/server.rs crates/omn-bar/src/bar/tests.rs
git commit -m "feat(bar): pause the usage sampler when no bar shows its wheels"
```

### Task 4: Clickable labels, compact stack and wheel motion

**Files:**
- Modify: `crates/omn-bar/src/modules/usage/view/wheel/view.rs`
- Modify: `crates/omn-bar/src/modules/usage/view/wheel/mod.rs` (compact measurements and exports if needed)
- Modify: `crates/omn-bar/src/bar/view.rs`
- Test: `crates/omn-bar/src/bar/tests.rs`

**Interfaces:**
- Add compact measurements in `wheel/mod.rs`, for example `WHEEL_STACK_GAP: f32 = 1.0` and `WHEEL_COMPACT_LABEL_H: f32 = 12.0` (tune only within the bar height; `2 * 12 + 1 = 25 <= 33`).
- Change `wheel::block` to:
  ```rust
  pub fn block<S: 'static>(
      cpu: WheelMeter,
      ram: WheelMeter,
      colors: &WheelColors,
      collapsed: bool,
      toggle: impl Fn(&mut S) + Clone + 'static,
  ) -> El
  ```
  The generic callback keeps `modules` from importing `Bar`; `bar/view.rs` passes `|s: &mut Bar| s.toggle_usage()`.
- Expanded branch: same `[CPU label][CPU wheel][RAM wheel][RAM label]` with the existing keys (`label-cpu`, `wheel-cpu`, `wheel-ram`, `label-ram`), gaps (`WHEEL_LABEL_GAP`, `WHEEL_WHEEL_GAP`), fonts and colors. Each label is a pressable wrapper (`row().h(BAR_H).items_center().hit().cursor(Cursor::Pointer).role("button").label("CPU"/"RAM")`) with the existing text child keyed `label-cpu`/`label-ram`, `.matched("usage-label-cpu"/"usage-label-ram")`, and `.on_press(toggle.clone())`; the wrapper adds no horizontal padding so expanded label/wheel geometry and pixels stay unchanged. Each wheel window carries `.transition(Transition::scale(0.85))` (the scale transition already includes the fade).
- Collapsed branch: centered vertical `col().h(BAR_H).items_center().justify_center().gap(WHEEL_STACK_GAP)` with only the two matched, pressable label wrappers in `CPU` then `RAM` order. Compact text children use keys `label-cpu-compact` and `label-ram-compact`, the same `WHEEL_LABEL` font and `colors.label`. Compact wrappers use height `WHEEL_COMPACT_LABEL_H` and small horizontal padding for a usable hit area; both call the same `toggle` closure.
- `bar/view.rs` passes `s.wheels.collapsed()` and the callback above. No changes to `Deck` or demand wiring are needed in the view.

- [ ] **Step 1: Write failing render and interaction tests**

Add a small click helper in `bar/tests.rs` matching the settings tests: center a presented key, `pointer_move`, `pointer_down`, `pointer_up`, then `rt.frame(1.0 / 60.0)`; add a settle helper that advances `rt.frame(1.0 / 60.0)` for at least 0.8 s. Pin the clock in new tests (or freeze `epoch_ms`) so a real minute tick never adds unrelated frames. Cover:
- Clicking `label-cpu` collapses: immediately `rt.state.wheels.collapsed()` is true and the demand handle (wired with a test channel as in Task 3) emitted `Hidden`; after settling, `presented("wheel-cpu")` and `presented("wheel-ram")` are both `None`, `presented("label-cpu-compact")` and `presented("label-ram-compact")` exist, the CPU rect is above the RAM rect (`cpu[1] + cpu[3] <= ram[1]`), both sit inside `0..=SURFACE`, and their horizontal centers match. In the accessibility tree the compact labels are in `CPU` then `RAM` order.
- Clicking `label-ram` also collapses (test both labels as entry points), and clicking either `label-cpu-compact` or `label-ram-compact` expands again, restoring the expanded `wheel-cpu`, `wheel-ram`, `label-cpu`, `label-ram` rects and the sound icon/right-row geometry within a small tolerance.
- Expanded rendering before any click still passes the existing geometry, text-order and snapshot expectations.
- After collapsing, applying `motion::hide_target` and then `motion::show_target` through `rt.update` leaves `wheels.collapsed()` true and the compact layout rendered; showing does not re-expand the wheels.
- A collapsed bar with a pinned clock does not redraw for wheels: with `rt.poll = Some(poll)`, record `rt.stats.commits`, change `rt.state.usage` to new values, advance several frames, and assert commits and wheel targets do not change.

- [ ] **Step 2: Run the failing render tests**

Run: `nix develop -c cargo test -p omn-bar bar::tests`
Expected: FAIL on the new `block` signature and missing compact keys/behavior.

- [ ] **Step 3: Implement the expanded/compact view and label press wiring**

Use `rune::{Cursor, Transition}` in the wheel view. Keep text notes/comments on why the labels are shared matched buttons and why the callback is generic. Do not import `crate::Bar` in `modules`.

- [ ] **Step 4: Run the bar render tests**

Run: `nix develop -c cargo test -p omn-bar bar::tests`
Expected: PASS.

- [ ] **Step 5: Commit (only if requested)**

```bash
git add crates/omn-bar/src/modules/usage/view/wheel/view.rs crates/omn-bar/src/modules/usage/view/wheel/mod.rs crates/omn-bar/src/bar/view.rs crates/omn-bar/src/bar/tests.rs
git commit -m "feat(bar): animate the CPU/RAM block into a compact label stack"
```

### Task 5: Motion-gate cells for collapse and expansion

**Files:**
- Create: `crates/omn-bar/src/bar/motion_tests.rs`
- Modify: `crates/omn-bar/src/bar/mod.rs` (`#[cfg(test)] mod motion_tests;`)
- Test: inline in `motion_tests.rs`

**Interfaces:**
- A helper builds a settled real `Bar` with a pinned clock and resting wheels (`Deck::new(63, 88)`, matching `Reading`), so `poll` cannot trigger a clock tick or wheel spin.
- Use `rune::motion_gate::{self, AllowRow, Job, Run}` and the same cadence as the dock cells: `Runtime::new(bar, view, (1280.0, WINDOW_H), Env::new(true, 1.0))`, `rt.poll = Some(poll)`, `Run::new(rt, 60.0)`, `idle(0.2)`, `step()`.
- A recording clicks a real label with `Run::tap(&mut rt, "label-cpu")` from the settled expanded bar, plays 0.8 s, calls `quiet()`, plays 0.3 s and returns `r.rec`. An expansion recording starts from a `Bar` whose `wheels.set_collapsed(true)` was set before the first frame and taps `label-cpu-compact`.
- Test registers cells `"bar/usage-collapse"` and `"bar/usage-expand"` with `motion_gate::gate_rows(cells, ALLOW)`.

- [ ] **Step 1: Write the motion-gate test**

Add the module declaration and the two cells. Start with `const ALLOW: &[AllowRow] = &[];` so any jump, reversal or continued wake fails the gate.

- [ ] **Step 2: Run the failing/finding test**

Run: `nix develop -c cargo test -p omn-bar bar::motion_tests`
Expected: compile after Task 4; the gate must pass with no findings. If Rune reports a jump/reversal on a named element, inspect the recording and fix the view motion (for example layout spring or transition placement) rather than adding an allowance.

- [ ] **Step 3: Fix any motion findings in the view, then re-run**

Do not weaken the cell duration or quiet window to hide continued waking. Only an unavoidable, understood one-frame instant change may get an `AllowRow::new(...)` with its written reason, matching the dock policy.

- [ ] **Step 4: Run the motion test and bar tests**

Run: `nix develop -c cargo test -p omn-bar bar::motion_tests bar::tests`
Expected: PASS.

- [ ] **Step 5: Commit (only if requested)**

```bash
git add crates/omn-bar/src/bar/motion_tests.rs crates/omn-bar/src/bar/mod.rs crates/omn-bar/src/modules/usage/view/wheel/view.rs
git commit -m "test(bar): gate the usage block collapse motion"
```

### Task 6: Compact preview, snapshot and README

**Files:**
- Modify: `crates/omn-bar/src/bar/previews.rs`
- Modify: `scripts/verify-snapshots.sh`
- Modify: `crates/omn-bar/snapshots/SHA256SUMS` (via `UPDATE=1 scripts/verify-snapshots.sh`)
- Create: `crates/omn-bar/snapshots/bar-dark-compact.png`
- Modify: `README.md` (CPU and RAM section)
- Test: preview scene assertion in `crates/omn-bar/src/bar/tests.rs`

**Interfaces:**
- Add `scene_bar_dark_compact(s: &mut Bar)` that calls `scene_bar_dark(s)` and then `s.wheels.set_collapsed(true)`; add `("bar-dark-compact", scene_bar_dark_compact)` to `previews::SCENES`.
- Add a test that the `bar-dark-compact` scene exists, sets `wheels.collapsed()`, and renders the compact keys without wheels.
- In `scripts/verify-snapshots.sh`, after the existing full-bar loop, render:
  ```sh
  run "$BIN" --window omn-bar --scene bar-dark-compact \
    --snap "$SNAPSHOTS/bar-dark-compact.png" --size 1280x33 --scale 2 --theme dark --at 1.0
  ```
- In `README.md`, update the CPU/RAM section:
  - Document that pressing either `CPU` or `RAM` toggles both wheels: collapsed hides the wheels with a short scale/fade and shows a centered vertical `CPU`/`RAM` stack, still clickable; expanded restores the original geometry and in-flight spin.
  - State the flag is in-memory per display, initially expanded, survives bar hide/show, and is not persisted.
  - Update the sampler paragraph to say reads stop whenever the bar is manually hidden or no selected display has expanded wheels, resume with the existing baseline rules, and that label presses only update an in-memory demand gate.
  - Add the `bar-dark-compact` snapshot command and describe it after the existing bar captures.

- [ ] **Step 1: Add the preview scene and its test**

Add the scene and assertion first; run `nix develop -c cargo test -p omn-bar bar::tests` and confirm the test fails until the scene is registered.

- [ ] **Step 2: Run the test**

Run: `nix develop -c cargo test -p omn-bar bar::tests`
Expected: PASS after adding the scene.

- [ ] **Step 3: Regenerate snapshots and verify unchanged captures**

Run: `UPDATE=1 scripts/verify-snapshots.sh`
Expected: the existing `bar-*.png` and all other existing captures keep their previous hashes; only `crates/omn-bar/snapshots/bar-dark-compact.png` is new in `SHA256SUMS`. Then run `scripts/verify-snapshots.sh` with no `UPDATE`; expected: `snapshots: all identical`.

- [ ] **Step 4: Update README**

Add the docs above and mention the compact scene in the snapshot explanation. Keep the existing wheel/bar snapshot command block accurate, adding the compact line.

- [ ] **Step 5: Run the full checks**

Run:
```sh
nix develop -c cargo test --workspace
scripts/verify-snapshots.sh
```
Expected: all workspace tests pass and every snapshot matches `SHA256SUMS`. Optionally build `cargo build -p omn-bar` and check `./target/debug/omn-bar --help` still works. Do not run clippy as a gate because of the documented pre-existing network findings.

- [ ] **Step 6: Commit (only if requested)**

```bash
git add crates/omn-bar/src/bar/previews.rs crates/omn-bar/src/bar/tests.rs scripts/verify-snapshots.sh crates/omn-bar/snapshots/SHA256SUMS crates/omn-bar/snapshots/bar-dark-compact.png README.md
git commit -m "docs(bar): pin and document the compact CPU/RAM layout"
```
