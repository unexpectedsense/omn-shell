# Language combobox in the settings window

## Intent

`omn-settings` shows the bar's language choice as a flat radio list inside the `Bar` page. Every
discovered catalog adds a 30-point row to the page, so a machine with many catalogs grows the
list downward inside a fixed-height window. Replace the radio list with a Rune-drawn dropdown
combobox in the same window: the page keeps one trigger row showing the current language, and
the full catalog list opens anchored below it, capped in height and vertically scrollable.

The save contract does not change. Choosing a valid option still updates the displayed value and
queues the existing `JobKind::Language` save worker job; opening, closing or dismissing the list
never rewrites the value.

## Goals

- The `Bar` page shows one `Language` combobox trigger row with the current language label and
  a chevron, in the same tile that held the radio list.
- Opening shows every choice in order: `Automatic` first, then each catalog, and, when the saved
  code names no catalog, a final disabled `<code> (unavailable)` row (for example
  `fr (unavailable)`).
- The open listbox is anchored below the trigger, has a fixed maximum height of about 180 pt and
  scrolls vertically when there are more rows than fit.
- The list is painted above the window content, closes on choose, outside press or Escape, and a
  press on the trigger toggles it.
- Keyboard and assistive-technology semantics match a custom select: trigger role `combobox`,
  accessible name `Language`, popup/listbox relationship, expanded state, value and focusable;
  list role `listbox`; each choice role `option` with selected position and focused highlight.
- The unavailable row is visible, dimmed, marked `Unavailable` and disabled so it cannot be
  focused or chosen. The current unknown value still shows as the trigger's value.
- No change to the bar, dock, worker, socket, palette loading or bar snapshots.

## Non-goals

- No search/filter field in the list, no multi-select and no typeahead beyond Rune's listbox
  defaults.
- No changes to catalog discovery, language codes, locale resolution or switch words.
- No new dependency on `rune-kit`; `omn-settings` keeps only `omn-config`, `omn-theme`, `rune`
  and `serde_json`.
- No edits to `omn-bar` snapshots; the dock snapshots and verifier stay untouched.

## Interaction

- **Trigger**: a full-width 30 pt row with the current label on the left and a chevron at the
  right. Press, Enter, Space, Up, Down or Alt+Down open the list when closed; pressing the
  trigger again or pressing outside closes it.
- **Listbox**: mounted at the window root in a full-window transparent scrim layer and an
  anchored surface (`Side::Bottom`, `Align::Start`, small gap), width matched to the trigger tile
  and `.max_h(180.0)`, `.min_h(0.0)`, `.shrink()`, with a scroll viewport (`ScrollSpec`,
  edge fade, scroll margin) around the rows column. Rows are 28 pt with 2 pt spacing and 4 pt
  padding.
- **Options**: rows are focusable and highlight on keyboard focus (`focus_highlight`) and hover;
  the current option is marked with the existing radio/check indicator at the end and
  `.focus_selected(true)`, `.position_in_set(index, count)`. Available rows choose on press,
  Enter or Space: the handler closes the list and calls `choose_language(code)`. The unavailable
  row has `.disabled(true)`, muted text, an `Unavailable` note and no press handler, so it is
  skipped by navigation and cannot be chosen.
- **Focus and dismissal**: while open the listbox holds keyboard focus, the modal surface makes
  the background inert, Up/Down/Home/End move among enabled options with wraparound (Rune's
  `focus_group` for `listbox`), Tab remains inside it, Escape and presses on the scrim close it
  and return focus to the trigger. The window's `on_key(Escape)` must not run while the listbox
  is open; once closed, Escape closes the window as before.
- **State**: `App` gains `language_open: bool`, defaulting to `false`. Open/close/toggle only
  mutate that flag; choosing closes the list and reuses `choose_language`, which still accepts
  only `"auto"` or a discovered catalog code. Switching pages closes the list.
- **Accessibility**: trigger role `combobox`, `.label("Language")`, `.has_popup(HasPopup::Listbox)`,
  `.controls("language-listbox")`, `.expanded(open)`, `.a11y_value(current_label)`, focusable
  with a focus ring. Listbox role `listbox`, `.label("Language")`, `.focus_group()`,
  `.focus_return("language-trigger")`. Options role `option`, label text, `.position_in_set`.

## Visual

The trigger is the input surface itself: a full-width 42 pt row with `TILE_RADIUS` corners, the
tile fill and border when closed, and the hover wash. While open it becomes the top of one
continuous surface with the dropdown: both use `menu_fill` and `menu_border`, switch at once (no
fill crossfade), and meet flush with no gap. The trigger keeps its rounded top corners and drops
its bottom border and bottom corners; the listbox has square top corners, no top border, rounded
bottom corners with a 1 pt border, and no separate drop shadow. The dropdown therefore reads as
the expanded input rather than an overlaid card. The chevron is a Rune-drawn Lucide
`chevron-down`/`chevron-up` glyph in `icons.rs`. The selected indicator and the `Unavailable`
hint keep the existing colours and icon functions. Add a headless preview scene
(`settings-bar-open`) so the open dropdown can be captured.

## Tests and verification

- Unit tests in `app.rs` cover the default closed state, toggling/closing without rewriting the
  value, choosing closing the list, page switches closing it, and disabled unknown codes.
- Render tests in `view.rs` cover trigger role/name/popup/controls/value/expanded; closed list
  absent; open listbox role/options/positions/selected option; choosing `es` through the open
  list closes and sets `language = "es"`; unavailable `fr (unavailable)` is present, selected,
  `Unavailable`-marked and disabled, not focusable/choosable; Escape and outside press close and
  return focus to the trigger without closing the window; keyboard Down/Up/Enter/Space move,
  choose and close; a list with many catalogs stays at or under the 180 pt cap and scrolls.
- Run `cargo test --workspace`, `cargo clippy --all-targets -p omn-settings`, build
  `omn-settings`, relaunch the live binary under `nix develop -c` with PID verification and
  inspect a screenshot of the open dropdown.
- Leave changes in the working tree; do not commit or push unless asked.
