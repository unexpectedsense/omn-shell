# Settings panel theme Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [x]`) syntax.

**Goal:** Make the `omn-settings` window palette follow the Dock page's `Light theme` state instead of the system dark mode, so toggling it recolours the settings panel live.

**Architecture:** `view()` currently computes its `Colors` from `cx.system_dark()` and compositor blur support. Change the dark-mode input to `!s.light_theme`, leaving blur support untouched. Add a view test that inspects rendered element fills before/after pressing the switch, and extend the appearance preview-scene test to check the painted palette.

**Tech Stack:** Rust 2024, Rune, `omn-config`, existing `omn-settings` theme/test harness; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-settings-panel-theme-design.md`

## Global Constraints

- `omn-settings` must not import `omn-bar` or `omn-dock`. No new dependencies.
- No file reads, writes or stats on UI frames or presses.
- Do not run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Bar snapshots and the bar verifier stay untouched.
- Leave changes uncommitted unless asked; rebuild and relaunch the live `omn-settings` binary under `nix develop -c` with PID verification.

## Review Focus

- The initial window palette must match `theme` read from `dock.jsonc` on startup, including when that file is missing (dark default).
- A failed theme save restores `s.light_theme` to the last saved value, so the settings palette must revert with it.
- An external watcher refresh of `theme` must recolour an idle settings window.
- The `Glass` switch must not change the settings window palette or its compositor blur decision.
- The existing `settings-dock-light` and `settings-dock-light-glass` preview scenes must capture the light palette.

---

### Task 1: Drive the settings palette from the dock theme

**Files:**
- Modify: `crates/omn-settings/src/view.rs`
- Modify: `README.md`

**Interfaces:**
- `view(s: &App, cx: &mut Cx<App>) -> El` keeps its signature and uses `let dark = !s.light_theme;`.
- `theme::colors(dark, blur, &s.palette)` is unchanged.

- [x] **Step 1: Write the failing view tests**

In `view.rs` tests add a helper:

```rust
fn fill_of(rt: &Runtime<App>, key: &str) -> Color {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
        .unwrap_or_else(|| panic!("no element with key {key:?}"))
        .fill
}
```

Add `the_light_theme_switch_recolours_the_settings_window`:

```rust
#[test]
fn the_light_theme_switch_recolours_the_settings_window() {
    let mut rt = runtime(app());
    let dark_content = fill_of(&rt, "settings-content");
    let dark_sidebar = fill_of(&rt, "settings-sidebar");
    let blur = dark_content.a < 0.9;
    let dark = crate::theme::colors(true, blur, &crate::theme::Palette::default());
    let light = crate::theme::colors(false, blur, &crate::theme::Palette::default());
    assert_eq!(dark_content, dark.outer_fill);
    assert_eq!(dark_sidebar, dark.sidebar_fill);

    click(&mut rt, "light-theme-switch");
    assert!(rt.state.light_theme);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(fill_of(&rt, "settings-content"), light.outer_fill);
    assert_eq!(fill_of(&rt, "settings-sidebar"), light.sidebar_fill);

    click(&mut rt, "light-theme-switch");
    assert!(!rt.state.light_theme);
    rt.settle_all();
    rt.frame(0.0);
    assert_eq!(fill_of(&rt, "settings-content"), dark.outer_fill);
    assert_eq!(fill_of(&rt, "settings-sidebar"), dark.sidebar_fill);
}
```

Extend `the_four_dock_appearance_preview_scenes_render_their_switches` to assert the painted
palette:

```rust
let content = fill_of(&rt, "settings-content");
let blur = content.a < 0.9;
let expected = crate::theme::colors(!light, blur, &crate::theme::Palette::default());
assert_eq!(content, expected.outer_fill, "{name}");
assert_eq!(
    fill_of(&rt, "settings-sidebar"),
    expected.sidebar_fill,
    "{name}"
);
```

- [x] **Step 2: Run the tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings view::tests::the_light_theme_switch_recolours_the_settings_window view::tests::the_four_dock_appearance_preview_scenes_render_their_switches`
Expected: FAIL because the light palette is never used (`settings-content` stays dark).

- [x] **Step 3: Implement the palette input change**

In `view.rs::view` replace `let dark = cx.system_dark();` with `let dark = !s.light_theme;`, keeping
`let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);` and the rest unchanged.

Update `README.md`'s `omn-settings` introduction and Dock page note so it no longer says the window
follows the system light/dark mode and instead says it follows the dock `theme` value on the Dock
page.

- [x] **Step 4: Run settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

- [x] **Step 5: Verify workspace, clippy, previews and live relaunch**

Run: `nix develop -c cargo test --workspace`
Expected: PASS.
Run: `nix develop -c cargo clippy --all-targets -p omn-settings -p omn-dock`
Expected: no findings.
Render the four appearance previews (`settings-dock`, `settings-dock-light`,
`settings-dock-glass`, `settings-dock-light-glass`) and inspect that the light scenes have the
light settings palette.
Build `omn-settings`, kill the old live process, relaunch `./target/debug/omn-settings` under
`nix develop -c`, verify a new PID and that `omn-settings focus` answers `focused`.
