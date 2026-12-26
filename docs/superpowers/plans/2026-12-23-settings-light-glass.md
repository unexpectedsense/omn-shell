# Settings light glass translucency Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [x]`) syntax.

**Goal:** Make the light settings palette's blurred content and sidebar visibly translucent over the compositor blur, matching the glass read of the dark palette.

**Architecture:** Only `omn-settings::theme` changes: lower the light+blur content alpha to `0.68` and light+blur sidebar alpha to `0.58`, leaving the dark, opaque-fallback, blur, tile and sheen code untouched. Tests pin the new alphas and the configured-sidebar alpha path; README and the shadow/blur design note record the new values.

**Tech Stack:** Rust 2024, existing `omn-settings` theme and test harness; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-23-settings-light-glass-design.md`

## Global Constraints

- `omn-settings` must not import `omn-bar` or `omn-dock`. No new dependencies.
- Do not run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Bar snapshots and the bar verifier stay untouched.
- Leave changes uncommitted unless asked; rebuild and relaunch the live `omn-settings` binary under `nix develop -c` with PID verification.

## Review Focus

- Light + blur must be translucent while light without blur (compositor cannot blur) stays nearly opaque for legibility.
- Dark glass alphas must remain `0.78` content and `0.65` sidebar.
- A configured six-digit `sidebar_fill` must take the new light blur alpha (`0.58`), while an eight-digit configured colour keeps its own alpha.
- The sidebar sheen and tile fills must stay unchanged.
- The live light window must still pass text legibility and clearly show background bleed over the compositor blur.

---

### Task 1: Lower the light glass pane alphas

**Files:**
- Modify: `crates/omn-settings/src/theme.rs`
- Modify: `README.md`
- Modify: `design/2026-12-21-window-shadow-and-blur.md`

**Interfaces:**
- `theme::colors(dark: bool, blur: bool, palette: &Palette) -> Colors` keeps its signature.
- `sidebar_tint(palette: &Palette, dark: bool, blur: bool) -> Color` keeps its signature.

- [x] **Step 1: Write the failing theme tests**

In `theme.rs` tests update `a_configured_sidebar_fill_overrides_both_modes` to expect
`custom.alpha(0.58)` for the light blur case, and add:

```rust
#[test]
fn light_glass_is_translucent_and_keeps_the_opaque_fallback() {
    let light = colors(false, true, &Palette::default());
    let dark = colors(true, true, &Palette::default());
    let opaque_light = colors(false, false, &Palette::default());
    assert!((light.outer_fill.a - 0.68).abs() < 1e-6, "{}", light.outer_fill.a);
    assert!((light.sidebar_fill.a - 0.58).abs() < 1e-6, "{}", light.sidebar_fill.a);
    assert!((dark.outer_fill.a - 0.78).abs() < 1e-6, "{}", dark.outer_fill.a);
    assert!((dark.sidebar_fill.a - 0.65).abs() < 1e-6, "{}", dark.sidebar_fill.a);
    assert!((opaque_light.outer_fill.a - 0.98).abs() < 1e-6);
    assert!((opaque_light.sidebar_fill.a - 0.98).abs() < 1e-6);
    assert!(light.sidebar_sheen.a > 0.0);
    assert!(light.outer_fill.a < dark.outer_fill.a);
    assert!(light.sidebar_fill.a < dark.sidebar_fill.a);
}
```

- [x] **Step 2: Run the theme tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings theme::tests`
Expected: FAIL because the light alphas are still `0.86` / `0.70`.

- [x] **Step 3: Implement the light alpha changes**

In `theme.rs::colors`'s light branch change `if blur { 0.86 } else { 0.98 }` to
`if blur { 0.68 } else { 0.98 }`. In `sidebar_tint` change `(false, true) => 0.70` to
`(false, true) => 0.58`. Leave dark values, sheen, tile fills and borders untouched.

Update `README.md`'s sidebar glass note and `design/2026-12-21-window-shadow-and-blur.md`'s light
glass references so they state `#d8dfe4` at 58 % for the light blurred sidebar and 68 % for the
light blurred content pane.

- [x] **Step 4: Run the settings tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

- [x] **Step 5: Verify workspace, clippy, live relaunch and screenshot**

Run: `nix develop -c cargo test --workspace`
Expected: PASS.
Run: `nix develop -c cargo clippy --all-targets -p omn-settings -p omn-dock`
Expected: no findings.
Build `omn-settings`, kill the old live process, relaunch `./target/debug/omn-settings` under
`nix develop -c`, verify a new PID and that `omn-settings focus` answers `focused`; capture a
light-theme screenshot with `grim` and check the content/sidebar pixels show stronger background
bleed while text remains legible.
