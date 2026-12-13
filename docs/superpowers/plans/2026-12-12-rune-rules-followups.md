# Rune Rules Follow-ups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Close the four gaps the Rune-rules audit found: mirror Rune's missing `accesskit_unix` patch, write the applicable rules into `AGENTS.md`, add a `motion_gate` cell for the dock pointer row, and take the language-catalog reload off the control card's press handler.

**Architecture:** Four independent changes. The manifest learns the ninth vendored patch. A new documentation section states the app-side Rune rules with the one local exception. A new test module drives the real dock on the virtual clock through `rune::motion_gate` and asserts the pointer entry and exit settle without shaking or waking. The config watcher gains a fingerprint of the language folder and owns the catalog reload; the press handler only opens the card.

**Tech Stack:** Rust 2024, Rune (`efdfd97`), `serde_json`, the existing config watcher. No new dependency, no unsafe.

**Spec:** The audit report in this session (pinned Rune `AGENTS.md` at `efdfd97`, sections classified).

## Global Constraints

- Rust edition 2024, toolchain 1.99.1. Do not add dependencies. Do not introduce unsafe code.
- Do not run `cargo fmt`; preserve the surrounding formatting by hand.
- Files, comments, tests and docs are English. The conversation is Spanish.
- **Do not commit and do not push.** Leave every change in the working tree (repository `AGENTS.md`).
- Build and test inside `nix develop`: `nix develop -c cargo test --workspace`.
- `cargo clippy --all-targets` has pre-existing errors in `crates/omn-bar/src/modules/network/` and `crates/omn-bar/src/theme/settings.rs`; add none in the files touched here.
- The pinned Rune checkout is `~/.cargo/git/checkouts/rune-c9b805e9ed8a3730/efdfd97`. Never edit it.

---

### Task 1: Mirror Rune's `accesskit_unix` patch

Rune's own `[patch.crates-io]` has nine entries; this manifest has eight. On Linux, `accesskit_unix` is currently resolved from crates.io, so Rune's AT-SPI `TableCell` patch is not applied.

**Files:**
- Modify: `Cargo.toml` (the `[patch.crates-io]` table)
- Modify: `Cargo.lock` (regenerated)

**Interfaces:**
- Consumes: the pinned rev `efdfd97e11b2c22120014f495cb4ef3c198f9719`.
- Produces: nothing in code; the lock entry for `accesskit_unix` moves from crates.io to the Rune git source.

- [ ] **Step 1: Add the ninth entry**

After the `accesskit_atspi_common` line, add:

```toml
accesskit_unix = { git = "https://github.com/anomalyco/rune", rev = "efdfd97e11b2c22120014f495cb4ef3c198f9719" }
```

The vendored crate is version `0.24.1` and requires `accesskit_atspi_common 0.21.1`, which the lock already resolves from the same rev, so the graph does not change beyond the source.

- [ ] **Step 2: Re-resolve the lock**

```sh
nix develop -c cargo update -p accesskit_unix
```

Expected: the command prints `Locking accesskit_unix v0.24.1 (git+https://github.com/anomalyco/rune?rev=efdfd97...#efdfd97...)`, or no change if Cargo already picked the patch.

- [ ] **Step 3: Verify the source in the lock**

```sh
grep -A3 '^name = "accesskit_unix"' Cargo.lock
```

Expected: exactly one block, with `source = "git+https://github.com/anomalyco/rune?rev=efdfd97e11b2c22120014f495cb4ef3c198f9719#efdfd97e11b2c22120014f495cb4ef3c198f9719"`.

- [ ] **Step 4: Build**

```sh
nix develop -c cargo build -p omn-dock
nix develop -c cargo build -p omn-bar
```

Expected: both succeed. If Cargo reports it cannot find the package in the git source, stop and report — do not add a `path` patch.

---

### Task 2: Write the Rune rules section in `AGENTS.md`

**Files:**
- Modify: `AGENTS.md`

**Interfaces:**
- Consumes: the classification in the audit report; the nine patches from Task 1.
- Produces: a reference the later tasks' comments can point to.

- [ ] **Step 1: Insert the section before `## Working style`**

```markdown
## Rune rules that apply here

- The pinned Rune rev is a dependency: never edit its checkout, and move every `[patch.crates-io]`
  entry to the new rev in the same change (nine today, mirroring Rune's own list).
- Slow work stays off the UI thread: config loading, provider startup and desktop scans land through
  `update_if`, which commits only when the value differs.
- Never read, stat or write a file on the UI thread during a frame, input or animation. Language
  catalogs reload in the config watcher, not in the press that opens the control card.
- `poll` returns true only when something visible changed, and every frame request ends when its
  work does; a resting surface draws nothing.
- A handler that only moves a live value calls `live_only`; a handler that changes what the view
  reads must not.
- Read the sizes a view needs, not whole rects, and bound every cache in entries and bytes.
- A motion change ships with a `motion_gate` cell; fix a finding, or allow it with a written reason.
- Drive animation and delayed UI work from the runtime clock, not from a thread that sleeps.
- A rev bump is a build change: Rune may add fields to the types this repo builds as literals
  (`AppSpec`, `Env`, `OverlaySpec`, `TextStyle`, `RunOptions`, `LayerSpec`), so compile and run the
  whole suite before it lands.
- Performance claims come from paired, alternating runs on a `--profile perf` build; say what a
  headless number leaves out.
- Known exception: the settings file is written on the press that flips it, one small atomic
  rewrite. Keep it that way; do not add more file work to a press path.
```

- [ ] **Step 2: Check the section fits the file**

```sh
awk '/^## Rune rules that apply here/,/^## Working style/' AGENTS.md | wc -l
```

Expected: 25 lines or fewer. Fix the wrapping by hand if needed; do not run a formatter.

---

### Task 3: Add a `motion_gate` cell for the dock pointer row

**Files:**
- Create: `crates/omn-dock/src/dock/motion_tests.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs` (register the test module only)

**Interfaces:**
- Consumes: `Dock::new`, `Dock::with_anchor`, `Dock::settle`, `Dock::move_pointer`, `Dock::rest`, `dock::poll`, `dock::view::view`, `Geometry::item_center`, `Geometry::surface_w`, `Geometry::window_h`, `Anchor::Pointer`, `Anchor::ambient`.
- Produces: two recorded cells, `dock/pointer-entry` and `dock/pointer-exit`, checked by `rune::motion_gate::gate_rows`.

- [ ] **Step 1: Register the module**

Beside the existing `#[cfg(test)] mod tests;` in `crates/omn-dock/src/dock/mod.rs`, add:

```rust
#[cfg(test)]
mod motion_tests;
```

- [ ] **Step 2: Write the cells**

Create `crates/omn-dock/src/dock/motion_tests.rs`:

```rust
//! Motion-gate cells for the pointer row: a pointer that enters and leaves must move the row
//! smoothly and then stop asking for frames.

use rune::motion_gate::{self, AllowRow, Job, Run};
use rune::{Env, Runtime};

use super::layout::*;
use super::view::view;
use super::*;

/// Nothing is expected to fail: a row that shakes, reverses or keeps waking fails the gate.
const ALLOW: &[AllowRow] = &[];

/// One pointer gesture on a 15-item dock at 1.5×, recorded at the row's own 60 Hz cadence.
///
/// `enter` starts at rest and the pointer arrives; otherwise the dock starts settled under the
/// pointer and it leaves. `tx.live_only` and `request_poll` mirror `view::moved` and `view::changed`
/// so the poll runs in the input's own frame.
fn cell(enter: bool) -> motion_gate::Recording {
    let geometry = Geometry::from_icon_size(24.0, Anchor::Pointer.ambient()).with_items(15);
    let size = (geometry.surface_w(), geometry.window_h());
    let x = geometry.item_center(7);
    let mut dock = Dock::new(geometry, Magnify::Full).with_anchor(Anchor::Pointer);
    if !enter {
        dock.settle(Some(x));
    }
    let mut rt = Runtime::new(dock, view, size, Env::new(true, 1.5));
    rt.poll = Some(poll);
    let mut r = Run::new(rt, 60.0);
    r.idle(0.2);
    r.step();
    if enter {
        r.act("pointer enters", move |rt| {
            rt.update(|s, tx| {
                s.move_pointer(x);
                tx.live_only();
                tx.request_poll();
            });
        });
    } else {
        r.act("pointer leaves", |rt| {
            rt.update(|s, tx| {
                s.rest();
                tx.live_only();
                tx.request_poll();
            });
        });
    }
    r.play(0.8);
    r.quiet();
    r.play(0.3);
    r.rec
}

#[test]
fn pointer_entry_and_exit_pass_the_motion_gate() {
    let cells: Vec<(String, Job)> = vec![
        ("dock/pointer-entry".into(), Box::new(|| cell(true)) as Job),
        ("dock/pointer-exit".into(), Box::new(|| cell(false)) as Job),
    ];
    motion_gate::gate_rows(cells, ALLOW);
}
```

- [ ] **Step 3: Run the cell**

```sh
nix develop -c cargo test -p omn-dock motion_tests
```

Expected: one passing test and a summary line naming two cells and zero findings.

- [ ] **Step 4: Handle any finding honestly**

Print the full report if it fails:

```sh
MOTION_GATE_OUT=/tmp/opencode/dock-motion.txt nix develop -c cargo test -p omn-dock motion_tests -- --nocapture
```

A finding that describes the row genuinely shaking, reversing or waking after settle is a bug: fix `omn-dock` (or report it), never widen the gate. A finding that names the exit's deliberate 120 ms grace is allowed with a row carrying the reason, for example:

```rust
const ALLOW: &[AllowRow] = &[
    AllowRow::new("stall", "dock/pointer-exit", "dock", "the 120 ms exit grace is a deliberate dwell").max(2),
];
```

Every allow row must carry a written reason and the smallest match cap; a row that matches nothing is reported as unused.

---

### Task 4: Move the language-catalog reload into the config watcher

**Files:**
- Modify: `crates/omn-bar/src/i18n.rs` (folder fingerprint + test)
- Modify: `crates/omn-bar/src/runtime/config_watch.rs` (watch the folder)
- Modify: `crates/omn-bar/src/bar/control_center.rs` (drop `refresh_languages`)
- Modify: `crates/omn-bar/src/bar/mod.rs` (drop the press-path call)

**Interfaces:**
- Produces: `i18n::stamps(dir: &Path) -> Option<Vec<(OsString, Option<(SystemTime, u64)>)>>`, a sorted fingerprint of the `*.jsonc` files in `dir` (`None` when the folder cannot be read).
- Consumes: `i18n::path()`, `i18n::refresh(setting)`, `settings::Language::setting()`.

- [ ] **Step 1: Write the failing test**

In the `#[cfg(test)] mod tests` of `crates/omn-bar/src/i18n.rs`, beside the existing `temp_dir` helper tests, add:

```rust
#[test]
fn a_folder_fingerprint_tracks_added_and_edited_catalogs() {
    let dir = temp_dir("folder-fingerprint");
    let empty = stamps(&dir);
    std::fs::write(dir.join("es.jsonc"), "{}").expect("a catalog");
    let added = stamps(&dir);
    assert_ne!(empty, added, "a new catalog changes the fingerprint");
    std::fs::write(dir.join("es.jsonc"), "{} ").expect("an edit");
    let edited = stamps(&dir);
    assert_ne!(added, edited, "an edited catalog changes the fingerprint");
    assert_eq!(stamps(&dir), edited, "an unchanged folder stamps the same");
    drop(std::fs::remove_dir_all(&dir));
}
```

Run it and expect a compile error: `stamps` does not exist.

- [ ] **Step 2: Implement `stamps`**

Add near `Registry::load` in `crates/omn-bar/src/i18n.rs`:

```rust
/// Every `*.jsonc` file in `dir` with its modified time and length, sorted by name.
///
/// The config watcher compares two readings: a file added, removed, renamed or edited changes
/// the list, while an unreadable (or missing) folder is `None`. The folder is not created here;
/// [`Registry::load`] owns seeding.
pub(crate) fn stamps(
    dir: &Path,
) -> Option<Vec<(OsString, Option<(std::time::SystemTime, u64)>)>> {
    let entries = std::fs::read_dir(dir).ok()?;
    let mut out: Vec<_> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "jsonc"))
        .filter_map(|path| {
            let name = path.file_name()?.to_owned();
            let meta = std::fs::metadata(&path).ok()?;
            Some((name, Some((meta.modified().ok()?, meta.len()))))
        })
        .collect();
    out.sort();
    Some(out)
}
```

- [ ] **Step 3: Run the test**

```sh
nix develop -c cargo test -p omn-bar a_folder_fingerprint
```

Expected: pass.

- [ ] **Step 4: Wire the watcher**

In `crates/omn-bar/src/runtime/config_watch.rs`:

1. Add `let lang_path = i18n::path();` beside the other paths.
2. Include `&& lang_path.is_none()` in the early-return condition.
3. Before the loop, add:

```rust
let mut last_lang = lang_path.as_deref().and_then(i18n::stamps);
```

4. Inside the loop, after the settings check, add:

```rust
let stamp = lang_path.as_deref().and_then(i18n::stamps);
if stamp.is_some() && stamp != last_lang {
    last_lang = stamp;
    reload_language(&controls, &language.setting());
}
last_lang = stamp;
```

Only a readable folder reloads, so deleting it is not silently undone; a folder that reappears (or appears for the first time) reloads once.

5. Replace the settings branch's inline reload with the same helper, and add the helper below `reload_colours`:

```rust
/// Reloads the catalogs for `setting` and repaints; `i18n::refresh` also fires the registered
/// change hook, so every surface follows.
fn reload_language(controls: &[OverlayHandle<control_center::State>], setting: &str) {
    let (_, warnings) = i18n::refresh(setting);
    for warning in warnings {
        eprintln!("omn-bar: language: {warning}");
    }
    for control in controls {
        control.update(|_, _| {});
    }
}
```

The settings branch becomes:

```rust
if let Some(saved) = settings::read_language() {
    language.remember(&saved);
    reload_language(&controls, &saved);
}
```

- [ ] **Step 5: Remove the press-path reload**

In `crates/omn-bar/src/bar/mod.rs`, inside `toggle_controls`, remove:

```rust
// The trigger is the bar-height strip at the button, so the card hangs a fixed gap
// below the bar instead of below the shorter 24 pt button.
if !state.open {
    state.refresh_languages();
}
state.trigger = under_bar(rect);
```

keeping the trigger comment and `state.trigger = under_bar(rect);`.

In `crates/omn-bar/src/bar/control_center.rs`, delete the whole `refresh_languages` method and its doc comment. Leave the `i18n` import: `t`, `choices` and `select` still use it.

- [ ] **Step 6: Prove the press path is clean**

```sh
rg -n "refresh_languages" crates/omn-bar/src
```

Expected: no output. Then:

```sh
nix develop -c cargo test --workspace
```

Expected: the whole suite passes.

---

### Task 5: Final verification

- [ ] **Step 1: Run the suite from a clean-ish build**

```sh
nix develop -c cargo test --workspace
```

- [ ] **Step 2: Confirm the intended diff only**

```sh
git status --short
git diff --stat
```

Expected: `AGENTS.md`, `Cargo.toml`, `Cargo.lock`, `crates/omn-bar/src/i18n.rs`, `crates/omn-bar/src/runtime/config_watch.rs`, `crates/omn-bar/src/bar/control_center.rs`, `crates/omn-bar/src/bar/mod.rs`, the new plan and the new `motion_tests.rs`. No commit, no push.

- [ ] **Step 3: Report**

State: the nine patch entries, the section line count, the motion-gate cell names and findings, the watcher change, and the two small settings writes that remain (documented in the section as the known exception).

---

## Outcome

- Task 1 landed as planned: `accesskit_unix 0.24.1` now resolves from the pinned rev, and the lock changes only that block (a plain `cargo update -p` also re-picked older `windows-sys`/`hashbrown` versions for unrelated crates, so the block was swapped by hand and `cargo build --locked` verified it).
- Task 3 found one real modelling issue, not a motion one: the input band is an ink-free hit surface, but `on_press_tx` promotes a default group to `button`, so the gate read it as a leaf button over every label. `on_background_press_tx` keeps the press routing and the surface role; both cells then pass with no allow rows.
- Task 4 landed as planned; `cargo test --workspace` passes 501 + 12 + 47 tests.
