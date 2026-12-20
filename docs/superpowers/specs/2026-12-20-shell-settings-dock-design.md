# Shell settings, monitor selection, dock visibility and separator

## Intent

`omn-shell` has two components with hand-edited JSONC files, no shared place to change the
preferences a person touches most, no way to limit either component to some monitors, no control
socket for the dock, and no stable way to reach settings from the dock itself. This work adds a
single settings window, `omn-settings`, and the pieces it needs in the bar and the dock:

- one shared settings window with a `Bar` and a `Dock` page;
- a monitor selection shared by the bar and the dock (`all` or a chosen list of connectors);
- manual visibility and auto-hide for the dock, with a control socket like the bar's;
- a dock separator that is always drawn between pinned and unpinned apps, with a configurable
  message (default `OMN`) to its right when no unpinned app is open;
- opening `omn-settings` from the separator (click or Ctrl+click) and from the command line.

The visual target for the settings window is the macOS Control Center reference the owner shared:
translucent glass panels with blur, grouped rounded tiles, a restrained light/slate palette, dark
or light according to the system, clean typography, and corner radii a little tighter than normal.
The dock keeps its own look; its pill already uses tight radii and its glass/blur path stays as it
is.

## Goals

- A person can open `omn-settings`, see the current monitor selection, and change it without
  editing a file; both the running bar and the running dock follow the change.
- A person can switch the bar's `thick_borders` and `language` from the settings window, and both
  the bar and its control centre reflect the change.
- `omn-dock show`, `hide`, `toggle` and `status` work from a key binding or a script, with manual
  visibility kept separate from auto-hide.
- The dock has an always-drawn separator between pinned apps and unpinned running apps; with no
  unpinned app running, the right side shows the configured message instead.
- Pressing the separator, or Ctrl+pressing it, launches `omn-settings`. The message's plain left
  press is reserved for a future `About OMN` popup and does nothing in this cut.
- Settings edits preserve every JSONC comment, key order and unrelated key in the files they touch.

## Non-goals

- No `About OMN` popup yet. The left-press target on the message is noted for later; it stays inert
  now (no hidden stub popup).
- No cookies or cookie features.
- The settings window does not edit colours, battery, network, sound, items, dock appearance,
  auto-hide or the separator message. `Bar` covers only `thick_borders` and `language`;
  `Dock` covers only `Monitors` in this cut.
- No editing of monitor selection from the bar's control centre.
- No hot-plug of displays while a bar, dock or settings window is already running; see
  [Monitors in the bar and the dock](#monitors-in-the-bar-and-the-dock).
- No cross-process file locking. Concurrent edits follow the existing best-effort model: a writer
  reads the current file and atomically rewrites it; the last write wins.
- No changes to `omn-bar`'s snapshots. Dock snapshots change where the dock visual changes.

## Anti-goals

- The dock must never import from `omn-bar`, and the bar must never depend on the dock. Shared
  code lives in workspace crates.
- No file read, write or stat on a UI frame, animation frame or input press. The settings window's
  press only updates the displayed value and queues one job; a save worker performs the read,
  preflight and atomic write off the UI thread. The bar's own control-card saves keep the existing
  accepted exception (one small read-modify-atomic-write on the press that changes the setting).
  Reads and reloads happen at start-up or on watcher/save-worker threads.
- No sleeping thread driving UI timers; auto-hide and its delay run on the Rune runtime clock.
- A bad config value must warn once on stderr and keep the default; an out-of-range value clamps.
  A missing file is not an error.
- No silent loss of user comments or keys when the settings window or the bar's own controls save.

## Constraints and existing rules

- Rust 2024, Rune pinned in the workspace manifest. Do not edit Rune's checkout.
- `run_windows_with` gives every process, including `omn-settings`, the current `displays` list:
  `Display { id, name, position, size, scale, primary }`. There is no need to ask niri for the
  picker's display list.
- Rune supports ordinary toplevel windows: `WindowSpec`, `WindowOptions { transparent, borderless,
  ... }`, `float_on_open()`, centered placement, `.window_drag()`, `WindowBackdrop::Blur` and
  `El::system_material`. The bar and dock stay windowless layer-shell apps.
- The bar's layer rule and allowlist stay enforced by `crates/omn-bar/tests/architecture.rs`; the
  dock's coarse rule stays in `crates/omn-dock/tests/layers.rs`. New crates get the same rule:
  shared crates may not name `omn-bar`, `omn-dock` or `omn-settings`.
- Existing component test rules apply: no real `niri msg`/`mmsg`/`hyprctl` calls, no state-changing
  system commands in tests; compositor calls stay behind traits and fakes.
- Existing dock config contract: JSONC accepted with comments and trailing commas, documented
  defaults written on first run, first-run file and watcher semantics unchanged, anchor/sweep
  remain start-up keys.
- Existing JSONC reader stays in `omn-theme::jsonc`. New surgical editing and monitor selection go
  into a new shared crate, `crates/omn-config`, so bar, dock and settings use the same rules.
- A new motion change in the dock ships a motion gate test cell (see [Tests](#tests)).

## Shared pieces: `omn-config`

Add one workspace crate, `crates/omn-config`, with no component imports and these pure pieces:

### 1. JSONC surgical editor

A byte scanner generalised from `crates/omn-dock/src/apps/pins.rs` (`replace_pins`), using the
same four states (`Normal`, `String`, `LineComment`, `BlockComment`). It replaces only the value
span of an existing leaf key, or inserts the key into its parent object when missing, leaving
every byte outside the edited span untouched. It supports dotted paths (`monitors.mode`,
`monitors.selected`, `thick_borders`, `language`, `separator.label`), nested objects, trailing
commas, and keys spelled inside strings/comments do not count. Missing parent objects are created
with concise canonical JSON (no comments) and logged as a normal edit.

The scanner is pure: no file, clock or environment. Unit tests cover comments, strings, trailing
commas, nested paths, missing keys, missing parent objects, unchanged surrounding bytes, and
malformed input (returns `None`, caller keeps the old file and reports an error).

File save helpers (shared by the callers):
- create the parent directory when missing;
- write a sibling temporary file in the same directory, then rename it over the target;
- when the target file does not exist and the caller is creating defaults, write the
  component's full documented default text first and then apply the edit; never recreate a
  deliberately removed file on a watcher reload.

Canonical documented default texts for bar `settings.jsonc` and dock `dock.jsonc` live in
`omn-config::defaults` (moved/extracted from the components' current default writers). The
components' first-run writers and the settings window use the same text; a test asserts each
component's fresh-run default equals the shared template byte-for-byte. Using settings before a
component has ever run therefore creates that component's full documented default file with the
edited key applied, not a minimal object.

The bar's `theme::settings::Borders::flip` and `Language::set` switch from rewriting the whole
file with `file_text` to this editor, so they also preserve comments and unknown keys.
`replace_pins` may later delegate to the same scanner; its observable behaviour and tests must not
change.

### 2. Monitor selection value

One shared value type and its parse/match rules:

```jsonc
"monitors": {
  "mode": "all",          // "all" | "selected"
  "selected": []          // display connector names, e.g. ["DP-1", "HDMI-A-1"]
}
```

- Default: `mode: "all"`, `selected: []`.
- `mode` must be the exact string `all` or `selected`; anything else warns and keeps the default.
- `selected` must be an array of strings; non-strings inside warn and are skipped, a non-array
  warns and keeps the default (`[]`). Duplicates are de-duplicated preserving first occurrence.
  Names are trimmed of surrounding whitespace; empty names are ignored with a warning.
- Match by exact, case-sensitive equality with `Display::name` (`display.name == Some(name)`).
- `all` selects every display, including one whose `name` is `None`.
- `selected` selects only displays whose name is in the list. A display without a name is omitted
  under `selected`, with one warning on stderr per unnamed display and process start/config reload.
- An empty `selected` list is valid: it selects no display anywhere. Do not rewrite it to `all`.
- Connector names in `selected` are not pruned when that display is not currently connected.
  Toggling another display in settings preserves every stored name, so reattaching a monitor
  restores its selection. The settings checklist shows stored names that are not in the current
  display list as checked `Not connected` rows; unchecking one removes it.
- Display order is fixed to the order Rune returns. Never infer identity from index, geometry or
  output order, and never try to sync with niri's output list. If a compositor-side output signal
  (for example a niri output name used by the bar) has no matching Rune display name, keep Rune's
  fixed order and log one controlled warning on stderr; do not remap a selected connector.

Both component configs store the same shape:

- `~/.config/omynix/apps/omn-dock/dock.jsonc` (override `OMN_DOCK_CONFIG`), top-level `monitors`.
- `~/.config/omynix/apps/omn-bar/settings.jsonc` (override `OMN_BAR_SETTINGS`), top-level
  `monitors`.

The files are the source of truth; there is no daemon or D-Bus service. `omn-settings` reads the
shared value with this precedence: a valid `monitors` value in `dock.jsonc` if present, else a
valid one in bar `settings.jsonc` if present, else the default. A file that exists without the
key falls through to the other file; a file that is malformed JSONC falls through for display
(and is reported on save).

When saved, settings writes **both** files with the same `mode` and `selected` as one preflighted
transaction:

1. On the save worker (never the UI thread), read the latest text of both files (creating the
   documented default text in memory if a file is missing).
2. Apply the two dotted-path edits in memory and parse each result with the JSONC reader. If
   either existing file is malformed or either edit fails, write **neither** file, report the
   failing path inline, and keep the last successfully saved selection displayed.
3. Write both files atomically (sibling temp + rename). If the second rename fails after the first
   succeeded, attempt to restore the first file's previous bytes atomically and report the error;
   this rollback is best-effort, since a filesystem failure may also block the restore.

A hand edit to only one file affects only that component until settings or the other file is
changed; settings presents and saves the shared value.

### 3. Language catalog metadata (small helper)

The settings language selector needs the same `auto` plus catalog list the bar uses. Put the
catalog discovery metadata (the folder path rules and reading each file's `meta.code` /
`meta.name`) in a shared pure helper (in `omn-config` or its own small module) used by both
`omn-bar` and `omn-settings`; the bar keeps its message table and `Msg` catalog. Folder override
`OMN_BAR_LANG` and the `~/.config/omynix/apps/omn-bar/lang/` path stay as they are today. Invalid
catalogs warn and are skipped; `auto` is always the first choice.

## `omn-settings`

### Binary and lifecycle

- New binary crate `crates/omn-settings`, packaged as `omn-settings`; the command
  `omn-settings` opens the window. No component imports it; it depends on `omn-config`,
  `omn-theme` and `rune`.
- One window per process. A short-lived Unix activation socket at
  `$OMN_SETTINGS_SOCKET` else `$XDG_RUNTIME_DIR/omn-settings.sock` implements single-instance
  behaviour: a new invocation sends `focus`; if a running instance answers, the new process exits
  `0`; the first instance receives the message on its socket thread and shows/focuses its window
  via Rune's `WindowHandle::focus()` (handle captured from `on_created`). If the socket cannot be
  created (no runtime directory or non-unix), open the window anyway and log once to stderr. A
  stale socket file is removed and taken over, matching the bar's control socket rules.
- Window: ordinary toplevel, `float_on_open()`, centered by Rune placement, fixed logical size
  around **720 × 480 pt** (builder may adjust by a few points to fit content), `resizable: false`,
  `transparent: true`, `borderless: true`, app id `"omn-settings"`, title `"Settings"`. Draw a
  custom header with `.window_drag()` and a close button; Escape closes the window. Do not leave a
  transparent hole if the compositor cannot blur: use a readable translucent/opaque fallback tint.
- The window follows system light/dark (`Cx::system_dark()`) and uses the slate-blue accent and
  neutral glass hierarchy of the Control Center reference. Use `SystemMaterial::Glass` /
  `WindowBackdrop::Blur` with a translucent fill where available; when blur is unsupported, draw an
  opaque panel with the same grouping and contrast.

### Look and feel

- One rounded outer glass card with the sidebar on the left and the content on the right, like a
  Control Center panel: subtle border, soft inner separation, grouped tiles rather than full-width
  form rows.
- **Radii are slightly smaller than the usual macOS/Fluent defaults**: outer card about **12 pt**,
  grouped tiles about **8 pt**, switches/rows/controls about **6 pt**; no capsule-shaped panels
  unless a switch track or similar control requires it.
- Sidebar about 190 pt wide, slight tinted glass, list rows with a selection pill/tile. Header has
  the window title and close control; content page has generous padding.
- Typography: Inter, clean hierarchy (page title, section caption, row label, value text). Keep
  labels and controls readable in both themes; do not rely on low-contrast grey text.
- Group related controls into rounded tiles with clear separators/air; no dotted outlines or
  heavy lines. Hover/press feedback is quiet.
- Accessibility tree: every control has a stable accessible name/order; toggles expose an
  accessible label and checked state; language selector and monitor choices are reachable by
  keyboard. Render tests read these names.

### Pages and controls

Sidebar order: **Bar**, then **Dock**. Open on **Dock** (where the shared monitor selection lives).

#### Dock page

- Section **Monitors** is the first section.
- Two choice tiles/radios:
  - `All monitors` — writes `mode: "all"`, keeps `selected` as it was (the remembered list).
  - `Selected monitors` — writes `mode: "selected"` and shows the checklist.
- Checklist rows come from the process's own `run_windows_with` displays, in Rune's returned order.
  Each row shows the connector `display.name` (or a disabled `Unnamed display` row), and may show
  size, scale and a `Primary` marker. Checking/unchecking updates `selected` and saves both files.
  Under `Selected monitors`, an unnamed display is shown disabled with an explanatory line; under
  `All monitors` it is simply included.
- The display list is captured when the settings window starts; a monitor connected or removed
  while it is open is not added until the window is reopened. Stored selected names that are not
  attached appear as checked `Not connected` rows and are preserved on save unless unchecked. The
  running bar/dock likewise need a restart to build surfaces for a newly connected display.
- If there are no displays, show an empty-state line (`No displays detected`) while keeping the
  mode controls. If nothing is selected, show a quiet hint that the bar and dock will be hidden on
  every monitor; if names are selected but none is currently connected, say that no selected
  monitor is connected.
- Changes apply immediately on press (no Save/Cancel). The press only updates the window's
  displayed selection and queues one save job; it never touches a file on the UI thread. One save
  worker drains jobs in order, reads the latest files, preflights and writes both as described in
  [Monitor selection value](#2-monitor-selection-value), and reports the result back to the window. Each job carries a generation
  number so a stale completion cannot overwrite a newer selection or error. The watcher pauses or
  ignores stamps while a save is in flight and re-reads after it completes. On failure, show the
  inline error and restore the last successfully saved selection as the displayed value.

#### Bar page

- **Popup borders**: a switch labelled `Thick borders` bound to `settings.jsonc`'s
  `"thick_borders"` (bool, default `true`).
- **Language**: a selector bound to `"language"` (string, default `"auto"`). Choices are
  `Automatic` (`auto`) and each discovered catalog (`meta.name`, code). If the saved code names no
  available catalog, show it as an unavailable choice so opening the page never silently changes
  the value; selecting a valid choice fixes it.
- Changes apply immediately, written with the shared JSONC editor preserving comments/order/other
  keys. Like the monitor picker, each press updates the displayed value and queues one job on the
  save worker; the worker preflights the edited file (creating the documented default if missing)
  and reports errors inline, restoring the last saved value on failure. The running bar follows
  through its existing watcher: language reload and repaint as today, and `thick_borders` is now
  also remembered from the file (add a `Borders::remember` path alongside `Language::remember`) so
  an external settings edit updates the control card's shared border value.

### Reading external edits

The settings window polls the watched files (dock config and bar settings) with small mtime+
length stamps on its watcher, every 2 s and after its own save worker finishes (same cadence as the
bar/dock watchers). When a file changes externally, refresh the displayed values on the UI thread
via `update_if`; a save generation guard prevents an in-flight save or stale watcher read from
clobbering a newer local choice. No file I/O on the frame/input path: all reads/writes and
preflight happen on the watcher/save-worker threads.

## Monitors in the bar and the dock

### Bar

- Read `monitors` from `settings.jsonc` alongside `thick_borders` and `language`; default `all`.
  Parse warnings go to stderr.
- Create overlays for the displays Rune reports at start-up as today, but gate each display's
  overlay by the selection: an unselected display's bar, panels, control card and sound card are
  hidden and its exclusive zone is not reserved. Do not merely draw it transparent. When selected
  again, restore the bar to its manual shown/hidden state and restore the panel overlays'
  visibility only through their normal closed state.
- The bar's existing control-socket manual `show`/`hide`/`toggle` state remains process-wide; a
  later monitor reselection must respect whether the bar was manually hidden. Track the bar's
  desired visibility separately from the per-display selection result rather than letting the
  monitor filter flip the bar's own toggle state.
- Watch `settings.jsonc` for `monitors` changes and apply the new per-display selection live to
  existing displays. Do not recreate overlays for hot-plugged displays; log that a restart is
  needed if a selection name is not in the start-up display list, once per reload/start-up.

### Dock

- Read top-level `monitors` from `dock.jsonc`; default `all`. Parse warnings go to stderr.
- Build one dock and one menu overlay per Rune start-up display as today, tagged with that
  display's name. The selection masks which tagged overlays are allowed to render; overlays for
  unselected displays are hidden and their zones reserved nothing. Selecting a different existing
  display shows it live when it otherwise qualifies (content, manual visibility and auto-hide
  state).
- Newly connected or disconnected displays are not picked up until `omn-dock` restarts; this is a
  documented limitation of Rune's factory-time display list, not a compositor query.
- The control socket and the hub remain process-wide: all displays answer commands together.

## Dock visibility: manual and auto-hide

### Config

Add to `dock.jsonc` (rendered with comments in the documented defaults):

```jsonc
// Which displays draw the dock. "all" draws every display; "selected" draws only the listed
// connector names (Display.name, e.g. "DP-1"). A newly connected display needs a restart.
"monitors": {
  "mode": "all",
  "selected": []
},

// Hide the dock after the pointer leaves it and reveal it when the pointer enters the bottom
// strip. Manual `omn-dock hide` is separate and only `show`/`toggle` undoes it.
"autoHide": {
  "enabled": false,
  "delay": 500
},
```

- `autoHide.enabled`: bool, default `false`.
- `autoHide.delay`: milliseconds, number, default `500`, clamped to **0..=5000**; invalid values
  warn and keep default. This is the wait after the pointer leaves the dock band before auto-hide
  collapses it.
- Both keys apply live through the watcher. Disabling auto-hide immediately clears a pending
  collapse and shows the dock again (if manual visibility and monitor selection allow).
- Changing `monitors` has the same live masking rules above; it is not an auto-hide state.

### State model

Keep three logically separate inputs in the dock hub/state per display:

1. `selected` — the display passes `monitors` selection (and has base content: pinned apps or
   open windows, preserving the current “dock hides when neither pin nor window” rule).
2. `manual_hidden` — set only by the control socket's `hide`; cleared only by `show` or the
   visible→`toggle` transition.
3. `auto_hidden` — set by the auto-hide timer after the pointer leaves; cleared by pointer entry
   into the trigger strip, by `show`/`toggle`, by disabling auto-hide, or when auto-hide is off.

Effective visibility = selected content AND NOT `manual_hidden` AND NOT `auto_hidden`. The
existing no-pin/no-window hide rule is unchanged: with no pinned apps and no open windows the dock
is hidden regardless of the separator/message. The separator is always drawn whenever the dock
surface is shown; the message occupies the right side when there are no unpinned running apps.

Transitions:

- **Manual `hide`**: set `manual_hidden = true`, cancel any pending auto-hide timer, unmap/hide all
  dock surfaces and close menus (freeing exclusive zone). A pointer at the bottom strip does
  nothing while manually hidden.
- **Manual `show`**: clear `manual_hidden` and `auto_hidden`, restore exclusive zone, show/redraw
  the surfaces on selected content displays. If auto-hide is enabled and the pointer is not inside
  the band, show starts the normal auto-hide delay from that moment; explicit show undoes manual
  hiding, not the auto-hide mode.
- **`toggle`**: resolved process-wide against the effective visible state. If **any** selected
  content display is currently visible, behave like `hide` (set manual hidden on every display and
  hide all); if no selected display is visible (all manually hidden, all auto-hidden, or the
  process was hidden), behave like `show` (clear manual and auto-hidden on all eligible displays).
  It never changes `autoHide.enabled` and never flips a mode flag.
- **Auto-hide timer**: the timer rule is uniform: whenever the dock is visible (`selected`,
  content present, not manually hidden, not auto-hidden), auto-hide is enabled, no menu is open,
  and the pointer is outside the dock band (or has never entered it), a deadline of
  `autoHide.delay` ms is running from the moment that state began. This covers start-up, enabling
  auto-hide live, content or monitor selection appearing, explicit `show`, and a menu closing
  with the pointer outside. Pointer re-entry before the deadline cancels it. On expiry with the
  pointer still outside, set `auto_hidden = true`, release the exclusive zone, and stop drawing
  the pill/row; the surface stays mapped transparent with only a bottom trigger strip hit-testable.
  While the menu card is open, freeze the timer; after the card closes, start the delay again if
  the pointer is outside.
- **Reveal**: pointer entering the bottom trigger strip while `auto_hidden` (and otherwise
  eligible) sets `auto_hidden = false`, restores the exclusive zone and draws the dock again. The
  pointer is then inside the band, so the leave timer starts only when it leaves.
- **Auto-hide disabled**: no timer runs; any pending deadline is cancelled and an `auto_hidden`
  state is cleared immediately.

Trigger strip: an invisible input region **6 pt high** at the bottom edge, centered with the dock
and spanning the dock overlay's full surface width (the overlay stays the worst-case dock width).
It has no fill/paint, marks `.hit()`, and listens for pointer entry/move; it exists only while
`auto_hidden` is true. The normal dock band handles pointer inside and `on_hover_change` outside.
Manual hide fully unmaps, so there is no strip then.

Timing: use the Rune runtime clock (`wake_after` / `poll`) and store a deadline; never spawn a
thread that sleeps. Register `poll` for the dock so auto-hide deadlines and reveal/collapse motion
run when enabled (an idle poll returns false with no wake and no frame cost). Include a short,
quiet reveal/collapse transition (slide/fade or immediate presence as fits the existing dock
motion; if animated, drive it from the runtime clock and add motion gate coverage). No new
per-frame file I/O.

### Control socket

Mirror the bar's control socket in the dock (`crates/omn-dock/src/runtime` + a `protocol` module):

- Path: `$OMN_DOCK_SOCKET` else `$XDG_RUNTIME_DIR/omn-dock.sock`. Missing runtime folder → log once
  on stderr, dock still runs. A stale socket file is removed and taken over; an already-listening
  dock keeps its socket and the second process reports the bind error without stealing it.
- `omn-dock show|hide|toggle|status` is client mode, one line in and one line out; replies
  `shown` or `hidden` (effective state after the command), exit `0` when answered, `1` when no
  dock is listening or no socket path, `2` for an unknown command. Calling with no command runs
  the dock as today.
- The socket thread only calls the hub (queues `update_if`/handle work); it never touches files or
  UI state directly. Commands apply to every display's dock together. Because auto-hide is per
  display, aggregate state is: `shown` if at least one eligible selected display is effectively
  visible, `hidden` if none is; `toggle` hides all when any is visible and shows all when none is.
  `status` reports that effective aggregate, including monitor selection, manual/auto-hide and
  no-content hiding.
- The dock binary gains the client argument handling before starting Rune, just like the bar.

## Dock separator and `OMN` message

### Config

Add top-level `separator` to `dock.jsonc`:

```jsonc
// The vertical rule between pinned apps and unpinned running apps. When no unpinned app is
// running, this text sits on its right. Empty text hides the message but keeps the rule.
"separator": {
  "label": "OMN"
},
```

- `label` default `"OMN"`; invalid non-string warns and keeps the default. Trim surrounding
  whitespace; cap at 24 Unicode scalar values (warning + truncate if longer). Empty string is
  valid: the separator remains, only the message text disappears. Changes apply live.
- Use the same config watcher path; a label change can alter geometry, so push a resize/state if
  the measured slot width changed.

### Layout and drawing

- Model the separator as a synthetic, non-app slot in the dock row between the pinned apps and the
  dynamic (unpinned running) apps. It is **always present whenever the dock surface is shown**,
  including with zero pins, with zero dynamic apps, and when the pinned side is empty.
- Left of separator: pinned apps in order. Right: unpinned running apps in order. When there are no
  unpinned running apps, replace the dynamic side's width with the message slot showing
  `separator.label` (if non-empty); when dynamic apps exist, the message is not drawn and the
  dynamic apps follow the separator.
- The separator itself is a thin vertical hairline (roughly 1 pt wide, about 60% of the icon slot
  height, centered vertically in the row), using the dock's existing divider/muted colour rules so
  it reads in both dark and light themes. It does not magnify, scale, rise, show a hover tooltip or
  carry a running dot. Pointer proximity may still magnify the app icons normally; the separator
  itself is not an app entry and is skipped by app hit tests/`slot_at` for activation.
- The message `OMN` uses the dock's text face (Inter) at a quiet weight/size consistent with the
  hover label/menu typography, in the theme's text/muted colour, vertically centered in the row.
  Its slot width is its measured text width plus air (Rune has no text measurement in this rev, so
  use a fixed generous slot or the existing text-layout pattern; keep it bounded so the pill never
  overflows). No new pill/capsule styling around it.
- Geometry (`Geometry::with_items`/item slots/pill width/surface worst-case width) includes the
  separator and, in the empty-dynamic case, the message slot. Reserve enough worst-case width that
  toggling between message and dynamic apps never clips; dynamic apps still follow the existing
  item-count width rules. Snapshots update for the new row.
- The separator rule and message exist in the same pill glass; the pill's existing radius stays as
  is (it is already tighter than the tablet-style macOS radius).

### Press behavior

- Plain left press or Ctrl+left press on the separator rule (including its hit padding, excluding
  the message text) launches `omn-settings` through the existing `launcher` off the UI thread
  (shell/argv `omn-settings`), logging a stderr error if the launch cannot be queued. It never
  changes dock visibility or pin state and performs no file I/O on the press. Rune exposes the
  held modifiers to press handlers (`Tx::mods().ctrl`), so the Ctrl distinction needs no new
  event field.
- Plain left press on the `OMN` message is reserved for the future `About OMN` popup and is inert
  in this cut. Ctrl+left press on the message opens `omn-settings` (same path as the rule).
- Right press or a press on the glass padding does nothing new. Existing app presses, menu open,
  hover label, running dots and pin toggle remain unchanged.
- Tests use the recording `Launcher` fake and assert the queued job is `omn-settings` for rule
  click, Ctrl+rule click, and Ctrl+message click; plain message click queues nothing; app slot
  activation never triggers it.

## Packaging and wiring

- Add `crates/omn-settings` and `crates/omn-config` to the workspace (workspace members already
  use `crates/*`, update `Cargo.toml` shared deps if needed).
- Extend `flake.nix` to build and package `omn-dock` and `omn-settings` alongside `omn-bar`
  (shared `rustPlatform.buildRustPackage` pattern, same runtime libraries and wrapper
  `LD_LIBRARY_PATH`, docs/description/mainProgram, packages/apps outputs). Keep `default`
  behavior sensible: `omn-bar` as default package unless owner prefers otherwise; expose
  `packages.omn-bar`, `packages.omn-dock`, `packages.omn-settings` and matching apps.
- Update `AGENTS.md`, `docs/architecture.md` and `README.md` for the new crate(s), binaries,
  commands, config keys and settings workflow as the phases land. Keep this spec's decisions as
  the reference; no separate implementation plan file is needed until implementation starts.

## Order of work

1. **Dock visibility + auto-hide + control socket**: add `autoHide` parsing in dock config; add
   dock control socket and manual/auto-hide state machine with trigger strip and clock-driven
   timers; add `omn-dock` client mode and tests.
2. **Monitors in dock and bar**: add `omn-config` monitor value/matching and JSONC editor; add
   `monitors` to dock config/runtime and to bar `settings.jsonc`/runtime; mask overlays per
   display live; update bar writes to targeted edits and add `Borders::remember`; warnings for
   unnamed/crossed signals.
3. **`omn-settings`**: add the window, sidebar Dock/Bar pages, monitor picker, thick-borders
   switch and language selector, single-instance activation, shared catalog metadata, watcher,
   render tests and packaging.
4. **Separator + opening settings**: add `separator.label` config, synthetic layout slot,
   drawing and hit targets, launcher action for `omn-settings`, `OMN` placeholder message,
   About OMN left-press no-op note, snapshots and tests.

Each phase leaves a runnable repo and updates the dock roadmap (`docs/dock-roadmap.md`) with the
step boxes its commit closes (control socket, monitors, auto-hide, separator, packaging as
applicable). Do not commit or push until asked.

## Tests and verification

- **Pure unit tests**:
  - `omn-config`: scanner edit preserves comments/order/strings/trailing commas; inserts missing
    keys/parents; malformed input rejected; monitors parse/defaults/warnings/de-dupe/match including
    unnamed displays and empty selected.
  - dock config: `monitors`, `autoHide` and `separator.label` parse, clamp, warn, default and render;
    startup vs live key behavior unchanged.
  - dock hub/state: manual hide/show/toggle, auto-hide timer/deadline transitions, pointer
    re-entry cancellation, menu freeze, monitor masking, no-content rule, disable auto-hide clears
    state, `status` reports effective visibility; control socket commands and exit codes (temp
    socket, no live niri).
  - separator geometry/layout: always present, left pins/right dynamic, message slot when dynamic
    empty, label updates/empty label, no app slot index shifts in activation/hit tests.
  - press mapping: rule/Ctrl+rule/Ctrl+message queue `omn-settings`; plain message and padding do
    nothing; existing presses unchanged.
  - bar: monitor selection masks per display and respects manual bar visibility; external
    `thick_borders`/`language`/`monitors` reloads update shared handles; targeted saves preserve
    comments.
- **Render/accessibility tests**:
  - `omn-settings`: keep stable names/order; assert `Dock`/`Bar` navigation, Monitors controls and
    checklist, switch and language rows in the accessibility tree; verify state changes update
    accessible labels/values. Headless snapshots/renders if the pattern fits; no live compositor.
  - dock: separator/OMN cells and auto-hide/reveal states; motion gate cells for any new dock
    transition; existing render tests keep names/order.
- **Snapshots**:
  - Bar snapshots remain byte-identical under `scripts/verify-snapshots.sh`.
  - Regenerate dock snapshots with `UPDATE=1 scripts/verify-dock-snapshots.sh` after approved visual
    changes only, and verify via `scripts/verify-dock-snapshots.sh`. Add separator/OMN cells as
    needed.
- **Full checks before claiming done**:
  - `nix develop -c cargo test --workspace`
  - `nix develop -c cargo clippy -p omn-dock --all-targets` (no new warnings/errors in touched
    files; pre-existing bar network/settings clippy errors remain untouched)
  - `nix develop -c scripts/verify-snapshots.sh`
  - `nix develop -c scripts/verify-dock-snapshots.sh`
  - Build each package with `nix build .#omn-bar .#omn-dock .#omn-settings`.
- Live/destructive checks (starting the running bar/dock on the real session, changing config in
  real HOME, real compositor hot-plug) need explicit owner approval; tests use temp dirs,
  injected env/path, fake `Wm`, fake `Launcher` and fake clocks where possible.

## What is left to the builder

- Exact internal module split, naming and helper APIs inside `omn-config`, `omn-settings` and the
  dock/bar runtimes, within the layer rules.
- Exact spacing, font weights and colour values of the glass settings UI, keeping the Control
  Center reference, smaller-than-normal radii (roughly 12/8/6 pt), readable dark/light contrast
  and accessible names.
- Exact dock separator/message dimensions and text style within the stated proportions and the
  existing theme tokens; keep the pill radius unchanged unless a visual test shows a problem.
- Exact short reveal/collapse motion for auto-hide (or cut if the builder finds it reads worse);
  if animated, it must use the runtime clock and ship a motion gate cell.
- Whether a small shared helper or local duplication is cleaner for the activation/control socket
  code where it mirrors the bar; do not move the bar's existing socket API in a way that changes
  its tested behaviour or allowlist.
