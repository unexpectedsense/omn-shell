# Language Combobox Implementation Plan

> **For agentic workers:** Use TDD: write a failing test, make it pass minimally, then run the workspace suite. Steps use checkbox (`- [x]`) syntax.

**Goal:** Replace the `omn-settings` Bar page language radio list with a Rune-drawn dropdown combobox that is anchored, height-capped and vertically scrollable, with full combobox/listbox accessibility and keyboard behaviour.

**Architecture:** `App` gains a `language_open` flag and small open/close helpers; `view.rs` builds the trigger row in the tile and, while open, mounts a full-window scrim plus an anchored modal listbox in a root layer above the base window (mirroring `rune-kit::root` and `rune-kit::Select` without adding `rune-kit`). `icons.rs` adds the chevron; `theme.rs` adds dropdown surface colours; `previews.rs` adds an open scene.

**Tech Stack:** Rust 2024, Rune pinned in the workspace manifest, `omn-config`, `omn-theme`, `serde_json`; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-22-omn-settings-language-dropdown-design.md`

## Global Constraints

- `omn-settings` must not import `omn-bar` or `omn-dock`, and the bar/dock must not import `omn-settings`. It depends only on `omn-config`, `omn-theme`, `rune` and `serde_json`.
- No file read, write or stat on a UI frame, press or animation; choosing queues the existing worker job. Opening, closing and dismissing never call `choose_language`.
- Keep existing accessible names and ordering: `Language`, `Automatic`, every catalog name, `Unavailable`. Do not rename existing keys (`language-trigger`, `language-selector`) unnecessarily.
- Rune types and APIs come from the pinned checkout; do not edit the checkout or move patches.
- Never run live compositor commands (`niri msg`, `mmsg`, `hyprctl`) or state-changing system commands in tests. Rendering tests use `Runtime::new` with `Env::new(true, 1.0)`.
- Do not run `rustfmt` on `crates/omn-settings/src/main.rs`.
- Bar snapshots must stay byte-identical; do not run `scripts/verify-snapshots.sh`.
- Leave changes uncommitted; rebuild and relaunch `omn-settings` live under `nix develop -c` after the visual change and verify the new PID.

---

## File Structure

**Modify**
- `crates/omn-settings/src/app.rs` — `language_open`, open/close/toggle helpers, close on option choose and page switch; state tests.
- `crates/omn-settings/src/view.rs` — combobox trigger, root overlay mounting, scrim, scroll viewport, listbox/options, disabled unavailable row; replace radio-list tests with combobox tests.
- `crates/omn-settings/src/icons.rs` — Lucide chevron-down/up glyph; shape test.
- `crates/omn-settings/src/theme.rs` — dropdown/menu fill and border tokens for dark and light.
- `crates/omn-settings/src/previews.rs` — `settings-bar-open` scene.
- `crates/omn-settings/src/main.rs` — module docs only if wording mentions the language selector (no structural change).

**Create**
- `docs/superpowers/specs/2026-12-22-omn-settings-language-dropdown-design.md`
- `docs/superpowers/plans/2026-12-22-omn-settings-language-dropdown.md`

**Read-only references**
- `rune-kit` checkout `crates/rune-kit/src/overlays/select.rs` and `overlay.rs` for trigger/listbox/modal/scrim patterns.
- `rune-kit` checkout `crates/rune-kit/tests/integration/select_keyboard.rs` for keyboard expectations.

---

### Task 1: State flag and transitions (`app.rs`)

**Files:** `crates/omn-settings/src/app.rs`

**Interfaces:** `App` field `pub(crate) language_open: bool`; methods `open_language(&mut self)`, `close_language(&mut self)`, `toggle_language(&mut self)`; existing `choose_language(&mut self, code: &str)` unchanged; `set_page` closes the list.

- [x] **Step 1: Write failing state tests**

Add tests in `app.rs`:
- `language_list_starts_closed_and_toggles_without_rewriting`: `from_parts` has `language_open == false`; `toggle_language` flips true/false; `language` stays `"auto"` with no queued job.
- `closing_the_language_list_keeps_the_saved_value`: set `language = "es"`, `open_language`, `close_language`; value and `saved_language` unchanged.
- `choosing_a_language_closes_the_list`: open, call a choose path (`choose_language("es")` then `close_language()` or a dedicated helper), assert `language == "es"` and `language_open == false`, and an unknown/disabled `"fr"` call leaves `language` unchanged.
- `switching_pages_closes_the_language_list`: open, `set_page(Page::Bar)` then `set_page(Page::Dock)`, flag false.

- [x] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings app::tests`
Expected: FAIL (fields/methods missing or assertions fail).

- [x] **Step 3: Implement minimally**

Add the `language_open: bool` field defaulted to `false` in `from_parts`; add `open_language`, `close_language`, `toggle_language`; make `set_page` set `self.language_open = false`. Keep `choose_language` semantics (`"auto"` or a catalog code, no duplicate save when unchanged). Do not add file work.

- [x] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-settings app::tests`
Expected: PASS.

---

### Task 2: Chevron glyph and dropdown colours (`icons.rs`, `theme.rs`)

**Files:** `crates/omn-settings/src/icons.rs`, `crates/omn-settings/src/theme.rs`

**Interfaces:** `icons::chevron(open: bool, color: Color) -> El`; `Colors` fields `menu_fill: Color`, `menu_border: Color` (both modes).

- [x] **Step 1: Write failing tests**

`icons.rs`: assert both chevron states draw a non-empty shape (`Shape::new().stroke_svg(CHEVRON_DOWN/CHEVRON_UP, ...)`). `theme.rs`: assert light and dark `Colors` differ and the menu fill/border alpha is strong enough (opaque-ish) and finite.

- [x] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings icons::tests theme::tests`
Expected: FAIL (missing function/fields).

- [x] **Step 3: Implement**

Add Lucide 24-grid path constants: down `m6 9 6 6 6-6`, up `m18 15-6-6-6 6`, slot 14 pt, stroke scaled like `glyph`, `canvas(shape).size(slot, slot)`, `view_box(24, 24)`. Choose dark `menu_fill` around `oklcha(0.235, 0.012, 255.0, 0.98)` / `menu_border` `oklcha(0.50, 0.014, 252.0, 0.50)`; light `menu_fill` `oklcha(0.995, 0.002, 255.0, 0.98)` / `menu_border` `oklcha(0.72, 0.008, 255.0, 0.45)`. Keep `Colors: Copy, PartialEq`.

- [x] **Step 4: Run tests**

Run: `nix develop -c cargo test -p omn-settings icons::tests theme::tests`
Expected: PASS.

---

### Task 3: Trigger row and open listbox overlay (`view.rs`)

**Files:** `crates/omn-settings/src/view.rs`

**Interfaces:**
- `language_trigger(s: &App, c: &Colors) -> El`: `.key("language-trigger")`, `.role("combobox")`, `.label("Language")`, `.has_popup(HasPopup::Listbox)`, `.controls("language-listbox")`, `.expanded(s.language_open)`, `.a11y_value(current_label)`, `.focusable(true)`, focus ring, hover, press toggles (`state.toggle_language()`), on_key opens on Enter/Space/Up/Down (and Alt+Down) when closed and returns false otherwise. Displays current label (`Auto`/catalog name/`fr (unavailable)`) and `icons::chevron(s.language_open, c.text.alpha(0.7))`; text/chevron children are `a11y_hidden`.
- `language_listbox(s: &App, c: &Colors) -> El`: outer `col().key("language-listbox").role("listbox").label("Language").focus_group().focus_return("language-trigger").max_h(LANGUAGE_LIST_MAX_H).min_h(0.0).shrink().w(LANGUAGE_MENU_W)`; inner scroll viewport `col().w_full().shrink().min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).scroll_edge_fade(12.0).scroll_margin(12.0)` around rows `col().key("language-options").w_full().padding(4.0).gap(2.0).items_stretch()`.
- Each option built from `s.language_choices()`: available rows get `.hit()`, `.cursor(Cursor::Pointer)`, `.hover(c.row_hover)`, `.focusable(true)`, `.focus_highlight(c.row_hover)`, `.on_press` closure that calls `state.close_language(); state.choose_language(&code)`. Unavailable rows get `.disabled(true)`, no press handler, muted text, `Unavailable` hint, and still `.focus_selected(true)`? Set `focus_selected(choice.checked)` for selected marker; make sure disabled option is excluded from navigation. All options: `.key(format!("language-option-{}-{i}", choice.code))`? Keep existing test-clickable key `language-{code}` for the option row, `.role("option")`, `.label(label)`, `.position_in_set(i+1, total)`, `.h(28.0)`, `.px(10.0)`, `.items_center()`, `.justify_between()`, selected fill `c.row_selected`, marker `icons::radio(choice.checked, ...)`, text `LABEL`/`NAV_IDLE`/`VALUE` and colour as today.
- `view()` wraps the base window in a full-window root `el().key("settings-root").w_full().h_full().child(base)`; base becomes `col().key("settings-base").w_full().h_full().padding(SHADOW_PAD).child(card)`. When `s.language_open`, append:
  1. scrim `el().key("language-scrim").role("none").absolute(0.0, 0.0).w_full().h_full().on_press_tx(|s: &mut App, _| s.close_language())`;
  2. anchored listbox `surface` (styled with `menu_fill`, `menu_border`, `TILE_RADIUS`, `shadow(4.0, 12.0, c.shadow)`), wrapped with `.modal_tx(true, |s, _| s.close_language())` and `.anchored_fit("language-trigger", Side::Bottom, Align::Start, 2.0)`.
- Keep `language-selector` key on the trigger? Move it to the trigger row or wrapper; use `.key("language-trigger")` for the trigger anchor and wrap inside tile if needed.

Constants: `LANGUAGE_LIST_MAX_H = 180.0`, menu width matches trigger tile inner width (`WIDTH - 2*SHADOW_PAD - SIDEBAR_W - 2*18.0 - 12.0` = 434.0, or named layout constants), row height 28.0, list gap 2.0, padding 4.0.

- [x] **Step 1: Write failing render tests in `view.rs`**

Extend the test `Node` capture with `value`, `selected`, `expanded`, `has_popup`, `controls`, `position`/`set_size`, `focused`. Helpers: `open_language(&mut rt)` clicking `language-trigger`; `key_press(&mut rt, Key)` sending `KeyEvent` + frame; `selected_option(nodes, name)`.
Tests:
1. `bar_page_shows_a_language_combobox_trigger`: Bar page; find `combobox` named `Language`; assert key `language-trigger`, value `"Automatic"`, collapsed, popup `listbox`, controls includes `language-listbox`, focused only after Tab; no `option` nodes and no `English`/`Español` names until opened; switch/other controls still present.
2. `opening_the_language_list_shows_all_options_anchored_below`: click trigger; `rt.state.language_open`; listbox exists with role `listbox`, name `Language`, bounds within window; each option role `option` names `["Automatic","English","Español"]`, positions `1..3`, selected on `Automatic`; listbox rect top is at/below trigger rect bottom (gap ≥ 0) and inside window.
3. `choosing_a_language_from_the_list_closes_it_and_updates_the_value`: open, click option `language-es`; `language == "es"`, `language_open == false`, listbox gone, trigger value `"Español"`, reopened list selects `Español`; trigger still accessible.
4. `the_unavailable_language_is_marked_selected_and_disabled`: `language = "fr"`, Bar page closed: trigger value `fr (unavailable)`; open: option `fr (unavailable)` has `selected == Some(true)` and `disabled`; `Unavailable` name present; clicking it leaves `language == "fr"` and list open (or at least value unchanged); keyboard navigation skips it; `rt.state.language == "fr"` throughout.
5. `escape_and_outside_press_close_the_list_and_return_focus`: open via keyboard focus/Enter; Escape closes list, window still same state (`rt.state` alive; `on_key` not closing window during open Escape), focus back on `language-trigger`; reopen, click outside scrim (e.g. near window corner), list closes, value unchanged, focus on trigger; a second Escape while closed still invokes window key behavior only if testable (or assert on_key returns true).
6. `keyboard_navigation_chooses_with_enter_or_space`: Tab to trigger; Space/Down opens; focus lands on selected option; Down moves to next, Up back, Home/End endpoints, Tab stays inside; Enter chooses highlighted option and closes with focus on trigger; Space does the same; Escape closes without choosing.
7. `many_catalogs_scroll_inside_the_capped_list`: construct `App` with ~20 catalogs; open; listbox presented height ≤ 180.0; option rows collectively taller than viewport; scroll viewport present (`language-scroll`); keyboard End focuses last option and brings it into view (its presented bounds inside listbox height); wheel over listbox changes `[scroll]` offset or moves content; unavailable row disabled.

Update existing tests that assumed radios: `navigation_switches_between_dock_and_bar_and_preserves_controls` (open list to see options and choose `language-es`), `an_unavailable_saved_language_is_shown_checked_and_disabled`. Keep `starts_on_dock...` unchanged.

- [x] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings view::tests`
Expected: FAIL (radio-button lookups missing, combobox/listbox absent).

- [x] **Step 3: Implement the trigger, root overlays, scrim and listbox**

Follow the interfaces above and mirror `rune-kit::Select`/`overlay` patterns. Notes:
- `rune::el()` root with `.child(base.w_full().h_full())`, scrim and anchored overlay in that paint order.
- Modal on the surface before `.anchored_fit`; the list's `.focus_return("language-trigger")` returns focus on removal.
- The scrim press closes; the trigger's opening press must not immediately re-trigger dismissal (Rune applies queued state after the press; verify with click tests).
- Use `.a11y_hidden()` on decorative text/indicator/chevron children; keep option `.label(...)`.
- For unavailable rows, apply `.disabled(true)` and no press handler; do not call `.focusable(true)` (or set disabled after focusable). Verify Rune excludes it from `focus_group`.
- On trigger `.on_key`: handle unmodified Enter/Space/Up/Down (and Alt+Down) only while `!s.language_open`, calling `s.open_language()`/`toggle_language()` and returning true; otherwise false so focus/typing is unaffected. Rune already opens on Space/Up/Down/Alt+Down through on_press; explicit Enter support is required by the spec.
- For Escape while open, the modal's dismissal handles it; confirm `app::on_key` does not close the window in tests (Rune consumes Escape at the modal).

- [x] **Step 4: Run tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

---

### Task 4: Preview scene and docs (`previews.rs`, docs)

**Files:** `crates/omn-settings/src/previews.rs`, `crates/omn-settings/src/main.rs` (docs), `README.md` (only if needed), plan/spec.

- [x] **Step 1: Add scene test (or extend previews coverage)**

Add `scene_bar_open`: sets `page = Page::Bar`, `language = "es"`, `language_open = true`; register `("settings-bar-open", scene_bar_open)`. Add a lightweight test in `view.rs` or `previews.rs` that the scene list contains `settings-bar-open` and renders a listbox.

- [x] **Step 2: Implement and run tests**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

Update `crates/omn-settings/src/main.rs` crate docs to mention the language dropdown instead of the selector list if wording is stale. Do not reformat `main.rs`.

---

### Task 5: Full verification and live relaunch

- [x] **Step 1: Workspace tests and clippy**

Run:
```sh
nix develop -c cargo test --workspace
nix develop -c cargo clippy --all-targets -p omn-settings
```
Expected: tests PASS; no new clippy warnings/errors in touched files (pre-existing workspace clippy errors in `omn-bar` network remain).

- [x] **Step 2: Build and render the open-dropdown scene**

Run:
```sh
nix develop -c cargo build -p omn-settings
nix develop -c ./target/debug/omn-settings --scene settings-bar-open --snap /tmp/opencode/omn-settings-bar-open.png --size 720x480
```
Inspect the capture for the trigger row, chevron, spacing, surface, border/shadow and disabled unavailable state if present.

- [x] **Step 3: Relaunch the live binary**

Under `nix develop -c`, stop the old `./target/debug/omn-settings` only (not bar/dock), launch the new one, confirm the new PID and that the window is running; use `omn-settings focus` if needed and capture the open dropdown on the live session (if a compositor session is available) without running compositor state-changing commands.

- [x] **Step 4: Leave changes uncommitted**

Do not commit or push unless asked. Summarize changed files, test results and any visual caveats.
