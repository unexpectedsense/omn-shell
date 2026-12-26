# Dock step 4: interaction

Design for step 4 of [`docs/dock-roadmap.md`](../docs/dock-roadmap.md). It fills the gaps the
roadmap leaves for this step and records the three decisions the owner took on 2026-12-15:
dynamic running apps are in scope, the `.desktop` `Exec` is parsed in the crate, and the popup is
its own overlay per display.

The roadmap is the authority for the AGS references, the join rule and the "Done when" list; this
note does not repeat them, it turns them into seams.

## Intent

The dock launches or focuses an app on a left click, lists its windows and its pin action on a
right click, and shows which entries have windows. It is still one `wlr-layer-shell` surface per
display, plus one menu surface per display that is hidden until asked for.

The AGS dock is the behaviour reference: `launchOrFocus` (`lib/dock-state.ts:184-211`), the
right-click menu (`widget/popup-menu.tsx:114-240`), the dynamic row (`lib/dock-state.ts:138-155`),
the dot flag (`lib/magnifier.ts:686`, read in source), the tooltip (`lib/magnifier.ts:701-705`,
`lib/config-logic.ts:344`) and its headroom (`widget/dock.tsx:123`, `:142-149`).

## Goals

- A single join function from a row entry to the windows of its app: the entry's `StartupWMClass`,
  its `.desktop` file stem and its id, compared case-insensitively against `Window::app_id`. It
  feeds the dot, the menu and the click.
- Left click, in this order: focus the first matching window; otherwise run the pin's `cmd` through
  `sh`; otherwise launch the `.desktop` `Exec` directly; if that fails, run the `Exec` through
  `sh`; with no `.desktop` at all, run the entry's id through `sh`. Never a second instance while
  one window runs.
- Right click: a menu over the item, one row per window with the focused one marked, a press
  focuses it, `Pin It`/`Unpin It`, and `Close` for every window of the app. It closes on Escape, on
  a press outside, when the dock hides, when its entry leaves the row, and after any action.
- A dot under every entry with at least one window, gated by `dots.show` (default `true`).
- A hover label above the hovered icon with the entry's name, gated by `tooltip.enabled` (default
  `true`), and the headroom it needs.
- Running apps that are not pinned appear after the pinned row, in first-appearance order, so
  `Pin It` has something to pin; the row and its surface grow and shrink with them.
- A pin toggle is the only file write on a press path, and it keeps the rest of `dock.jsonc`
  byte-identical.

## Non-goals

- Auto-hide and per-monitor selection (`docs/dock-roadmap.md`, "Not yet decided").
- Scrolling a menu with more windows than fit the display. The menu is as tall as its rows; a
  pathological list is a step 7 measurement.
- D-Bus activation, `StartupNotify`, `TryExec`, `OnlyShowIn` and `DBusActivatable`. The launcher
  runs `Exec`, as the roadmap says.
- A shared launcher crate. The launcher is inside `omn-dock` until the bar needs it.
- Other compositors (step 8) and the control socket (step 5).

## Constraints

- Runtime dependencies stay `rune`, `serde_json` and `zbus`; `std::process` is allowed.
- No `omn-bar` import, no compositor or process spawn on the UI thread during a frame, input or
  animation.
- Opening the row's menu, focusing and closing all go through `wm::Wm`; the launcher is a trait so
  tests never start a process.
- No personal data in fixtures: invented names, ids, titles and commands.
- The dock's captures are regenerated after this step's visual change (the tooltip headroom and the
  label); the bar's verifier and its captures are not touched.

## Approaches

**Running apps.** (A) A full dynamic row, owner choice. (B) Pinned entries only, pin deferred.
(C) Dynamic entries only when at least one pin exists. (A) wins: the goal names "pinned and
running apps", the menu's `Pin It` is unreachable without it, and the reload path already rebuilds
the row and resizes the surface. The cost is a changed contract: the dock now hides only when
there is neither a pin nor a window, not merely when `pinnedApps` is empty. The config comment, the
README and the render tests say so.

**Launching.** (A) Parse the `Exec` line in the crate, owner choice. (B) Delegate to
`gio launch`/`gtk-launch`. (C) Run everything through `sh`, as AGS does. (A) wins: it is the only
option whose parsing is testable in the suite and whose runtime footprint is `std` plus `sh` for
the `cmd` override and the last fallback. (B) adds a desktop binary we would not test; (C) sends
the spec's quoting and field codes through a shell that does not implement them.

**The menu's surface.** (A) Its own overlay per display, owner choice, positioned with
`OverlayPlacement::Rect` and closed by `ConfiguredOverlay::outside` (read in source:
`crates/rune/src/overlay/options.rs`, `crates/rune/src/overlay/handle.rs` at the pinned Rune rev;
the bar's control centre already does this). (B) Grow the dock's own surface while the menu is open.
(A) wins: the dock at rest never resizes, the outside catcher is Rune's and the menu gets its own
keyboard policy. (B) would resize on every open and still need an outside catcher.

**Writing a pin.** (A) Replace only the `pinnedApps` array in the file's text. (B) Rewrite the whole
documented file from `Config::render`. (A) wins: a pin must not erase the comments and the keys the
user wrote. (B) stays as the fallback for a file with no `pinnedApps` key. Either way the write is
a temporary file plus a rename in the same directory.

**Resolving a running app.** (A) A bounded cache keyed by app id, filled by one `.desktop` scan per
new id. (B) A full catalog of every `.desktop` at start-up. (A) wins: focus changes arrive often,
the pinned list is already resolved per file, and a full catalog is the kind of index step 7 may
want when it measures 30 apps.

## Design

### The row entry

`apps::Entry` grows the fields the four actions need and keeps one identity per row slot:

```rust
pub(crate) struct Entry {
    /// What the row and the menu name and compare: the pin id when pinned, the window's app id
    /// when running unpinned.
    pub(crate) id: String,
    pub(crate) name: String,
    /// `StartupWMClass` when the `.desktop` declares one.
    pub(crate) class: Option<String>,
    /// The `.desktop` path and its stem, when one resolved; the join uses the stem.
    pub(crate) desktop: Option<PathBuf>,
    pub(crate) stem: Option<String>,
    pub(crate) icon_name: Option<String>,
    /// The `.desktop` `Exec` line, if any. Parsed only when a launch is planned.
    pub(crate) exec: Option<String>,
    /// A pin's own `cmd`; it is a shell command by design, as in AGS.
    pub(crate) cmd: Option<String>,
    /// What `Pin It` writes: the stem (canonical) or the app id, plus a `cmd` only when no
    /// `.desktop` resolved.
    pub(crate) pin_id: String,
    pub(crate) pin_cmd: Option<String>,
    pub(crate) pinned: bool,
    pub(crate) icon: IconSource,
}
```

- `Entry::matches(&self, window) -> bool`: `normalise(window.app_id)` equals the normalised `class`,
  `stem` or `id`, whichever the entry has. One function, used by the dot, the menu and the click.
  `normalise` is the existing lowercase-and-drop-`.desktop` helper.
- `desktop::find` gains a third pass after the file stem and the `Name`: an entry whose
  `StartupWMClass` matches case-insensitively. That pass is what lets a running `localsend_app`
  find its own `.desktop`; it also lets a pin name a class.
- A pinned entry keeps the user's id in `id` (AGS's `LocalSend` case); `pin_id` is that same id and
  `pin_cmd` is its `cmd`.
- A running entry takes `id` and `name` from the window's app id and the `.desktop` `Name`; its
  `pin_id` is the `.desktop` stem when one resolved, else the app id; its `pin_cmd` is
  `Some(exec.or(app_id))` only when no `.desktop` resolved.

### The dynamic row

`apps::running` builds the entries after the pinned ones:

```rust
pub(crate) fn running(
    catalog: &mut Catalog,
    pinned: &[apps::Entry],
    windows: &[wm::Window],
    special: &BTreeMap<String, String>,
) -> Vec<apps::Entry>
```

- Walks the window list in order. A window that matches any pinned entry is skipped (the join, not
  an id comparison, so `LocalSend` is skipped too). A window whose normalised app id was already
  seen is skipped: one entry per app, as AGS's `stats`.
- Each new app id resolves quietly through the catalog: `.desktop` by the three-pass `find`, the
  icon by the same candidate order as `resolve` (`specialIcon` by id and class, the `Icon` key,
  then the id), and an entry with the fallback glyph when nothing resolves. A missing icon is not a
  warning here: the glyph is the notice, and a window event must not print.
- `Catalog` is a `HashMap<String, Option<Resolved>>` with a cap (64 app ids); a new id evicts the
  oldest or clears the map, whichever the builder finds simpler. It is owned by the runtime's row
  hub and never read on the UI thread.
- Order is the window list's order, which is niri's. AGS uses the insertion order of its stats
  object; both mean "as the windows came".

### The row hub

A new `runtime/row.rs` owns what the two producers change: the resolved pins, the current windows,
the catalog, the config-derived geometry, and one handle per display. It is behind a `Mutex`, and
both `set_pins(entries, config)` (watcher thread) and `set_windows(windows)` (stream thread)
compute under it and push to the docks, so the last writer always works from the latest of both:

```text
row = pinned ++ running(pinned, windows)
items = max(config.pinned.len(), row.len())   // the pins' width is known before their scan lands
geometry = config.geometry().with_items(items)
shown = !config.pinned.is_empty() || !windows.is_empty()
for each display:
    if geometry != its dock's geometry: resize(geometry.surface_w(), geometry.window_h())
    dock.update_if(|s| s.set_state(row, windows, geometry))
    if shown: show() else: hide()
    if the row changed: menu.close()
```

- `items` takes the wider of the file's pin count and the built row so the surface has the right
  width in the milliseconds between start-up and the first resolution, and no width jumps when the
  pins land. A row shorter than `items` (the same milliseconds) draws fewer icons, as start-up
  already does. `shown` uses the file's pins, so a pin list is visible from the first frame as it is
  today; it changes to the window set only when the file has no pins left.
- `set_state` is one push and one comparison: it replaces the row, the windows and the join cache,
  rebuilds the per-icon `Live`s when `items` moved, and commits only if something visible changed.
  At a new count it keeps the pointer and aims at it snapped, because the row changed under a
  pointer that will not move again by itself. The ambient expansion and the exit timings survive
  the rebuild, as they do across a reload.
- `Dock::reload`'s old rule ("the geometry comes from the pin count") no longer holds once a row can
  carry running apps: the reload path applies the per-key settings (timing, style, theme, `dots`,
  `tooltip`) in place and leaves the geometry and the `Live`s to `set_state`. A reload must not
  build a dock from `config.dock()`, or it would drop the running entries until the next window
  event.
- The show/hide rule replaces `visible(config)` with `!row.is_empty()`; `runtime::apply` delegates
  the resize, the exclusive zone and the show/hide to the hub. The zone still depends on the icon
  size only.
- The hub also keeps the menu handles: after a window delivery it updates each open menu's focused
  mark from the new list, and it closes a menu when its entry is no longer in the row.
- The pins list keeps a `pinnedApps` order; the dynamic part follows it. A pin toggle goes through
  the file and the watcher, so the row settles once: the press writes, the watcher wakes, resolves
  and calls `set_pins`. The row does not update twice.

### The pin toggle

`runtime/pins.rs` holds a `PinBoard { path: Option<PathBuf>, wake: Sender<()> }`, shared by every
menu on every display.

- `toggle(&self, pin: &Pin) -> io::Result<bool>` runs on the press: read `dock.jsonc`, parse it,
  remove every pin whose id equals `pin.id` case-insensitively or add `pin` at the end, write the
  new array over the old one in the text, write a sibling temporary file and rename it over the
  original. It returns whether the app is now pinned.
- Reading the file first is deliberate: it makes a toggle land on the list the user actually has,
  not on a two-second-old copy, so a hand edit and a press cannot silently drop each other. The
  read is part of the one file operation this step allows on a press path; a failed read or write
  changes nothing and prints one warning.
- A file without a `pinnedApps` key falls back to a whole `Config::render` with the new list; a file
  that does not parse is never overwritten.
- The text edit is a small scanner over the JSONC: it skips strings (with escapes) and both comment
  forms, finds the `"pinnedApps"` key, matches the array's brackets, and replaces the brackets and
  their bodies. Everything before and after is copied untouched. `pins::replace_pins(text, pins)`
  is a pure function with its own tests; the temporary file and rename live beside it.
- After a successful toggle it sends `()` on the wake channel. The watcher replaces its
  `sleep(2 s)` with `recv_timeout(2 s)`, so the same loop that follows the file now also wakes for
  a press, reads the new stamp, resolves and applies. The stamp check stays, so a press and an edit
  are the same path from then on.
- The menu closes itself after the toggle; it does not wait for the row.

### Launching

`apps/launch.rs` is the seam:

```rust
pub(crate) enum Action {
    /// Hand the window to the compositor and close the menu.
    Focus(String),
    /// Run this argv; on a spawn error, run the fallback through `sh`.
    Run { argv: Vec<String>, fallback: String },
    /// Run this command through `sh -c`, for a pin's `cmd` and the last fallback.
    Shell(String),
    /// Nothing to do: no windows, no command, no id.
    Nothing,
}

pub(crate) trait Launcher: Send + Sync {
    /// Queue the work on a thread; true means it was queued, never that the app started.
    fn submit(&self, job: Job) -> bool;
}
```

- `action(entry, windows) -> Action` is the whole order and is pure: first `Focus` on the first
  window that matches, then the pin's `Shell(cmd)`, then `Run` with the parsed `Exec` and the raw
  `Exec` as its fallback, then `Shell(entry.id)`.
- `exec_argv(exec, desktop) -> Result<Vec<String>, ()>` follows the Desktop Entry specification
  (read 2026-12-15, `specifications.freedesktop.org/desktop-entry-spec/latest/exec-variables.html`):
  the general string escapes first (`\\`, `\s`, `\n`, `\t`, `\r`), then space-separated arguments
  with double quotes and the quoted escapes (`\"`, `` \` ``, `\$`, `\\`), then field codes:
  - `%f`, `%F`, `%u`, `%U` are removed, because the dock opens no file or URL;
  - `%i` expands to `--icon` and the `Icon` value, or to nothing without one;
  - `%c` is the entry's `Name`; `%k` is the `.desktop` path;
  - `%d`, `%D`, `%n`, `%N`, `%v`, `%m` are deprecated and removed;
  - `%%` is a literal `%`; any other code is invalid and rejects the `Exec`, which sends the launch
    to the `Exec` shell fallback.
- `Spawn` implements `Launcher` with one short-lived thread per job: `Command::new(argv[0])` with
  the rest of the argv, `current_dir(home)` when one is known, and null stdin/stdout/stderr. The
  thread waits for the child so a launcher that does not fork is reaped; the app keeps running if
  the dock exits. A direct spawn that fails runs that job's fallback through `sh -c` with the same
  cwd. A `Shell` job always uses `sh -c`. `Fake` records the jobs and starts nothing.

Any distro with a POSIX `sh` can run every path: the direct case is `std::process` and `$PATH`, the
`cmd` case is the shell string the user wrote, and nothing calls `gio`, `gtk-launch`, `xdg-open`,
systemd or a Nix-specific command. `Exec` paths are usually absolute (on NixOS they are store
paths); names are looked up in `PATH`. The `.desktop` directories keep coming from `XDG_DATA_DIRS`
(step 2), so Arch, Debian, Fedora and NixOS all use the same code. `DBusActivatable=true` apps are
launched through `Exec` instead of D-Bus: **to confirm** in the step 9 parity gate.

### Left click

`Dock` gains `activate()`: find the slot at the last pointer x, clone the entry and its matching
windows, compute `action`, and perform it through the `wm` handle and the launcher. The view's
background press calls it instead of recording `pressed`; `Dock::last_action` keeps the computed
action for the tests. A press on the pill's padding, outside every slot, does nothing. The plan is
computed on the press path but neither the focus nor the spawn happens there: `wm::focus` and
`Launcher::submit` both queue work.

### The menu

`dock/menu.rs` owns one overlay per display:

- `OverlaySpec::new("omn-dock-menu", (MENU_W, card_h + TAIL_H), menu_view)` with
  `OverlayInput::All`, `KeyPolicy::OnDemand`, `ExclusiveZone::Ignore`,
  `WaylandLayer::Overlay`, `display: target(display)`, `prewarm: true`, and
  `.outside(namespace, outside_press)` where the namespace is `omn-dock-menu-<display name>` (the
  same unique-per-display shape the bar uses). Created hidden at the one-row height; an open
  resizes it to the card it is about to show before placing and showing it.
- `MENU_W = 190.0` (surface points; AGS asks its GTK card for 200 px, a border-box request
  that includes 12 px padding and a 1 px border a side, so its rows get 174 px; the owner measured
  the AGS bubble's body at 180..=190 px, so this card stays at the top of that range),
  `MENU_PAD_X = 16.0`, `MENU_PAD_Y = 10.0`, `MENU_INSET_X = 6.0`, `MENU_ROW_H = 20.0`,
  `MENU_TITLE_H = 29.875`, `MENU_TITLE_GAP = 5.0`, `MENU_ACTION_GAP = 5.0`,
  `MENU_ACTION_PAD = 5.0`, `MENU_TAIL_H = 10.0`, `MENU_GAP = 6.0`,
  `MENU_TIP_GAP = 10.0`. The card is `pad_y + title + separator + title gap + rows
  + action gap + separator + action pad + actions + pad_y`, where `rows` is one `No windows` row
  or one row per window and `actions` is `Pin It`/`Unpin It` plus `Close` only when windows
  exist; the two hairlines are the same `theme::divider` line — the theme's text colour at 34 %
  alpha — one under the title and one above the actions. The internal paddings start from AGS's
  card `padding: 8px 12px`, 4 px inside the title and rows, title `padding: 6px 0` with a 4 px
  margin below, actions `margin-top` 4 px and `padding-top` 4 px, and the `No windows` row 6 px
  above the actions (AGS's `.dock-popup-empty { margin-bottom: 6px }`; ours drops that extra gap
  because the owner read the empty row's air as lopsided, so it uses the same 5 pt as a window
  row), then open horizontally to 16/6 and tighten vertically to 10, title padding
  7 above / 6 below (a point tighter to the first divider), gaps 5 and the 20 pt rows after the
  owner asked for more horizontal air but a tighter vertical rhythm; on the 190 pt card the rows
  get 158 pt and their labels 146 pt.
- `menu::placement(item_left, item_width, item_top, display) -> (Rect, arrow_x)` is pure. `x` puts
  the card's left edge on the icon's drawn left edge, as AGS's `popupAlign` does
  (`lib/popup-layout.ts`, read in source); when that would run past the right display edge the card
  flips, its right edge on the icon's right edge, and either way it is clamped `MENU_GAP` inside
  both edges. `item_top` is the drawn top of the icon at its magnified peak — `Dock::menu_anchor`
  reads it from the settled pose — and `y` puts the tail's tip `MENU_TIP_GAP` above it, so the card
  clears the zoomed square rather than hugging a rest-height one. AGS's own tip sits about 1.3 px
  over the item (`widget/popup-menu.tsx:142-143`, read in source); this dock reads 6 as sitting on
  the icon and uses 10. `arrow_x` is the icon's centre inside the card (AGS computes the same
  `itemCenter - marginLeft`), clamped so the tail never folds flat against a corner — a clamp that
  only a display narrower than the card can reach.
- The card freezes the dock: `Dock::menu_open` makes `move_pointer`/`rest` store the input in
  `deferred` instead of aiming, so the row keeps the pose the card was placed over while the
  pointer travels up to it, and the hover label is not drawn under the card. Every close — a row,
  `Pin It`/`Close`, Escape, an outside press, the hub's own — reaches the dock through the handle
  the runtime hands `Menu::set_dock`, and `Dock::resume` applies the held input: a move re-aims
  there, a leave rests the row, and with nothing held (Escape with the pointer still on the icon)
  the pose stays. AGS does the same with `magnifier.setFrozen(true, false)` and its
  `pendingMouse` (`lib/magnifier.ts:777-791`, `widget/dock.tsx:823-833`, read in source).
- The view draws the card in the dock's theme (`theme::pill`/`border`/`label`, radius
  `PILL_RADIUS_RATIO * icon` or a fixed 5, whichever the builder keeps), the title upper-cased
  and set in Inter 13.5 pt / 900 just under the AGS card, the rows and the actions. The focused row is
  bold and accent-tinted, the others plain; the `No windows` row is 10 pt in the muted theme ink
  (60 % of the text colour), and long names and titles are truncated with `…` at the measured
  width. Every row is a control with a label, so the accessibility tree names it. Under the
  pointer, an actionable row (a window, `Pin It`/`Unpin It` or `Close`) paints `theme::hover` —
  the divider's theme text colour at 16 % alpha, more faded than its 34 % — across the row's
  full width, so the wash has the same width as the card's two dividers; `No windows` stays
  unlit.
- The bubble is one shape, not a card plus a tail widget: `Bubble` (`dock/bubble.rs`, shared with
  the hover label) builds a single closed ring in the surface's points — the rounded rectangle with
  the point folded into its bottom edge,
  inset half a point so the 1 pt stroke lands on the box's edge instead of being cut by it — and
  the view paints that one ring with one `fill_path` and one `stroke_path` (1 pt, `LineCap::Round`,
  so the corners and the tip read round). One fill means the card and the point share a colour with
  no seam; one stroke means there is no line across the tail's base, because the ring simply
  detours around the point instead of meeting an edge there. AGS hangs an SVG arrow under the card
  with a negative margin for the same look; a single path is what this dock draws. The content is
  a separate box the size of the card, padded `MENU_PAD`, so no row enters the tail's strip.
- Opening: the right press finds the slot, clones the entry and the windows that match it, calls
  `Menu::open(entry, windows, arrow_x, placement)`, then `set_placement`, `update`, `show`,
  `request_keys` and `set_outside` with one hole over the card (plus the tail's width), so the card
  stays clickable and the catcher closes it anywhere else. The press recomputes the placement from
  the settled pose at the pointer, not from the frame mid-animation, so the card's edges agree with
  the icon it names once the row comes to rest.
- The menu is a snapshot, like AGS's: a focus change updates the mark for ids it already lists; a
  new or closed window does not change its height. A dynamic entry that leaves the row, a row
  change, a config reload, a dock hide or Escape closes it, as do every row action and the outside
  catcher. The state keeps the entry, its `pinned` flag, the windows, the arrow x, the placement and
  its own handle.
- Actions: a window row calls `wm.focus(id)` and closes; `Close` calls `wm.close(id)` for every
  window in the snapshot and closes; `Pin It`/`Unpin It` calls `PinBoard::toggle` with
  `{ id: pin_id, cmd: pin_cmd }` and closes. Failures print one warning; the menu still closes.
- A second right click on the same icon lands on the outside catcher and closes the menu, because
  the icon is not a hole in the catcher. That is the AGS scrim's behaviour without a full-screen
  surface of our own.

### Dots and the hover label

- `Dock` gains `dots: bool`, `tooltip: bool`, `display_w: f32` and a per-entry join cache
  (`Vec<Vec<usize>>` into `windows`), rebuilt whenever the row or the windows change. `set_row`,
  `set_windows` and the row hub keep it current.
- `Geometry` gains a tooltip allowance: `headroom = peak + rise_max - (icon + pad_top) + tooltip`,
  where `tooltip` is `TOOLTIP_HEADROOM` (`36.0`: AGS's 34 pt from `widget/dock.tsx:123`, read in
  source, plus the 2 pt the larger tail below needs to keep the bubble a point below the surface
  top) when the key is on and `0` otherwise. Nothing else in the geometry changes: the pill and
  the icons keep their absolute distance from the bottom edge, so enabling the label only grows
  the surface upward.
- The label draws above the tallest drawn icon at a fixed y, as AGS does (`tooltipTipFromBottom`,
  `widget/dock.tsx:149-151`, read in source): the tip of its tail sits at `pad_bottom + peak +
  rise_max + TOOLTIP_TIP_GAP` from the surface bottom, with `TOOLTIP_TIP_GAP = 4.0`. The box is
  the 24 pt bubble plus the tail's 9 pt less the 2 it tucks into the bubble (`TOOLTIP_BOX_H =
  31.0`), and it does not follow a single icon's rise. The bubble centres on the icon's rest
  centre and is not clamped as a whole row: sliding the row back inside the surface would put the
  tail off the icon it names. Its width is capped at `min(0.6 * surface, 2 * min(centre, surface
  - centre))` instead, so a name near either end truncates before the box reaches the edge and the
  tail keeps its centre. AGS clamps nothing because its window spans the monitor
  (`lib/tooltip-layout.ts`, `tooltipLeft = round(centerX - width / 2)`, read in source); ours is
  only the row.
- The bubble is a child of one ink-free anchor per entry, and that anchor rides the icon's own
  `slides` value with the same spring and the same pixel snap as the icon. A label that carried a
  binding of its own started from the previous entry's position and sprang across the row when the
  hover crossed icons; AGS keeps one label and moves it to the tick's `states[focus].x`
  (`lib/magnifier.ts:705-714`, read in source), so it lands on the new icon and then tracks it.
  Style: radius 3 pt (AGS `--omn-tooltip-radius: 3px`), an 11 pt horizontal padding and a 24 pt
  bubble (about four and a half points above and below the 15 pt line: the owner read the
  reference's tight 8 px hug as cramped, then 13 pt a side as excessive), a 1 pt `theme::border`
  outline, the panel fill, 12 pt text and a `theme::shadow()` drop shadow of `0 4px 28px rgba(0, 0, 0, 0.45)`
  (AGS `--omn-glass-shadow`; the scss was read in source). The tail's reference was measured from
  AGS's `assets/tooltip-arrow.svg`: its 50x27 viewBox measures a triangle 48 units across that
  peaks at 26.4 units, drawn at `pixelSize 12` (`lib/magnifier.ts:393`, read in source) so 11.52
  wide and 6.34 tall, tucked 3.5 px into the bubble (`margin-top: -3px` plus
  `translateY(-0.5px)`), which shows about 5.7 pt across and 2.8 pt deep. Ours keeps that slope at
  just over the reference — 16 x 9 pt, tucked 2 pt into the bubble's edge, which hangs the visible
  tail lower — for a 7 pt exposed depth. The label is one silhouette, the same way the menu's
  card is: the shared `Bubble` (`dock/bubble.rs`) folds the point into the card's bottom edge as
  one closed ring, inset half a point so the 1 pt stroke lands on the box's edge, and one
  `fill_path` plus one `stroke_path` paint it. The visible base is therefore the width the
  triangle already has where the card's bottom edge cuts it — `16 * 7 / 9 ≈ 12.44` pt — with the
  triangle's own slope and the same 7 pt of exposed depth, and there is no line across the
  point's base and no second fill to double the translucency at the join. The card's box stays
  `TOOLTIP_H` (24 pt) high, so the shadow is still cast from the card and not from the point;
  the box keeps a hairline fill
  (`SHADOW_HOLE_ALPHA`) because Rune punches an outer shadow's interior hole from the box's own
  fill, and the silhouette's fill now arrives as a shape. The label shows only
  while the pointer is inside and over a slot, and only when `tooltip` is on; the entry's name is
  the `.desktop` `Name`, else the id. AGS toggles the label's `visible` each tick with no CSS
  transition on `.dock-tooltip` or its bubble (`scss/dock.scss:95-115`,
  `lib/magnifier.ts:701-703`, read in source), so the label cuts in and out instead of fading;
  ours disables Rune's default presence fade (`Transition::none` and `MotionIntent::CUT` on the
  row, bubble and name) to match, while the anchors still ride the icon slide.
- The dot draws in the indicator strip under the icon: one 3 pt circle, for an entry with at least
  one matching window, when `dots` is on. The strip is 6 pt deep in AGS's running order — 2 pt from
  the pill's bottom to the dot, the 3 pt dot, 1 pt of air up to the icon's base (`ICON_BOTTOM_PAD`
  with `DOT_BASE_GAP = 2` and `DOT_ICON_GAP = 1`, `lib/magnifier.ts:71-77`; that file's header
  comment has the two gaps the other way round, and the code is what draws) — so the dot hugs its
  icon instead of sitting at the pill's edge. The dot rides the icon's own slide: its x is the
  same bound offset the slot animates, with the same pixel snap, so no frame can show the two
  apart; the hover label's anchor rides that same `slides` value. AGS moves both from one state value each tick (`lib/magnifier.ts:695-700`) for the same
  reason; a dot bound to the settled pose landed at once while the icon was still travelling.
  The dot neither rises nor scales, and its y is a constant of the strip. No count, no urgency
  mark: the focused app is only marked in the menu.
- Both keys are live. `tooltip` changes the geometry, so `reload`'s geometry branch rebuilds the
  row, resizes the surface and rests the row, exactly as an icon-size change does today; `dots`
  only changes the view.

### Configuration

`dock.jsonc` grows the two sections the roadmap's table already assigns to step 4:

```jsonc
// One dot under an entry that has a window.
"dots": { "show": true },

// The app name above the icon while the pointer rests on it. It reserves headroom above the row.
"tooltip": { "enabled": true }
```

The parser warns once per bad value and keeps the default; the renderer and the README's key list
include both. `pinnedApps`'s comment loses "reserved for a later step" and says that a press writes
the list. The `app` key stays out: AGS has no such key and the launch comes from the `.desktop`.

### Threading and file rules

- The press computes an `Action` and calls two queueing seams; it never waits on a child, the
  compositor or the file system beyond the pin toggle's one read and one atomic write.
- The watcher resolves pins off the UI thread and hands them to the row hub; the hub computes the
  dynamic row and pushes `update_if` per dock. A window event does the same, so a new app costs a
  `.desktop` scan (on the stream thread) and one row rebuild, never a frame loop.
- A menu is a snapshot and never reads a file. The dock's view, the input handlers and the menu's
  view read only state.
- No new timer: the tooltip appears on the hover change, the menu on the press, and the row on the
  events.

## Testing

- Pure:
  - the join: class, stem, id, case, a `localsend_app` window under a `LocalSend` pin, no match for
    an unrelated class;
  - `desktop::find`'s class pass and its order after stem and `Name`;
  - `exec_argv`: spaces, quotes, `%%`, `%f`/`%U` removal, `%i` with and without an `Icon`, `%c`,
    `%k`, a deprecated code, an unknown code, a literal backslash;
  - `action`: focus beats everything, `cmd` beats `Exec`, `Exec` beats the id, no entry data means
    `Nothing`;
  - `pins::replace_pins`: the array-only replacement, comments before and after, a string that
    contains the key, no key (the render fallback), a broken file (no write);
  - `menu::placement`: the left edge on the icon's, the flip at the right edge, the clamp at both
    edges, the tail's tip `MENU_TIP_GAP` over the magnified icon, the arrow on the icon's centre
    and inside the card; the card height for zero, one and three windows; the bubble as one ring
    (one fill and one stroke over the same contour, inset half a point, rounded corners, the tip
    on the surface's bottom edge and no point across its base); the dock's freeze, its held move
    and leave, and the resume that applies them;
  - `Dock::activate` with a `Fake` wm and a `Fake` launcher records the focus/argv/shell decision;
    a right press outside every slot opens nothing.
- The row: the pins' count sets the width before their resolution lands; a dynamic row widens the
  surface and a shrinking row narrows it; the dock stays shown for the last pin when a running app
  replaces it, hides when the last pin has no window, and shows for a window when the file has no
  pins; a reload keeps the running entries instead of rebuilding from the pin count.
- Headless rendering (`dock/tests.rs`, `dock/previews.rs`):
  - a row with invented windows shows a dot per entry with windows and none without, and
    `dots.show = false` removes them;
  - the hovered icon shows its label with `tooltip.enabled = true`, the label sits above the peak
    icon, and `false` removes it;
  - the hover label stays welded to its icon through a spread, frame by frame: the bubble's
    centre and tail's centre stay on the icon's presented centre while the focus crosses to a
    neighbour, and the tail hangs under the bubble;
  - the existing names and ordering of the dock's tree are unchanged when both are off;
  - the menu's view renders in its own `Runtime`: the title, one row per window, the focused row
    bold, `No windows`, the two actions, `Close` only with windows, and the tail; pressing a row
    (driven through the state's handler) records the focus/close/pin request with fakes.
- Config: both keys parse, warn and default; the reload applies `dots` live and `tooltip` through
  the geometry branch; the written default file contains both sections.
- Pins: a toggle on a scratch `OMN_DOCK_CONFIG` survives a re-read, keeps every comment and the
  other keys, removes a duplicate id case-insensitively, adds to the end, and leaves a read-only
  directory untouched.
- Not in the suite: a live launch or focus. The live check is the only place a real app starts.
- Live check (needs owner approval): on niri, a left click on a running app focuses it and one on a
  closed app launches it; the right click lists its windows and focuses one; `Close` closes them;
  `Pin It` adds the app and survives a restart; a `LocalSend`-style pin dots and focuses; the
  tooltip reads; Escape and an outside press close the menu; four idle seconds print nothing. A
  temporary trace may print the delivered row, removed before the commit.

## Documentation and captures

- `README.md`: the dock's paragraph gains the four clicks, the dot, the label and the pin write; the
  config key list gains `dots.show` and `tooltip.enabled`.
- `AGENTS.md`: the dock's file list gains `apps/launch.rs`, `apps/running.rs`, `dock/menu.rs`,
  `runtime/row.rs` and `runtime/pins.rs`.
- `docs/dock-roadmap.md`: step 4's box is ticked by the closing commit, with the evidence marks the
  check produces; the "Current state" and the config inventory stay honest about the changed
  empty-row rule.
- Captures: the tooltip leaves 36 pt of headroom and the focused captures show the label, so every
  dock scene's surface is taller. The scene doc comment and `scripts/verify-dock-snapshots.sh`'s
  `--size` values follow the new geometry, and the captures and `SHA256SUMS` are regenerated with
  `UPDATE=1 scripts/verify-dock-snapshots.sh`. A menu capture is not possible through `--scene`,
  which runs only the dock's state type; the menu is covered by its own render test and the live
  check, and step 7's tuning is where a committed menu capture would belong. The bar's verifier and
  captures stay byte-identical.

## What's left to the builder

- The exact popup row heights, fonts and truncation; step 7 re-measures them. The card's radius
  follows the pill's ratio or a fixed 5.
- The catalog's eviction policy and its cap (64 app ids is the design's order of magnitude).
- Whether `Dock::set_row` re-aims at the pointer or rests; the design snaps to the pointer because a
  row change under a still pointer would otherwise leave the row flat.
- The exact warning wording for a failed launch, a failed close/focus and a failed pin write.
- Whether the tooltip needs a delay; AGS shows it on hover, and the first live check decides.
