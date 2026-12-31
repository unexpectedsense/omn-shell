# AGENTS.md

Working notes for agents in this repository. `README.md` is the user-facing reference; this file
covers how to build, test and change the components safely.

## What this is

This repository is `omn-shell`, and today it hosts three components plus two shared crates.
`omn-bar` is a frosted top bar for the niri Wayland compositor, drawn with Rune: one
`wlr-layer-shell` surface per display, anchored to the top edge and reserving its height. It owns
the workspace line, window title, clock, network, sound, battery and control centre, plus the
items `items.jsonc` adds. `omn-dock` is a bottom dock for the same compositor: one surface per
display, a centred pill that magnifies under the pointer and draws the pinned apps' icons, the
synthetic separator, cog settings icon and message, and the unpinned running apps after them,
with monitor masking, manual visibility and clock-driven auto-hide. `omn-settings-app` is the shared
settings window: the
`Dock` page edits the monitor selection in both files and `dots.show`/`tooltip.enabled`/
`theme`/`style.glass`/`effects.dock` in `dock.jsonc`; the `Bar` page edits `thick_borders`,
`language`, `theme`/`style.glass`/`effects.bar`/`effects.popups` in `settings.jsonc` (also in the
bar's control centre); the `Bluetooth` page edits `bluetooth.downloads_dir` and `bluetooth.opener`
in `settings.jsonc`; the `Effects` page edits the three `effects` surfaces and the named profile
library; and a single save worker preflights and rewrites the two component files and the profile
file atomically with rollback.

- Rust 2024; `rust-toolchain.toml` pins 1.99.1.
- Runtime dependencies are `rune`, `serde_json` and `zbus` (the bar additionally pulls in the
  shared `omn-theme`/`omn-config`; the dock and settings use Rune's window and overlay APIs).
- `rune` is pinned in `Cargo.toml`; the nine `[patch.crates-io]` entries must move with it. The
  next upstream commit (`8fd139591`) does not compile (duplicate `Gradient` re-export).

## Build, run and test

```sh
nix develop       # runtime libraries (Wayland, GL/EGL, Vulkan, fontconfig) + toolchain
cargo build -p omn-bar   # ./target/debug/omn-bar
cargo build -p omn-dock  # ./target/debug/omn-dock
cargo build -p omn-settings-app # ./target/debug/omn-settings-app
cargo test --workspace   # fast once built; the whole suite must pass
nix build .#omn-bar .#omn-dock .#omn-settings-app
nix build .#omn-shell    # symlinkJoin with all three binaries
```

- A plain `cargo` build needs the `nix develop` environment for its runtime libraries.
- The bar runs windowless: start it, stop it with `Ctrl+C` or `pkill -x omn-bar`.
- The dock runs windowless too: start it, stop it with `Ctrl+C` or `pkill -x omn-dock`.
- `omn-settings-app` opens one ordinary toplevel window; a second invocation focuses the running one
  through its activation socket (`omn-settings-app focus` is the explicit client verb).
- Launch the binary you just built (`./target/debug/omn-bar`, `./target/debug/omn-dock`,
  `./target/debug/omn-settings-app`) directly. A packaged copy from the Nix store or the desktop shell
  may be a different build, and two bars (or two docks) stack.
- `./target/debug/omn-bar status|show|hide|toggle` and
  `./target/debug/omn-dock status|show|hide|toggle` talk to the running component over
  `$OMN_BAR_SOCKET`/`$OMN_DOCK_SOCKET` (else `$XDG_RUNTIME_DIR/omn-<component>.sock`) and print
  `shown`/`hidden`; use `status` to confirm a restart. The dock's `toggle` and `status` use the
  effective aggregate across displays. `omn-settings-app focus` uses `$OMN_SETTINGS_SOCKET` or
  `$XDG_RUNTIME_DIR/omn-settings.sock`.

## Layout

The repository is a Cargo workspace: the root manifest holds the shared dependencies and one
`[patch]` table, and `crates/` holds five members: the shared crates `omn-theme` and `omn-config`,
and the binaries `omn-bar`, `omn-dock` and `omn-settings-app`. The bar's layer rule and its allowlist
live in `docs/architecture.md`; `crates/omn-bar/tests/architecture.rs` enforces them. In short:
`runtime -> bar -> modules -> (ui, desktop) -> (theme, i18n)`. `crates/omn-dock/tests/layers.rs`
enforces the dock's `dock`/`runtime` split and checks that the shared crates never name a
component.

- `crates/omn-theme/src/` — `lib.rs`, `jsonc.rs`, `palette.rs`: the JSONC reader and the palette
  file's loader, writer and tokens, plus `Color` and `oklcha` re-exported from `rune`. The bar's
  `theme/jsonc.rs` and `theme/palette.rs` are shims over it, so call sites keep their paths.
- `crates/omn-config/src/` — `lib.rs`, `edit.rs` (the surgical JSONC leaf editor), `files.rs`
  (atomic writes and read-or-default), `defaults.rs` (canonical bar/dock default texts, also used
  by `omn-settings-app`), `monitors.rs` (`Monitors`/`Mode` parse, match, warnings), `bluetooth.rs`
  (`bluetooth.downloads_dir`/`opener` parse, validation, shell-free command splitting and `~`
  path resolution) and `lang.rs` (catalog folder path, `meta` reading and `auto`-first choices).
  It never names a component.
- `crates/omn-bar/src/main.rs` — the entry point: crate docs, the module list, `fn main` and the
  crate-root re-exports (`Bar`, `SURFACE`, `WINDOW_H`, `Clock`, `epoch_ms`).
- `crates/omn-bar/src/bar/` — the bar itself: `mod.rs` (state, `Setup`, `init`, popups, `poll`),
  `view.rs` (the left/centre/right regions and the frame), `widgets.rs` (buttons, items, workspace
  lines, `items_setup`), `layout.rs` (measurements and text styles), `clock.rs` (the wall clock),
  `center_group.rs` and `control_center.rs` (the centre pill and the control popup, whose
  header's cog launches `omn-settings-app`), `settings_icon.rs` (that Rune-drawn Lucide cog),
  `motion.rs` (the fade/lift), `previews.rs` and `tests.rs`.
- `crates/omn-bar/src/runtime/` — the wiring: `mod.rs` (`run`, configuration, overlays, providers),
  `overlays.rs`, `providers.rs`, `headless.rs`, `config_watch.rs`, and `ipc/` (`mod.rs`,
  `protocol.rs`, `server.rs`, `client.rs`) for the control socket.
- `crates/omn-bar/src/modules/` — one entry per feature (`audio.rs`, `battery.rs`,
  `bluetooth/`, `icons.rs`, `items.rs`, `network.rs`, `usage.rs`), each with its own files beside it:
  - `network/` — `backend.rs`, `nm.rs`, `panel.rs`, `provider.rs`, `config.rs`, `previews.rs`;
  - `audio/` — `backend.rs`, `panel.rs`, `provider.rs`, `config.rs`, `previews.rs`;
  - `bluetooth/` — `mod.rs`, `icon.rs`, `icons.rs`, `panel.rs`, `provider.rs`, `previews.rs`,
    `service/` (`mod.rs`, `model.rs`, `backend.rs`, `bluez.rs`, `signals.rs`, `agent.rs`,
    `obex.rs`, `fake.rs`, `state.rs`, `commands.rs`; no Rune imports) and `view/` (`mod.rs`,
    `header.rs`, `devices.rs`, `transfers.rs`, `menu.rs`, `dialogs.rs`);
  - `battery/` — `config.rs`, `previews.rs`; `icons/` — `device_icon.rs`, `volume_icon.rs`,
    `previews.rs`; `items/` — `config.rs`, `drawing.rs`;
  - `usage/service/` — `backend.rs`, `provider.rs`; `usage/view/` — `mod.rs`, `wheel/`
    (`mod.rs`, `state.rs`, `view.rs`, `colors.rs`, `tests.rs`); plus `previews.rs`.
- `crates/omn-bar/src/desktop/` — `niri.rs` (event stream and `Model`), `apps.rs` (launcher and
  icon lookup).
- `crates/omn-bar/src/ui/` — `panel.rs`, `slider.rs`, `toggle.rs`, `previews.rs`: component-neutral
  widgets.
- `crates/omn-bar/src/theme/` — `palette.rs` and `jsonc.rs` (shims over `omn-theme`) and
  `settings.rs` (the bar's own file) and `effects.rs` (the bar backend resolve, tint/border/radius
  rules, card material/underlay and surface JSON); `crates/omn-bar/src/i18n.rs` — message keys and
  catalogs.
- `crates/omn-dock/src/main.rs` — crate docs;
  `crates/omn-dock/src/apps/` — `mod.rs` (pins, `Entry`, `resolve`, the window join), `desktop.rs`
  (the `.desktop` reader and search order), `icons.rs` (theme from `settings.ini`/GSettings,
  `Inherits`, `index.theme` directories, size probing),
  `launch.rs` (the `Exec` parser, `Action` and the launcher), `running.rs` (the catalog and the
  unpinned row), `pins.rs` (the `Pins` trait and the in-place `pinnedApps` edit), `migrate.rs`
  (`--migrate-ags`), `fixtures.rs` (the embedded fixture apps);
  `crates/omn-dock/src/dock/` — `mod.rs` (geometry, curve, timing, `set_state`, the press/separator
  routing and the auto-hide state), `view.rs` (the pill, the row, the separator/cog settings
  icon/label message, the dots, the trigger strip and the label), `layout.rs` (app slots plus the
  synthetic separator, settings icon and message slots, magnification and worst-case surface),
  `settings_icon.rs` (the Rune-drawn Lucide cog), `menu.rs` (the window menu's state,
  placement and view), `config.rs` (`dock.jsonc`: path, parse, write-on-first-run, watcher stamp,
  `effects.dock` and legacy mapping), `icons.rs` (the cached decodes), `theme.rs` (the dock's colour
  rules on the shared `Color`),
  `previews.rs`, tests and motion gates;
  `crates/omn-dock/src/visibility.rs` — the pure per-display visibility gates (`effective`,
  `Gate`, auto-hide deadline) and the `Link` trait;
  `crates/omn-dock/src/runtime/` — `mod.rs` (one bottom overlay and one menu overlay per display,
  the watcher, control socket wiring), `control.rs` (the dock control socket/protocol/client mode),
  `menu.rs` (one display's menu overlay), `row.rs` (the row hub: the one push, the layout, the
  visibility/monitors state and the menu close rules), `pins.rs` (the `dock.jsonc` pin board);
  `crates/omn-dock/src/wm/` — `mod.rs` (the trait, `Window`, `WmEvent`, `Selection` and the
  headless gate), `detect.rs` (environment only), `no_wm.rs`, `fake.rs`, and
  `niri/{mod,parse,stream}.rs` (the cache, the JSON parsers and the `niri msg` stream).
- `crates/omn-settings-app/src/` — `main.rs` (client mode, window/focus setup, activation socket),
  `socket.rs` (single-instance `focus` socket), `app.rs` (page state, monitor rows, language
  choices, effect surfaces and profile actions, completion/external refresh and the action queue),
  `view.rs` (the glass Control Center layout, the Bar, Dock, Bluetooth and Effects pages and
  accessibility names),
  `theme.rs` (light/dark slate palette, optional sidebar palette and radii), `icons.rs` (Rune-drawn
  sidebar, checkbox, radio and close glyphs), `worker.rs` (generation-numbered save jobs, ordered
  multi-file preflight transaction with rollback, profile library IO and the 2 s watcher over all
  three files), `previews.rs` (headless scenes including the Effects page).
- `docs/superpowers/plans/` — plans; `design/` — design notes; `docs/architecture.md` — the layer
  rule; `docs/dock-roadmap.md` — the dock's steps (the only tracker for that work);
  `crates/omn-bar/snapshots/` — committed reference captures, never re-rendered by dock work;
  `crates/omn-dock/snapshots/` — the dock's captures and their `SHA256SUMS`, regenerated with
  `UPDATE=1 scripts/verify-dock-snapshots.sh` after a visual change;
  `crates/omn-bar/tests/fixtures/` — real tool output for parsers;
  `crates/omn-dock/tests/fixtures/` — the `icons/` SVGs the fixture apps embed, and the invented
  `niri-windows.json`, `niri-workspaces.json` and `niri-events.jsonl` snapshots.
- The remaining giants to split next: `network/panel.rs`, `audio/panel.rs` and
  `network/provider.rs`, with `audio/provider.rs` next.
- `unx-annotations/` is gitignored: local notes, never committed.

## The dock

- `docs/dock-roadmap.md` is the only tracker for dock work: steps 0–9, each with its box.
  A commit that closes a step ticks that box in the same commit; `TODO.md` only points there.
- The dock is a binary crate like the bar. It must not import from `omn-bar`, and the bar must
  not depend on the dock: anything both need moves to a shared workspace crate under `crates/`
  (`omn-theme` is the first).
- Every compositor call goes behind `wm::Wm`: the detector reads environment variables only,
  validates them with `stat`, `NoWm` is a real backend, and tests drive `Fake`. Never run
  `niri msg`, `mmsg` or `hyprctl` against the live session in a test.
- A press computes one `Action` and queues it: focus and close go to `wm::Wm`, a launch to a
  short-lived thread. The pin toggle is the one file write on a press path — one read of
  `dock.jsonc` plus one atomic rewrite of the `pinnedApps` array — and nothing else on a press
  touches a file.
- The window menu is a snapshot taken at open: it never reads a file, and a focus mark updates in
  place while any other change closes it. The row hub (`runtime/row.rs`) owns the one push: a pin
  change and a window event each land there, and every dock and menu is fed from that push.
- A right press freezes the row's magnification and hides the hover label for as long as the card
  is up; every close reaches the dock through its handle and applies the pointer input it held
  back. The card's left edge sits on the icon's, flipping to its right edge at the screen's edge,
  and its tail floats above the icon's magnified top, not a rest-height one. Holding Ctrl freezes
  magnification at the rest layout while left and right presses keep working on the rest slots
  (the menu anchors to the rest icon); releasing Ctrl restores the curve. The dock takes
  `KeyPolicy::Exclusive` keyboard focus on pointer enter and releases it on leave because Wayland
  only delivers modifier state to the focused surface; `on_key` with `modifier_keys` handles
  Ctrl presses and releases without waiting for pointer motion.
- The dock's separator is a synthetic slot between the pins and the dynamic running apps; it is
  always present, never takes an app slot index. A Rune-drawn Lucide cog settings icon on a
  translucent rounded tile sits immediately to its right as the first item after the rule.
  `separator.label` (default empty, so no message text shows) follows the icon when there are no
  dynamic apps. Plain and Ctrl presses on the icon and Ctrl+press
  on the message queue `omn-settings-app` through the launcher; the rule and a plain message press are
  inert. The settings icon magnifies like an app icon; the separator and message do not, and the
  bell is evaluated continuously across them and gaps instead of resting the row; only leaving the
  band or holding Ctrl freezes/rests it.
- Dock visibility is `selected && content && !manual_hidden && !auto_hidden`; the hub owns the
  per-display gates, the deadlines and the aggregate `show`/`hide`/`toggle`/`shown` commands.
  Auto-hide runs on the Rune runtime clock (`wake_after`/`poll`) and an idle poll returns false.
- `omn-settings-app` is a binary crate too and must not be imported by the bar or the dock. Its press
  handlers only update displayed state, bump the generation and send a job; the save worker does
  every read, preflight, atomic rewrite and rollback, and the watcher polls the two files every 2 s.
- The AGS dock is the reference for behaviour, not code to copy: its geometry, curve and
  interaction are recorded in `design/2026-12-11-dock-spike.md` and the roadmap.
- `scripts/verify-dock-snapshots.sh` covers the dock's captures only; the bar's verifier and its
  snapshots must stay byte-identical.

## Tests

- Tests are inline `#[cfg(test)]` modules; parser fixtures live in `crates/omn-bar/tests/fixtures/`.
- `crates/omn-bar/tests/architecture.rs` is the layer check; its `EXCEPTIONS` list can only shrink.
- Every system call sits behind a trait (`audio::Backend`, `network::Backend`,
  `bluetooth::service::backend::Backend`), so provider tests drive a fake and never run
  `wpctl`/`pactl`, reach NetworkManager or touch real BlueZ/D-Bus. The Bluetooth agent is tested
  through `fake`/`service::agent` and `service::obex` channels and its provider tests use
  `FakeBackend`; never talk to the live system bus or `bluetoothctl` in a test. Panel/preview tests
  render headlessly with `Commands::detached()` or a channel.
- Render tests read the accessibility tree; keep names and ordering when changing the UI.
- Never run state-changing commands (`pactl set-card-profile`, `set-default-sink`, `wpctl
  set-volume`, `nmcli` writes) against the real system in tests. Live checks need explicit
  approval.
- `cargo clippy --all-targets` has pre-existing errors in `crates/omn-bar/src/modules/network/`.
  Do not add new ones in the files you touch.

## Drawing and snapshots

- Icons are Rune `Shape`/`canvas` drawings, not images. Strokes are in points; a glyph's slot is
  its real ink box, not a padded square. The Bluetooth panel's built-in glyphs follow this rule;
  only custom items from `items.jsonc` keep accepting SVG, unchanged.
- After a visual change, regenerate the affected snapshot with the `--scene ... --snap ...`
  command documented for that feature in `README.md`. The Bluetooth panel tests also check that
  `scripts/verify-snapshots.sh` captures every `BLUETOOTH_SCENES` entry.

## Configuration

`~/.config/omynix/apps/omn-bar/*.jsonc`, overridable with `OMN_BAR_*`: colours, battery, network,
sound, apps, items and `settings.jsonc` (`thick_borders`, `language`, `theme` dark/light,
`style.glass`, `bluetooth`, `monitors`). In `colors.jsonc`, top-level keys are the dark overrides
and an optional `"light"` object holds the same keys for light; omitted light keys use built-in
light colours. JSONC; the first run writes defaults; most files reload while the bar runs
(`sound.jsonc` is read at start-up). Invalid values warn and keep the default. `omn-settings-app`
edits `thick_borders`/`language`/`theme`/`style.glass`, `bluetooth.downloads_dir`/
`bluetooth.opener` and the monitor block in `settings.jsonc`, and the monitor block plus
`dots.show`/`tooltip.enabled`/`theme`/`style.glass` in `dock.jsonc`, with targeted edits preserving
comments and unknown keys. The bar's control centre exposes the same border/theme/glass switches
and language selector, sharing a settings handle with the bar and its Wi-Fi, sound and
control-centre cards.

`bluetooth.downloads_dir` (default `~/Downloads/bluetooth`) accepts an absolute path or `~/...` and
is created when missing; completed OBEX transfers move there at completion time with a unique
name (never overwriting an existing file), resolving the live setting so changes apply without
restarting the bar. `bluetooth.opener` (default `nautilus`) is a command line parsed without a
shell (whitespace, single/double quotes and backslash escapes, optional arguments); the folder is
appended as the last argument and launched directly with no `xdg-open` fallback. Invalid values
(empty/relative paths, unbalanced quotes) warn and use the defaults in the bar; the settings app's
Bluetooth page validates both fields and writes them together in one atomic edit.

`~/.config/omynix/apps/omn-dock/dock.jsonc`, overridable with `OMN_DOCK_CONFIG`: `pinnedApps`
(ordered `{ id, cmd? }`, 0..=60; the dock hides only when there is neither a pin nor an open
window), `specialIcon` (app id or class to icon name; case and `.desktop` ignored), `dots.show`
and `tooltip.enabled` (both default `true`), the icon size, the magnification mode and anchor, the
three exit timings, the legacy glass and blur fills, `effects.dock` (mode, opacity, radius, border,
`blur_sigma`, frost), the theme, `monitors` (all/selected plus remembered connector names),
`autoHide` (`enabled`, `delay` 0..=5000 ms) and `separator.label` (default
empty, trimmed, capped at 24 scalars, empty hides only the message), plus the internal sweep. The
bar's `settings.jsonc` carries `effects.bar` and `effects.popups` with the same schema; an
`effects` object wins over legacy `style.glass`/`style.blur` keys. Same contract: JSONC, a
documented default on the first run, out-of-range values clamp, invalid values warn and keep the
default. The anchor and the sweep are start-up only because they size the surface and decide the
poll; newly connected displays need a restart, while selecting another existing display applies
live. Every other key applies live, and a changed pinned list or separator label resizes off the
UI thread. The watcher reads the file, the first run writes the defaults, `omn-settings-app` writes
both config files and the profile library through its save worker (ordered preflight with rollback
on any failure), and the pin toggle is the only file write on a dock press path — one read plus
one atomic rewrite on the press that flips it.

Named effect profiles live in
`~/.config/omynix/apps/omn-settings/effect-profiles.jsonc`, overridable with
`OMN_SETTINGS_PROFILES`: JSONC at version `1`, with `active`, an optional `base` snapshot while
active, and `profiles` entries `{ name, effects }`. Names are trimmed, non-empty and at most 40
Unicode scalar values; duplicates are rejected and deleting the active profile is rejected until
unapplied. Applying captures `base` only on the first apply, writes the profile's effects into
both component files and sets `active`; a second apply keeps the original `base`; unapplying
restores `base` to both files and clears `active`/`base` (a no-op when inactive). Profiles store
effect settings only, never themes or colours. The file is accepted as JSONC, written atomically as
pretty JSON, and watched alongside the component files.

Effect modes are `auto` (compositor blur when Rune reports `window_backdrop_supported`, else dense
opaque fallback), `compositor` (always request the material/backdrop; the compositor may ignore
it), `simulated` (Rune-only themed underlay + `El::backdrop_blur`, never blurs the desktop) and
`opaque` (dense solid tint, no material or backdrop). Capability checks stay behind Rune's API;
never add compositor-specific protocol code to the bar, dock or settings views.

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
- A transparent window with a glass card: request blur per element
  (`.system_material(SystemMaterial::Glass)`), not with `WindowBackdrop::Blur` (it blurs the whole
  surface including the shadow margin and suppresses the card's own shadow). Give the root enough
  transparent padding for the shadow to reach zero before the window edge, and disable niri's
  global window shadow/noise for that app id. See
  `design/2026-12-21-window-shadow-and-blur.md`.
- Performance claims come from paired, alternating runs on a `--profile perf` build; say what a
  headless number leaves out.
- Known exception: the bar's own control-card settings save is written on the press that flips
  it, one small atomic read-modify-rewrite through `omn-config`. The dock's pin toggle is the
  other accepted press-path write. `omn-settings-app` keeps its saves off the UI thread in its worker;
  do not add more file work to a press path.

## Working style

- Do not commit or push unless asked; leave changes in the working tree.
- If a commit is requested, use Conventional Commits scoped to the area: `feat(bar): ...`,
  `fix(network): ...`, `test(sound): ...`. A commit that closes a roadmap step ticks the step's
  box in `docs/dock-roadmap.md` in the same commit.
- Audio decisions live in local notes (ignored).
