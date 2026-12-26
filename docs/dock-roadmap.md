# Dock roadmap

The plan that takes `omn-dock` from a drawn pill with numbered squares to a daily dock at parity
with the AGS dock (`omynix-dock`, installed today as `omn-dock-ags`). This file is the only
tracker for that work: `TODO.md` only points here, and every step below is closed by a commit that
ticks its box in the same commit.

## Evidence, and how it is marked

Nothing here is written from memory about a compositor. Every claim carries one of three marks:

- **observed on one install** (2026-12-14 unless stated otherwise) — seen on one machine, in one
  session, at one version. It is evidence that the thing works there; it is not a guarantee, and a
  backend that depends on it must degrade to a clear warning.
- **read in source** (`path:line`) — read in a tree or a document, on 2026-12-13 (compositor and
  AGS trees) or 2026-12-14 (Hyprland wiki). Line numbers drift; a step that relies on one checks it
  again before coding against it.
- **to confirm** — nothing was checked. Say so, and check it before the code depends on it.

Paths without a prefix are inside this repository. `lib/...`, `widget/...` and `app.ts` are inside
the AGS dock's checkout, `omn-dock-ags` (`omn-dock-legacy/` is the old implementation, consulted
for behaviour only). `src/...` and `protocols/...` are inside each compositor's own tree, at the
rev the local NixOS flake locks (`niri 8ed0da4`, `mangowc 35f2328`). Hyprland is the version the
desktop runs, 0.57.2, and its documentation is the wiki's `main` branch.

## Order, and what changed

The order is deliberate and only changes with the owner's agreement. Each step can land on its own
and leaves a dock that runs.

Three changes to that order since the first draft:

- The step that only wrote documentation is gone. Its work lives in the last step and in this file.
- The **parity gate is now the last step** (step 9), so the last thing this plan does is compare the
  two docks side by side.
- The **control socket is a new step** (step 5), between interaction and packaging, because
  `show`/`hide` is what a key binding and the parity run both need.

The `wm::Wm` trait stays inside `omn-dock` for now. The bar adopts it in its own pending work; only
then does it move to a shared workspace crate, together with the second implementation it needs.
Creating that crate up front, with one implementation and one caller, is churn.

## Goal

On niri, `omn-dock` replaces `omn-dock-ags` without losing anything the AGS dock does: the same
geometry, the same magnification curve, pinned and running apps with real icons, a hover label,
click to launch-or-focus, a per-window popup with focus/close/pin, a control command, and a package
a user can install. Nothing in the dock may import from `omn-bar`; code both components need becomes
a workspace crate.

Parity is measured against the AGS source and a side-by-side session, not from memory.

## Current state

Verified in this repository today:

- `crates/omn-dock` is a workspace member. It draws one bottom `wlr-layer-shell` surface per
  display, centred, with the AGS proportions: one icon size drives every length, the row magnifies
  under the pointer, the pill widens continuously, and only the pill's height is reserved.
- Two magnification modes (`magnify.mode`) and two row anchors (`magnify.anchor`), the three exit
  timings, the glass and blur fills, the dark or light theme and an internal sweep for measurement,
  all read from `dock.jsonc` (step 1).
- The pinned list (`pinnedApps`) with real icons resolved through the `.desktop` database and the
  GTK icon theme, `specialIcon` overrides, a labelled fallback for an unresolved id, and the scans
  and decodes off the UI thread (step 2).
- The window-manager layer: environment detection, a niri backend following `niri msg --json
  event-stream` with reconnect and shutdown, a no-window-manager backend and a fake; every dock
  keeps the running set (step 3).
- The interaction on that set: a left press focuses the entry's first window or launches it (the
  pin's `cmd`, the `.desktop` `Exec`, the id), a right press opens that entry's window menu with
  `Pin It`/`Unpin It` and `Close`, an entry with a window carries one dot, the entry under the
  pointer shows its name in the label's 36 pt of reserved headroom, and an unpinned app with a
  window joins the row after the pins; `Pin It` rewrites only the `pinnedApps` array, atomically,
  and the dock hides only when there is neither a pin nor an open window. **Read in source**
  (`crates/omn-dock/src/apps/launch.rs`, `crates/omn-dock/src/apps/running.rs`,
  `crates/omn-dock/src/dock/menu.rs`, `crates/omn-dock/src/dock/view.rs`,
  `crates/omn-dock/src/runtime/row.rs`, `crates/omn-dock/src/runtime/pins.rs`); the four actions,
  a pin across a restart and a `LocalSend`-style id are **observed on one install** (2026-12-16, the
  evidence under step 4).
- Snapshots and a verifier: `crates/omn-dock/snapshots/` and `scripts/verify-dock-snapshots.sh`.
- The measurements of the spike are in `design/2026-12-11-dock-spike.md`: 0.00 % idle, 60 fps
  sweep, 37.5 % of one core for two displays.
- Since the original steps: the control socket (`omn-dock show|hide|toggle|status`), monitor
  masking, manual visibility separate from clock-driven auto-hide with the 6 pt trigger strip, the
  always-present separator with the configurable `OMN` message, its Lucide cog settings icon
  that launches `omn-settings`, and the Nix packages (`omn-bar`, `omn-dock`, `omn-settings` and
  the `omn-shell` join) are landed.

Missing, in the order below: tuning with a full row, other compositors, and the parity gate.

## Steps

Each heading carries the box the closing commit ticks. "Done when" is the check that commit has to
pass; a step that leaves a switch behind is not done.

### [x] Step 0 — Share the theme and the JSONC reader

The dock had its own colour literals and no JSONC reader. `omn-bar` had both, but it is a binary
crate, so the dock could not import them (`crates/omn-dock/src/dock/theme.rs:3`).

- Added `crates/omn-theme` with the bar's `theme::jsonc::normalize` and the palette loader/writer
  and its tokens (`crates/omn-bar/src/theme/jsonc.rs`,
  `crates/omn-bar/src/theme/palette.rs`), moved without behaviour change. The loader takes the
  component's folder and environment variable as arguments, so the dock keeps its own file.
- `omn-bar` depends on it and re-exports the same paths; `omn-dock` builds its colour rules on the
  shared `Color`. The palette struct is the bar's key set, so the pill and placeholder colours stay
  dock rules until step 1 gives the dock its own keys.
- Added `crates/omn-dock/tests/layers.rs`: the dock may not import `runtime` or `omn-bar`, and
  `omn-theme` may not name either component.

Done when: `cargo test --workspace` passes, the bar's snapshots are byte-identical under
`scripts/verify-snapshots.sh`, both crates build against the shared crate, and neither
`TODO(shared-theme)` comment is left (`crates/omn-dock/src/dock/theme.rs:3`,
`crates/omn-dock/src/dock/layout.rs:18`).

Depends on: nothing.

### [x] Step 1 — `dock.jsonc`

`~/.config/omynix/apps/omn-dock/dock.jsonc`, overridable with `OMN_DOCK_CONFIG`. JSONC, defaults
written on the first run, followed while the dock runs — the same contract as the bar's files.

The AGS dock keeps its own keys under `dock.*` in one `config.json`, each with a merge function and
a default (`lib/config-logic.ts`): `autoHide` (`:101`), `monitors` (`:242`), `theme` (`:295`),
`dots` (`:316`), `tooltip` (`:344`), `pinnedApps` (`:134`). That inventory is the schema to port,
one key at a time:

| AGS key | Shape | Where it lands |
| --- | --- | --- |
| `magnify` | sizes and factors | `dock.jsonc`, step 1 |
| `dots.show` | bool, default `true` | `dock.jsonc`, step 4 (landed) |
| `tooltip.enabled` | bool, default `true` | `dock.jsonc`, step 4 (landed) |
| `theme` | `"light"` / `"dark"` | `dock.jsonc` as the mode; the dark and light colours are built in until a dock palette file lands |
| `pinnedApps` | array of `{ id, cmd? }` | `dock.jsonc`, step 2 (landed) |
| `specialIcon` | map of app id (or class) to icon name | `dock.jsonc`, step 2 (landed) |
| `monitors` | `all`/`selected`, connectors, hot-plug | `dock.jsonc` top-level `monitors` (landed; shared with the bar) |
| `autoHide` | `{ enabled, delay }` | `dock.jsonc` top-level `autoHide` (landed; separate from manual visibility) |

- Replace every `TODO(config)` switch: icon size, item count, magnify mode, anchor, the three
  timings, glass and blur, and the sweep, all of which lived in `crates/omn-dock/src/dock/mod.rs`.
- Invalid values warn once and keep the default; out-of-range values clamp, as they did before.
- Reloading a file updates a running dock without a restart and without touching the press path.
  The anchor and the sweep are the exception: they are read at start-up because they size the
  surface and decide whether the overlay registers a poll, so a change there warns and needs a
  restart.
- Grow the schema in the steps that need it: `pinnedApps` and `specialIcon` landed in step 2,
  `pinnedApps` edits and the popup keys in step 4.

The file step 1 ships: `magnify.icon_size` (16..=96), `magnify.mode` (`full`/`in-place`),
`magnify.anchor` (`center`/`pointer`, start-up), `pinnedApps` (0..=60, empty hides the dock;
step 2 replaced the temporary `items` count with the list), `timing.exit_delay` (0..=1000 ms),
`timing.out` and `timing.base_out` (20..=2000 ms), `style.glass`, `style.blur` (implies `glass`),
`theme` (`dark`/`light`) and `sweep` (start-up, internal). `crates/omn-dock/src/dock/config.rs`
owns the parse, the write-on-first-run and the stamp; the watcher in
`crates/omn-dock/src/runtime/mod.rs` applies a reload to every display.

Done when: a fresh HOME produces a documented file, every `OMN_DOCK_*` tuning switch is gone,
editing the file changes the live dock, and parse/clamp/default tests cover each key.

Observed on one install (2026-12-14): with `OMN_DOCK_CONFIG` pointing at a scratch file, editing
`theme` recoloured the running pill and `magnify.icon_size`/`items` (then still a key) resized
both surfaces live (570 × 73 to 436 × 121), while a new `magnify.anchor` warned that a restart is
needed. A fresh `RUNE_DIRS_ROOT` produced the documented file on the first run.

Depends on: step 0 (reader and defaults pattern).

### [x] Step 2 — Real icons, the pinned list, and `specialIcon`

- Resolve each app's `.desktop` entry (`Name`, `Icon`, `Exec`, `StartupWMClass`, `NoDisplay`) and
  its icon through the icon theme and `XDG_DATA_DIRS`, with the user's icon directories as
  fallbacks. The AGS dock does the same through AstalApps and GTK's icon theme
  (`lib/dock-state.ts:101-130`, `lib/magnifier.ts:197-215`).
- `specialIcon` is a **global map of app id (or `StartupWMClass`) to icon name**, not a field of a pinned item: the
  legacy dock looked an app's class up in it and nothing else
  (`omn-dock-legacy/lib/helpers.ts:84-88`, `omn-dock-legacy/domain/config.types.ts:31`). Keep that
  shape in `dock.jsonc`: one map, checked
  before the theme lookup, for every app the dock can show. The current AGS dock no longer reads
  the key at all — a grep over `omn-dock-ags` finds it only under `omn-dock-legacy/` — so the
  entries in a live `config.json` are dead config today (**observed on one install**, 2026-12-14:
  14 entries; **read in source**, the grep above).
- Draw each icon in its theme box, not cropped to its ink (`design/2026-12-14-dock-icons.md`):
  the slot is the painted box, and the theme's own margin supplies the air, as it does in AGS.
  Unknown apps fall back to a labelled glyph in the same square.
- An empty `pinnedApps` hides the dock instead of leaving an empty pill.
- Resolution and the icon scans run off the UI thread; decodes are cached by list, icon size and
  display scale, bounded in entries and bytes, and a decode in flight paints nothing rather than
  moving the row.

Done when: a row of real apps shows real icons; no placeholder square is reachable from config;
an unknown app still draws something legible; and a frame reads no icon file, with a decode landing
in its slot without moving the row.

Observed on one install (2026-12-14), with `OMN_DOCK_CONFIG` at a scratch file and never the real
settings: a row of two installed apps drew their theme icons in the item square, and an invented
id drew its first letter on a tinted square with one stderr warning. Editing `pinnedApps` while
the dock ran replaced and resized the row without a restart; an empty list removed both surfaces
from `niri msg layers`, and restoring a pin brought them back. Under `strace -f`, the `.desktop`
entries and the icon files were opened only when the list or the icon size changed, never during
the 4 s sweep's 60 fps frames. `pkill -x omn-dock` left no layer. `specialIcon` overrides are
covered by tests, not by that live run, and pointer-driven magnification was not separated from
the sweep's frames.

Depends on: step 1.

#### Migrating the pinned list

The AGS dock's app list is a hand-maintained array in its config, not from the `.desktop`
database: a live `config.json` pins 28 apps as `{ id }` or `{ id, cmd }` (**observed on one
install**, 2026-12-14; the shipped defaults are shorter, `lib/config-logic.ts:134`).

- Ship a one-off migration — a subcommand, or a documented procedure in `README.md` — that reads
  the AGS `config.json`, takes `dock.pinnedApps` in order (with `cmd` where present) and
  `dock.specialIcon` as the map, and writes the matching `dock.jsonc`. A missing key is not an
  error; a malformed entry warns and is skipped.
- The migration is not part of the dock's start-up path and is never run implicitly: a dock that
  silently rewrites its own config from another app's file is not debuggable.
- Settings and Cookies are **not** carried over; they wait on the decision below.

Done when: a fixture of an AGS `config.json` migrates to a `dock.jsonc` that draws the same 28
apps in the same order, and the procedure is written down for a user who runs no tool at all.

Landed as `omn-dock --migrate-ags [PATH]`, which writes `<dock.jsonc>.new` and never touches the
settings; `apps::migrate` tests cover the order, `cmd`, the dropped malformed entries, the kept
target keys and the invalid-JSON error, and `README.md` has both the command and the manual route.

### [x] Step 3 — Window-manager integration, niri first

- Add `crates/omn-dock/src/wm/`: the neutral trait and `Window`, the detector, the niri backend,
  a backend for "no window manager", and a fake for tests. See
  [Window manager support](#window-manager-support).
- niri: `niri msg --json windows` for the snapshot, `niri msg action focus-window --id` and
  `niri msg action close-window --id` for actions, and `niri msg --json event-stream` for changes
  (`WindowsChanged`, `WindowOpenedOrChanged`, `WindowClosed`, `WindowFocusChanged`,
  `WindowUrgencyChanged`; `niri-ipc/src/lib.rs:1608`, `:1616`, `:1623`, `:1630`, `:1646`).
  `WindowsChanged` carries a whole replacement list, which is the cheapest way to resynchronise
  after a reconnect.
- No process is spawned on the UI thread during a frame, input or animation; the stream feeds the
  dock through `update_if`, the seam the config watcher uses: an event commits only when the window
  set differs, and nothing polls.
- Reconnect when the stream ends, with a growing wait, and stop the child when the dock exits.

Done when: on niri, opening, focusing and closing windows updates the dock's running set with no
polling; a stream that ends stops the set and the next retry reconnects; every test drives the fake
and never runs `niri msg`. A compositor restart is not part of this criterion: niri names its IPC
socket with its pid and the dock is a Wayland client, so it ends with the compositor; a replacement
dock detects the new session at start-up, like the first one.

Checked 2026-12-15 (**observed on one install**): two windows opened grew the set, a focus moved
it, a close removed the id, and four idle seconds printed no trace. Killing the dock's own
`event-stream` child cleared the set and the next retry refilled it, repeating no warning. A first
run exposed the killed child as `<defunct>`; the next connection now reaps the previous child, and
a rerun after the fix showed one new child and no zombie. The full niri stop and restart was not
run because it can take the session down; the same-process reconnect it asked for cannot work
anyway — the `NIRI_SOCKET` this dock inherited ends in the running compositor's pid (**observed on
one install**, 2026-12-15) and `niri msg` uses only that variable (**read in source**:
`niri-ipc/src/socket.rs`), so after a restart it dials a path that no longer exists — and a client
cannot rejoin a compositor that exited (**to confirm** by observation, if anyone ever tries it).
The dock exited with SIGTERM and left no `niri msg` child; Ctrl+C from a terminal was not the path
used.

Depends on: nothing (step 4 needs it).

### [x] Step 4 — Interaction

Reproduce the AGS behaviour (`widget/dock.tsx:239-290`, `widget/popup-menu.tsx:114-240`):

- **Left click, in this order:** if the entry has its own `cmd`, that comes first — focus the app's
  first window, and only if there is none run the `cmd`. Then the `.desktop` launch-or-focus, and
  last its `Exec` as a shell fallback. `launchOrFocus` in the AGS dock does exactly that
  (`lib/dock-state.ts:184-211`: the `cmdOverride` branch at `:186` comes before the `.desktop`
  branch at `:198`). Never launch a second instance while one runs.
- Pinned entries match windows through the `.desktop`, not through the id alone: compare the
  pinned entry's `StartupWMClass`, or its `.desktop` file name, case-insensitively against the
  window's app id. AGS compares `w.appId === appId` (`lib/dock-state.ts:191`, `:200-201`), which
  misses every app whose class differs from the name in the pinned list — one install pins
  `LocalSend` while its window reports `localsend_app` (**observed on one install**, 2026-12-14),
  so the pinned entry never shows a dot and never focuses anything.
- **Right click:** a popup anchored to the item, one row per window, the focused one marked, press
  to focus. `Pin`/`Unpin` persisted to `dock.jsonc` in one atomic rewrite, `Close all` per app.
- **Dots:** one per entry with at least one window, gated by `dots.show` — the AGS dock sets
  `visible = windows > 0 && dotsShow()` (`lib/magnifier.ts:686`). No per-window count, no urgency
  mark; the focused app is only distinguished in the popup.
- **Hover label:** the AGS dock shows a tooltip above the hovered icon when
  `tooltip.enabled` is on (`lib/magnifier.ts:701-705`; the flag and its default `true` are
  `lib/config-logic.ts:344`). Its text is the app's `.desktop` `Name`, falling back to the raw app
  id (`lib/dock-state.ts:115` for pinned entries, `:152` for running ones), and the surface
  reserves headroom for it so the label does not move the icons (`widget/dock.tsx:142-149`). The
  setup card has a switch for it (`widget/monitor-setup-card.tsx:208-218`). Port the label and the
  `enabled` key; the headroom is a geometry rule and belongs to step 7's tuning.
- The popup closes on Escape, on a press outside, and when the dock hides.

Done when: the four actions work live on niri and in headless scenes; a pin survives a restart; a
pinned `LocalSend`-style entry (id ≠ app id) shows its dot and focuses its window; the only file
write on a press path is the pin toggle.

Checked 2026-12-16 (**observed on one install**): with empty pins, opening an alacritty window
added it to the running row with a dot and closing it removed the entry; with a pin, a left click
launched it and a second click focused it while exactly one instance ran; a pin added by hand
reloaded live; the card listed one row per window, pressing a row focused that window and closed
the card, and `Close` closed both alacritty windows while `Pin It`/`Unpin It` rewrote only the
`pinnedApps` array, keeping the file's comment and its other keys, with the pin surviving a
restart; a pin whose id differs from the window's app id
(`omn-dock-check-class` → `FixtureClassCheck`) drew its dot and focused its window; Escape, an
outside press and a second right click on the same icon each closed the card; the hover label read
the `.desktop` `Name` "Alacritty" and `tooltip.enabled = false` removed it after the reload; four
idle seconds printed no row line, and the dock held one `event-stream` child and no
`niri msg action` child; `pkill -x omn-dock` left no `omn-dock` layer. The empty-dock hide branch
was proven with a scratch `OMN_WM=none` dock (no pins → no pill, one pin → pill): the owner's two
windows keep the real dock shown, and they may not be closed.

The same check found and closed two defects. First, the card's focus mark was dropped by its own
key grab: the snapshot marked the focused window, the card's on-demand grab made niri report no
window focused, and the hub's next push replaced the snapshot with an all-unfocused list before the
draw (**observed**: the snapshot had `focused: true`, the next push `false`; the row drew plain).
`Menu::on_windows` now re-applies the mark by window id when an incoming list has no focused
window, and still moves it when one does; rechecked live with the window focused, the row drew in
the accent bold style, and the next open after Escape marked it again — niri restored the focused
window on Escape. Second, a dock that was never shown kept its prewarmed surface mapped and
reserved its strip: empty pins with `OMN_WM=none` listed two `omn-dock` layers and shrank a tiled
window from 679 to 642, and the running dock did the same because the startup hide was undone by a
re-prewarm before the surface's first configure (**observed**; Rune's re-prewarm **read in
source**). The last-shown state is now tri-state and only a dock whose start-up config has pins is
prewarmed; rechecked live: empty pins → no `omn-dock` layer and 679, one pin → two layers and 642,
pins removed → no layer and 679.

**To confirm**: the exact hover-label delay, the surface height change when `tooltip.enabled` goes
off (**read in source**: `TOOLTIP_HEADROOM` 34 pt; not measured live), and the card's row heights
and truncation (step 7).

Depends on: steps 1, 2 and 3.

### [x] Step 5 — Control socket

The AGS dock answers a signal from its own CLI, `omn-dock-ags-signal`, with the verbs `toggle`,
`show`, `hide`, `status`, `quit`, `restart` and `version` (`lib/cli.ts:41`), handled in its
`request` handler (`app.ts:176-224`), where `toggle` flips the auto-hide state of every instance
(`app.ts:182-190`). The bar already has the same idea, and it is the pattern to follow: one socket,
one command per connection, the frame loop never touching it
(`crates/omn-bar/src/runtime/ipc/`: `protocol.rs:20-35` for the path,
`$XDG_RUNTIME_DIR/omn-bar.sock` or an explicit override; `:39-71` for `show|hide|toggle|status`; `server.rs`; `client.rs`).

- `omn-dock show|hide|toggle|status`, printing `shown`/`hidden`, and `toggle` resolved dock-side.
- Showing restores the reserved zone, hiding frees it, exactly as the bar does.
- Chosen: `$OMN_DOCK_SOCKET`, else `$XDG_RUNTIME_DIR/omn-dock.sock`; the verbs are
  `show|hide|toggle|status` and the reply is the effective aggregate state after the command.
- Manual visibility and auto-hide are independent inputs: `hide` sets `manual_hidden` on every
  display, `show` clears `manual_hidden` and `auto_hidden`, and status/toggle aggregate the
  effective `selected && content && !manual_hidden && !auto_hidden` state. The landed commit is
  `1d31de6` (visibility/auto-hide) and `d45cab1` (control socket and client mode).

Done when: the status command prints the state, `toggle` frees and restores the reserved zone, no
frame, input or animation path touches the socket, and the tests exercise the protocol functions
with an injected path instead of the environment.

Depends on: step 4.

### [x] Step 6 — Nix packaging

- Added `packages.omn-dock`, `packages.omn-settings` and their `apps` entries through one shared
  `mkShellPackage` recipe (`buildAndTestSubdir = "crates/<pname>"`, the same runtime libraries,
  the same `LD_LIBRARY_PATH` wrapper and metadata), alongside `omn-bar`; `packages.default` and
  the default app stay `omn-bar`.
- Added `packages.omn-shell` as a `symlinkJoin` of the three binaries, so one install brings the
  bar, dock and settings window together.
- **Source filter.** Kept the single whole-repository `cleanSourceWith`; each package selects its
  crate with `buildAndTestSubdir`. Splitting per crate would vendor the workspace twice for a
  three-crate workspace and was not worth the duplication.
- **Wrapper PATH.** The wrapper still sets only `LD_LIBRARY_PATH`; compositor CLIs (`niri`,
  `mmsg`, `hyprctl`) stay on the session's `PATH` so a missing backend still reports itself.
- Done when check: `nix build .#omn-dock .#omn-shell .#omn-bar .#omn-settings` is green in this
  commit; the packaged binary and `./target/debug/omn-dock` share the same source and lock. The
  live `nix run .#omn-dock` draw on a stock niri session and the parity run remain **to confirm**
  at step 9, since no live session was started here.

Depends on: steps 1, 4 and 5.

### [ ] Step 7 — Tune against 30 apps

- A full row of 30 entries as the AGS reference ships it: 28 pinned apps plus two extra items
  (`design/2026-12-11-dock-spike.md:329-332`). If the Settings and Cookies question below is
  settled the other way, two more apps stand in so the geometry is still measured at 30.
- Re-measure with a real pointer, not the internal sweep: entry, sticky exit (the 120 ms grace
  after the pointer leaves), rest-to-rest, one and two displays, with the hover label on and off.
  Close `TODO(tune)` (`crates/omn-dock/src/dock/mod.rs:56`).
- Re-check the glass and blur variants on a full row, and the row width against a small display.
- Record paired, alternating runs on a `--profile perf` build, in a dated design note, and derive
  the shipped defaults from them.

Done when: the numbers for a 30-entry row are in `design/`, the shipped defaults match them, the
resting surface is still 0.00 % CPU, and the dock holds 60 fps while the row is under the pointer.

Depends on: steps 2 and 4.

### [ ] Step 8 — Other window managers

- Mango: `mmsg watch all-clients`, `mmsg dispatch focusid client,<id>` and
  `mmsg dispatch killclient client,<id>` — no polling and no `wlrctl`; see
  [Mango](#mango).
- Hyprland: `hyprctl clients -j`, a focus and a close dispatch chosen by dialect, and the
  `openwindow`/`closewindow`/`activewindow`/`urgent` events; see [Hyprland](#hyprland).
- The detector picks the backend with `OMN_WM` unset; see [Detection](#detection).

Done when: one session on each compositor runs the dock through launch, focus, close, the popup
and the hover label; no stream is left running while the dock is hidden; no backend shells out on
the UI thread.

Depends on: step 3.

### [ ] Step 9 — Parity gate and hand-off

- A side-by-side run with `omn-dock-ags` on a 30-app niri session, with a checklist of visible
  behaviour: the curve, the sticky exit, dots, the hover label, the popup, pin persistence, the
  fills, the control command, and the monitor/auto-hide behaviour if those decisions land.
- File the checklist and screenshots in `design/`; update `README.md` and `AGENTS.md` to describe
  the dock as shipped, not as a spike.

Done when: the checklist is filed with its captures; every remaining box above is either ticked or
moved to [Not yet decided](#not-yet-decided) with a reason; and the owner has decided whether the
AGS dock retires.

Depends on: steps 6, 7 and 8.

## Later: bar work

Queued after the dock steps; the detailed notes stay in [`TODO.md`](../TODO.md). The combined order
is:

- **Clean shutdown on SIGINT/SIGTERM.** `omn-bar` does not exit when it receives `SIGINT` or
  `SIGTERM`; make it close its windows and provider threads and exit with a clean status.
- **Orphan `omn-bar.sock` after `SIGKILL`.** Make a stale socket left by a killed process never
  block the next start-up (bind, unlink or retry).
- **Preview code in release builds.** Evaluate compiling `bar::previews`, `runtime::headless` and
  module preview scenes behind a Cargo feature or development-only build.
- **Rune pin.** Bump `rune` and all nine `[patch.crates-io]` entries together when upstream fixes
  the non-compiling `8fd139591` commit, gating each bump with `cargo check`.
- **Hide and show.** Skip the fade wait under reduced motion, check wlroots and KDE, and support
  hiding only the focused display's bar (today the socket moves every display together).
- **Fractional scale.** Confirm on a 1.5× output that the 38 pt bar reserves 57 device pixels and
  windows line up exactly.
- **Compositors.** One pass on a wlroots compositor and KDE; add Hyprland and MangoWC IPC backends
  for workspace lines, focused title and urgent marks, plus compositor detection at start-up.
- **Two bars.** Decide how a second bar reserving the top edge is handled (today bars stack).
- **Development-build consumption.** Measure the checkout's debug/`nix develop` bar CPU over 10 s
  and its sampling bursts against the packaged 12.7 % baseline before investigating further.
- **Later features.** GPU wheel meter; right-click empty-bar settings popup; rich tooltips;
  configurable font; one shared i18n table; source/executable releases for other distributions.

## Window manager support

The dock needs four things from a compositor: the open windows with an app id and a handle, a way
to focus one, a way to close one, and a change feed. The AGS dock's `lib/wm/` is the reference for
the shape, and it is deliberately small: `listWindows`, `focusWindow`, `closeWindow`,
`subscribe` (`lib/wm/adapter.ts:9-15`), one event type with `window-added`/`window-removed`
(`lib/wm/types.ts:6`), and a window record of `id`, `appId`, `title`, `focused`, `pid`
(`lib/wm/types.ts:9-18`) — no urgency and no workspace in that layer today.

### Detection

The order is explicit override first, then a compositor's own signal, then the desktop name. Only
environment variables and one `stat` per candidate socket are involved: no socket probing, no
process scan, no compositor command at start-up. The AGS detector reads only the environment
(`lib/wm/detector.ts:9-34`), and that is why start-up stays cheap and the tests need no session.

1. `OMN_WM=niri|hypr|mango|none`. It wins over everything, so a user can force a backend and a
   test can pin one. An unknown value warns once and falls through to the signals.
2. The compositor's own variable, validated with `stat`, so a stale value from a compositor that
   is gone does not win:
   - `NIRI_SOCKET` — niri sets it to the path of its IPC socket for the processes it starts
     (`src/main.rs:199`; the name is `niri_ipc::socket::SOCKET_PATH_ENV`). It is a path: `stat`
     it.
   - `MANGO_INSTANCE_SIGNATURE` — Mango sets it to its IPC socket path once the socket is bound
     and unsets it on clean-up (`src/ipc/ipc.c:1421`, `:542`). It is a path: `stat` it.
   - `HYPRLAND_INSTANCE_SIGNATURE` — the signature, not a path. Build
     `$XDG_RUNTIME_DIR/hypr/<signature>/.socket2.sock` and `stat` that.
   - Compare exact variable names. Never match a `HYPR*` prefix: `HYPRLAND_PLUGINS` and
     `HYPRSHOT_DIR` also show up in niri and Mango sessions (**observed on one install**,
     2026-12-14) and would mis-detect them as Hyprland.
3. `XDG_CURRENT_DESKTOP`, then `XDG_SESSION_DESKTOP` and `DESKTOP_SESSION`, lowercased substring
   match: niri sets `XDG_CURRENT_DESKTOP=niri` (`src/main.rs:94`), Mango sets `mango`
   (`src/main.c:466`), Hyprland's name is `Hyprland`.
4. Nothing matches: the `NoWm` backend. The dock starts as a launcher only — pinned apps launch,
   no running dots, no popup windows — and prints **one** warning on stderr, never one per frame.
   A compositor whose signal exists but whose connection fails gives the same launcher-only dock,
   with one warning naming the compositor it tried; a niri backend keeps retrying, so a transient
   IPC outage recovers without a restart.

**Crossed signals.** Two variables can validate at once: a Mango session started from a niri
session inherits `NIRI_SOCKET` if niri exported it and its socket outlives it, and a nested
Hyprland can do the same. Two options, and the owner picks one:

- **(a) Fixed order, warn once.** Check in a fixed order (Hyprland, niri, Mango) and accept the
  first that validates; when a second one also validates, print one warning naming both. Simple,
  predictable, and `OMN_WM` is the documented escape. **Picked by the owner, 2026-12-14.**
- **(b) Ambiguity is an error.** If more than one validates, print one warning, fall back to the
  desktop name, and end in `NoWm` when that is no better. Safer against a stale socket, but it
  makes a working nested session fail for a reason the user did not cause.

The code follows (a), and `OMN_WM` overrides either way.

Tests inject a map of variables plus the set of paths that exist; the detector takes them as
arguments instead of reading the process environment, so every case below runs with no session:

| Case | Injected | Expect |
| --- | --- | --- |
| niri | `NIRI_SOCKET=/run/user/1000/niri.wayland-1.1759.sock` exists | niri |
| Mango | `MANGO_INSTANCE_SIGNATURE=/run/user/1000/mango-1716.sock` exists | Mango |
| Hyprland | signature `0123456789abcdef…_1700000000_123456789`, socket path must exist | Hyprland |
| crossed | niri and Mango both valid | the fixed order's winner, one warning |
| stale | `NIRI_SOCKET` set, path missing, `XDG_CURRENT_DESKTOP=Hyprland` | Hyprland |
| stale, no desktop name | path missing, nothing else | `NoWm`, one warning |
| unknown override | `OMN_WM=mangowc` | one warning, then the signals decide |
| override wins | `OMN_WM=none` with every signal valid | `NoWm`, no warning |
| nothing set | empty map | `NoWm`, one warning |

### The trait

```rust
pub struct Window {
    pub id: String,      // handle for focus/close: niri id, Mango id, Hyprland 0x…
    pub app_id: String,
    pub title: String,
    pub focused: bool,
    pub urgent: bool,
    pub output: Option<String>,
}

pub enum WmEvent { Opened, Closed, Focused, Urgency(bool), Snapshot }

pub trait Wm {
    fn windows(&self) -> Vec<Window>;
    fn focus(&self, id: &str) -> bool;
    fn close(&self, id: &str) -> bool;
    fn subscribe(&self, on_event: Box<dyn Fn(WmEvent) + Send>);
}
```

- `id` is a string because the three backends disagree on its type: niri and Mango use an integer,
  Hyprland an `0x…` address. Compare it as a string and never parse it back into an address.
- `Snapshot` exists because Mango's feed replaces the whole list and niri's `WindowsChanged` can
  too; a stream that only emitted deltas would need a resynchronise path of its own.
- `NoWm` returns an empty list, refuses both actions and ignores `subscribe`; the UI needs no
  branch for "there is no compositor".
- `Fake` records calls and replays events. Every test uses it, never `niri msg`, `mmsg` or
  `hyprctl`.
- `urgent` and `output` are in the record from the start because niri and Mango report both in the
  same snapshot; a dock that does not draw them yet simply ignores them.

### What each compositor reports

The three backends are normalised to the record above. This is the mapping, and it is the whole of
the backend-specific knowledge:

| Field | niri (**read in source**, `niri-ipc/src/lib.rs:1297`) | Mango (**read in source**, `src/ipc/ipc.c:578`) | Hyprland (**read in source**, wiki `content/ipc/_index.md:59`, `hyprctl clients -j` — **observed on one install**) |
| --- | --- | --- | --- |
| `id` | `id: u64` (`:1305`) | `id` (number) | `address`, `0x…` |
| `app_id` | `app_id: Option<String>` (`:1309`) | `appid` | `class` |
| `title` | `title: Option<String>` | `title` | `title` |
| `focused` | `is_focused` (`:1320`) | `is_focused` | no explicit field in `clients -j`; `focusHistoryID == 0` is the candidate — **to confirm** |
| `urgent` | `is_urgent` (`:1326`) | `is_urgent` | no field; only the `urgent` event, so it starts false and follows events |
| `output` | `workspace_id` only (`:1316`); the output name needs the outputs list — **to confirm** the cheapest join | `monitor` (name) | `monitor` (an index, not a name) — **to confirm** the name lookup |
| extra | `pid`, `is_floating`, `layout` | `pid`, `tags`, `is_visible`, `is_fullscreen`, `is_floating`, `is_scratchpad`, `foreign_toplevel_id` | `pid`, `workspace`, `stableId` — **to confirm** `stableId` is stable across a session |

Recommended today: `id`, `app_id`, `title`, `focused`, `urgent`, `output`. Deferred until a visible
feature needs them: tags/workspaces (a per-workspace popup), `pid` (only if an app needs to be
grouped by process), and anything toplevel-specific.

### niri

- Snapshot: `niri msg --json windows`. Feed: `niri msg --json event-stream`.
- Focus and close: `niri msg action focus-window --id <id>`, `niri msg action close-window --id
  <id>`.
- Focus and urgency arrive as their own events; a window on another workspace is still on the
  list, which is what the popup wants.

### Mango

`mmsg` is the IPC client, and it is the one to use: it speaks JSON over the compositor's socket
(`mmsg/mmsg.1.in:10`) and offers both a snapshot and a stream.

- **Feed: `mmsg watch all-clients`, no polling and no `wlrctl`.** On subscribe the compositor
  pushes the whole `{"clients":[…]}` object, and it writes the whole object again on every client
  change — there are no per-window events (**read in source**: the initial push when the watch is
  registered, `src/ipc/ipc.c:1070-1133`; the repeated full snapshot, `:1297-1319`, driven by
  `handle_print_status` at `:492`). Read one JSON object per line, project it into the record, and
  emit `Snapshot` only when the projected list differs from the last one. Reconnect with a growing
  wait when the pipe ends, and kill the child on drop.
- **Focus: `mmsg dispatch focusid client,<id>`.** `focusid` maps to `focus_by_id`
  (`src/config/binding_parse.c:534`), which calls `client_active`, and the dispatcher resolves
  `client,<id>` to the client before the call (`src/ipc/ipc.c:918-976`; `client_by_id` scans every
  client, visible or not, `:72-79`). `client_active` switches to the client's first tag when the
  window is on a hidden one, unminimises it, and focuses it (`src/manage/client.c:3215-3250`). That
  is the behaviour a dock click wants; note that it ignores `focus_cross_tag` (which only steers
  directional focus, `src/dispatch/bind.c:249-306`).
- **Close: `mmsg dispatch killclient client,<id>`.** `killclient` is the close behind `SUPER+q`
  (`assets/config.conf:202`) and it reads the same `client,<id>` (`src/ipc/ipc.c:918-976`,
  `src/dispatch/bind.c:719-730`). It closes politely; the force variant is not what a dock should
  send.
- **Open question, tags.** Mango's own config has `focus_on_activate=1` and `focus_cross_tag=0`
  (`assets/config.conf:121`, `:129`), and `client_active` switches tags regardless. So a click can
  move the user to another tag. Whether the dock wants that, or refuses and warns, is **to
  confirm** against the owner's workflow.
- **Alternative, not chosen: the wlr protocol.** Mango publishes `foreign_toplevel_id` per client
  (`src/ipc/ipc.c:583`), the same identifier the `zwlr_foreign_toplevel_manager_v1` handle carries,
  so the two views can be joined and focus/close sent over the protocol instead of spawning
  `mmsg`. It removes the subprocess and the JSON reader; it adds a Wayland client and a second
  source of truth for the same list. Compare the two when the backend lands; nothing here decides
  it.

### Hyprland

Hyprland 0.57.2 on this desktop runs the Lua config provider: `hyprctl status` reports
`configProvider: lua` and `backend: drm` (**observed on one install**, 2026-12-14). Both dispatch
dialects work there (**observed on one install**, 2026-12-14):

- classic: `hyprctl dispatch focuswindow address:0x55d…` returns `ok`; the classic close
  (`dispatch closewindow address:0x…`) is **to confirm** — it was not run, only the Lua close was;
- Lua: `hyprctl dispatch 'hl.dsp.focus({ window = "address:0x55d…" })'` and
  `hyprctl dispatch 'hl.dsp.window.close({ window = "address:0x55d…" })'` return `ok`. The Lua
  forms are the documented ones: `hl.dsp.focus({ window })` (`dispatchers.md:66`) and
  `hl.dsp.window.close({ window? })` (`dispatchers.md:101`), with `window` a selector that
  defaults to the active window (`:44`).

So the dialect is a property of the configuration in use, not of the version: a release accepts
both because the classic names are still accepted, and a user can switch provider at runtime
(`using-hyprctl.md:66`: a full reset "allows switching to/from Lua/hyprlang").

- **Pick the dialect by asking the compositor, in this order:** (a) `hyprctl status` and read
  `configProvider` — the cheapest and the most direct (**observed on one install**); (b) if that
  key is absent, whether `hyprctl eval` exists; (c) otherwise send the dialect and fall back on the
  error. Cache the answer for the session; re-ask on a config reload.
- `OMN_HYPR_DISPATCH=classic|lua` overrides the probe, for the release where neither probe answers.
- **Interpolation is the security boundary.** The address comes from `clients -j` or from an event,
  and only a validated `^0x[0-9a-fA-F]+$` is ever spliced into a dispatch string. Never
  interpolate `class` or `title`, and never build the command by formatting a whole selector the
  compositor gave us.
- **Selectors:** `address:0x…` and `stableid:…` (`selectors.md:33-34`). `stableid` would survive an
  address change; whether it does is **to confirm**.
- **Events** on `$XDG_RUNTIME_DIR/hypr/<signature>/.socket2.sock`, `EVENT>>DATA` per line, sent
  live to every client (`content/ipc/_index.md:25-31`): `openwindow`
  (`ADDRESS,WORKSPACE,CLASS,TITLE`), `closewindow` (`ADDRESS`), `activewindow`
  (`CLASS,TITLE`), `activewindowv2` (`ADDRESS`), `urgent` (`ADDRESS`)
  (`content/ipc/_index.md:42-43`, `:59-60`, `:68`). Note that `activewindowv2` prints the address
  without `0x` while `clients -j` includes it (**observed on one install**, 2026-12-14): normalise
  before comparing. Events carry no per-window detail, so a stream-only backend cannot fill
  `title` and `app_id` — refresh those through `clients -j`, debounced.
- **Do not hold the request socket open.** Hyprland evaluates those connections synchronously and
  freezes until a five-second timeout while one is open (`content/ipc/_index.md:22`); a watcher
  belongs on socket2.
- **Alternative, not chosen: `zwlr_foreign_toplevel_manager_v1`.** The manager is exposed here (see
  [Protocols](#protocols-and-why-the-cli-comes-first)), and its handle carries `activated`, `title`,
  `app_id` plus the `activate` and `close` requests — the whole contract with no subprocess and no
  JSON. Costs: Rune's overlay API exposes no `wl_display` to bind a global against (**to confirm**
  against the pinned rev), the list has to be cached and refreshed from events, and Hyprland's own
  `hyprland_toplevel_*` managers do more but are not portable. Compare it when the backend lands;
  nothing here decides it.

### Pinned list against windows

The join between a pinned entry and a running window is the `.desktop` entry, never the pinned
string alone: `StartupWMClass` when it is set, the `.desktop` file name otherwise, compared
case-insensitively with the window's app id. AGS does `w.appId === appId`
(`lib/dock-state.ts:191`, `:200-201`), which is why an entry named `LocalSend` never matches a
window reporting `localsend_app` (**observed on one install**, 2026-12-14). The join is one
function, used by the dot, the popup, click and the hover label, so a fix cannot land in one of them
only.

### Protocols, and why the CLI comes first

Two Wayland protocols expose other clients' toplevels, and the difference decides what a dock can
do with them:

- `ext_foreign_toplevel_list_v1` is read-only. Its handle has `title`, `app_id`, `identifier`,
  `done` and `closed`, and no request but `destroy`; the manager only has `stop` and `destroy`
  (`staging/ext-foreign-toplevel-list/ext-foreign-toplevel-list-v1.xml` in wayland-protocols). A
  stable identifier and a list, but no focus and no close.
- `zwlr_foreign_toplevel_manager_v1` adds `state` (activated, maximized, minimized, fullscreen),
  `output`, and the `activate`/`close` requests — everything the dock needs.

Measured with `wayland-info` on this desktop (**observed on one install**, 2026-12-14): niri, Mango
and Hyprland 0.57.2 each expose `ext_foreign_toplevel_list_v1` at version 1 and
`zwlr_foreign_toplevel_manager_v1` at version 3. Hyprland additionally exposes
`hyprland_toplevel_mapping_manager_v1` and `hyprland_toplevel_export_manager_v1`, which are
Hyprland-only and therefore not the portable path.

So a protocol client would give focus and close on all three without spawning anything. It is not
the first step because Rune's overlay API hands the app an `App` and overlays, not the `wl_display`
the surface lives on, so there is no obvious place to bind globals; check that against the pinned
Rune rev before choosing the protocol path (**to confirm**). The CLI is what the AGS dock uses and
what the bar already uses (`niri msg --json event-stream` in `crates/omn-bar/src/desktop/niri.rs`),
and it is enough for steps 3 and 8. The protocols are the fallback if the subprocess cost on the
event stream shows up in step 7.

### Impact on the bar is a separate pending

`crates/omn-bar/src/desktop/niri.rs` owns the bar's own `niri msg` parser, its `Model` and its
reconnect loop, and it is coupled to niri alone. The dock must not copy that file: the neutral
layer above is its replacement. Moving the bar onto it — workspaces, the focused title, urgent
marks, and then Hyprland and Mango — is its own piece of work and is not one of the steps here. It
stays tracked in `TODO.md` under "other window managers".

## Pending from the spike

These are known gaps in what ships today. Steps 0, 1, 2 and 7 close them; the blur check needs a
live session, at step 7 or the step 9 parity run. Until then they are written here so they are not
mistaken for finished work.

- **The sticky exit is only measured internally.** The input band stays armed for 120 ms after the
  pointer leaves, so a re-entry in the headroom does not restart from rest
  (`crates/omn-dock/src/dock/mod.rs:70-88`). Every number so far comes from the internal sweep;
  no real pointer has crossed the dock. `timing.exit_delay`, `timing.out` and `timing.base_out`
  in `dock.jsonc` are the knobs, and step 7 has to re-measure the grace with a pointer and a
  30-entry row.
- **The sweep cost is a two-display worst case.** 60 fps on both displays and 37.5 % of one core,
  0.00 % idle; the per-frame cost is mostly fixed, so 5 → 30 items costs 1.9x and a 4x wider
  surface. In real use only the dock under the pointer animates and the other display rests, so
  the reported number is not a live one. The sweep also drives both docks at once by design
  (`design/2026-12-11-dock-spike.md:617-650`).
- **Blur has never been seen against a wallpaper.** `style.glass` and `style.blur` paint
  the same fill; blur adds Rune's `ext_background_effect_v1` request, and niri only applies it to a
  namespace whose `layer-rule` sets `blur true`. The rule for `omn-dock` is documented and **not
  applied** (`design/2026-12-11-dock-spike.md:674-701`). A headless frame has no compositor behind
  it, so `dock-glass` and `dock-blur` are byte-identical and prove the fill, not the blur.
- **`TODO(icons)`** in `design/2026-12-11-dock-spike.md:456` — `INK_RATIO` and glyph
  normalisation wait for the real icon pass.
- **`TODO(tune)`** in `crates/omn-dock/src/dock/mod.rs:56` — the "99 % in 150 ms" entry figure is
  AGS's curve, not a measurement of this dock.

## Not yet decided

Decisions the owner takes, not work an agent picks up on its own. The monitor, auto-hide,
settings and control-socket decisions are now recorded in the steps above; this section keeps only
the open coexistence note and the earlier option record.

- **Monitors — decided and landed.** `monitors: { mode: all | selected, selected: [...] }` is shared
  by `dock.jsonc` and the bar's `settings.jsonc`; names are matched exactly against
  `Display.name` (case-sensitive), unnamed displays are omitted under `selected` with one warning,
  and new displays need a restart (no hot-plug of surfaces). `omn-settings` edits both files.
- **`autoHide` — decided and landed.** `autoHide.enabled` (default `false`) and `autoHide.delay`
  (ms, 0..=5000, default 500) collapse the dock to a transparent 6 pt trigger strip; manual
  `omn-dock hide` is a separate persistent flag. The hidden dock drops its reserved zone.
- **Settings and Cookies — decided.** The shared `omn-settings` window replaces the AGS monitor
  setup item (and adds the bar's thick-borders and language controls); the dock opens it from the
  cog icon by the separator or Ctrl+message. No Cookies equivalent is carried over, and the
  plain message press is reserved inert for a future `About OMN`.
- **The control command — decided and landed.** `omn-dock show|hide|toggle|status` on
  `$OMN_DOCK_SOCKET` / `$XDG_RUNTIME_DIR/omn-dock.sock`; see step 5.
- **Crossed signals in detection — decided (a).** The code follows the fixed order with one
  warning naming every validated compositor; `OMN_WM` overrides.
- **Coexistence with `omn-dock-ags`.** The owner will retire `omn-dock-ags` when the Rune dock is
  ready; it does not block the work here, and the side-by-side comparison belongs to step 9.

## Keeping this file honest

- A commit that closes a step ticks that step's box in this file, in the same commit.
- A commit that satisfies one of a step's "Done when" checks says which one in its message.
- A gap that turns out to need its own work gets a line under "Not yet decided" or a new step, not
  a silent edit to a finished one.
- A claim about a compositor either carries its evidence mark or says **to confirm**. An
  observation from one install is never rewritten as a guarantee.
- `TODO.md` points here; it does not repeat the steps.
