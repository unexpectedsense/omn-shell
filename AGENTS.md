# AGENTS.md

Working notes for agents in this repository. `README.md` is the user-facing reference; this file
covers how to build, test and change the components safely.

## What this is

This repository is `omn-shell`, and today it hosts two components. `omn-bar` is a frosted top bar
for the niri Wayland compositor, drawn with Rune: one `wlr-layer-shell` surface per display,
anchored to the top edge and reserving its height. It owns the workspace line, window title, clock,
network, sound, battery and control centre, plus the items `items.jsonc` adds. `omn-dock` is a
bottom dock for the same compositor: one surface per display, a centred pill that magnifies under
the pointer and draws the pinned apps' icons with the running apps' after them.

- Rust 2024; `rust-toolchain.toml` pins 1.99.1.
- Runtime dependencies are only `rune`, `serde_json` and `zbus`.
- `rune` is pinned in `Cargo.toml`; the nine `[patch.crates-io]` entries must move with it. The
  next upstream commit (`8fd139591`) does not compile (duplicate `Gradient` re-export).

## Build, run and test

```sh
nix develop       # runtime libraries (Wayland, GL/EGL, Vulkan, fontconfig) + toolchain
cargo build -p omn-bar   # ./target/debug/omn-bar
cargo build -p omn-dock  # ./target/debug/omn-dock
cargo test --workspace   # fast once built; the whole suite must pass
nix build .#omn-bar
```

- A plain `cargo` build needs the `nix develop` environment for its runtime libraries.
- The bar runs windowless: start it, stop it with `Ctrl+C` or `pkill -x omn-bar`.
- The dock runs windowless too: start it, stop it with `Ctrl+C` or `pkill -x omn-dock`.
- Launch the binary you just built (`./target/debug/omn-bar`, `./target/debug/omn-dock`) directly.
  A packaged copy from the Nix store or the desktop shell may be a different build, and two bars
  (or two docks) stack.
- `./target/debug/omn-bar status|show|hide|toggle` talks to the running bar over its socket and
  prints `shown`/`hidden`; use `status` to confirm a restart. The dock has no socket yet.

## Layout

The repository is a Cargo workspace: the root manifest holds the shared dependencies and one
`[patch]` table, and `crates/` holds three members: `omn-theme`, the base both components build on,
and the binaries `omn-bar` and `omn-dock`. The bar's layer rule and its allowlist live in
`docs/architecture.md`; `crates/omn-bar/tests/architecture.rs` enforces them. In short:
`runtime -> bar -> modules -> (ui, desktop) -> (theme, i18n)`.

- `crates/omn-theme/src/` — `lib.rs`, `jsonc.rs`, `palette.rs`: the JSONC reader and the palette
  file's loader, writer and tokens, plus `Color` and `oklcha` re-exported from `rune`. The bar's
  `theme/jsonc.rs` and `theme/palette.rs` are shims over it, so call sites keep their paths.
- `crates/omn-bar/src/main.rs` — the entry point: crate docs, the module list, `fn main` and the
  crate-root re-exports (`Bar`, `SURFACE`, `WINDOW_H`, `Clock`, `epoch_ms`).
- `crates/omn-bar/src/bar/` — the bar itself: `mod.rs` (state, `Setup`, `init`, popups, `poll`),
  `view.rs` (the left/centre/right regions and the frame), `widgets.rs` (buttons, items, workspace
  lines, `items_setup`), `layout.rs` (measurements and text styles), `clock.rs` (the wall clock),
  `center_group.rs` and `control_center.rs` (the centre pill and the control popup),
  `motion.rs` (the fade/lift), `previews.rs` and `tests.rs`.
- `crates/omn-bar/src/runtime/` — the wiring: `mod.rs` (`run`, configuration, overlays, providers),
  `overlays.rs`, `providers.rs`, `headless.rs`, `config_watch.rs`, and `ipc/` (`mod.rs`,
  `protocol.rs`, `server.rs`, `client.rs`) for the control socket.
- `crates/omn-bar/src/modules/` — one entry per feature (`audio.rs`, `battery.rs`, `bluetooth.rs`,
  `icons.rs`, `items.rs`, `network.rs`, `usage.rs`), each with its own files beside it:
  - `network/` — `backend.rs`, `nm.rs`, `panel.rs`, `provider.rs`, `config.rs`, `previews.rs`;
  - `audio/` — `backend.rs`, `panel.rs`, `provider.rs`, `config.rs`, `previews.rs`;
  - `battery/` — `config.rs`, `previews.rs`; `icons/` — `device_icon.rs`, `volume_icon.rs`,
    `previews.rs`; `items/` — `config.rs`, `drawing.rs`;
  - `usage/service/` — `backend.rs`, `provider.rs`; `usage/view/` — `mod.rs`, `wheel/`
    (`mod.rs`, `state.rs`, `view.rs`, `colors.rs`, `tests.rs`); plus `previews.rs`.
- `crates/omn-bar/src/desktop/` — `niri.rs` (event stream and `Model`), `apps.rs` (launcher and
  icon lookup).
- `crates/omn-bar/src/ui/` — `panel.rs`, `slider.rs`, `toggle.rs`, `previews.rs`: component-neutral
  widgets.
- `crates/omn-bar/src/theme/` — `palette.rs` and `jsonc.rs` (shims over `omn-theme`) and
  `settings.rs` (the bar's own file); `crates/omn-bar/src/i18n.rs` — message keys and catalogs.
- `crates/omn-dock/src/main.rs` — crate docs;
  `crates/omn-dock/src/apps/` — `mod.rs` (pins, `Entry`, `resolve`, the window join), `desktop.rs`
  (the `.desktop` reader and search order), `icons.rs` (theme, `Inherits`, size probing),
  `launch.rs` (the `Exec` parser, `Action` and the launcher), `running.rs` (the catalog and the
  unpinned row), `pins.rs` (the `Pins` trait and the in-place `pinnedApps` edit), `migrate.rs`
  (`--migrate-ags`), `fixtures.rs` (the embedded fixture apps);
  `crates/omn-dock/src/dock/` — `mod.rs` (geometry, curve, timing, `set_state` and the press
  actions), `view.rs` (the pill, the row, the dots and the label), `layout.rs`, `menu.rs` (the
  window menu's state, placement and view), `config.rs` (`dock.jsonc`: path, parse,
  write-on-first-run, watcher stamp), `icons.rs` (the cached decodes), `theme.rs` (the dock's
  colour rules on the shared `Color`), `previews.rs`, tests and motion gates;
  `crates/omn-dock/src/runtime/` — `mod.rs` (one bottom overlay and one menu overlay per display,
  the watcher), `menu.rs` (one display's menu overlay), `row.rs` (the row hub: the one push, the
  layout and the menu close rules), `pins.rs` (the `dock.jsonc` pin board);
  `crates/omn-dock/src/wm/` — `mod.rs` (the trait, `Window`, `WmEvent`, `Selection` and the
  headless gate), `detect.rs` (environment only), `no_wm.rs`, `fake.rs`, and
  `niri/{mod,parse,stream}.rs` (the cache, the JSON parsers and the `niri msg` stream).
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
  and its tail floats above the icon's magnified top, not a rest-height one.
- The AGS dock is the reference for behaviour, not code to copy: its geometry, curve and
  interaction are recorded in `design/2026-12-11-dock-spike.md` and the roadmap.
- `scripts/verify-dock-snapshots.sh` covers the dock's captures only; the bar's verifier and its
  snapshots must stay byte-identical.

## Tests

- Tests are inline `#[cfg(test)]` modules; parser fixtures live in `crates/omn-bar/tests/fixtures/`.
- `crates/omn-bar/tests/architecture.rs` is the layer check; its `EXCEPTIONS` list can only shrink.
- Every system call sits behind a trait (`audio::Backend`, `network::Backend`), so provider tests
  drive a fake and never run `wpctl`/`pactl` or reach NetworkManager.
- Render tests read the accessibility tree; keep names and ordering when changing the UI.
- Never run state-changing commands (`pactl set-card-profile`, `set-default-sink`, `wpctl
  set-volume`, `nmcli` writes) against the real system in tests. Live checks need explicit
  approval.
- `cargo clippy --all-targets` has pre-existing errors in `crates/omn-bar/src/modules/network/` and
  `crates/omn-bar/src/theme/settings.rs`. Do not add new ones in the files you touch.

## Drawing and snapshots

- Icons are Rune `Shape`/`canvas` drawings, not images. Strokes are in points; a glyph's slot is
  its real ink box, not a padded square.
- After a visual change, regenerate the affected snapshot with the `--scene ... --snap ...`
  command documented for that feature in `README.md`.

## Configuration

`~/.config/omynix/apps/omn-bar/*.jsonc`, overridable with `OMN_BAR_*`: colours, battery, network,
sound, apps, items. JSONC; the first run writes defaults; most files reload while the bar runs
(`sound.jsonc` is read at start-up). Invalid values warn and keep the default.

`~/.config/omynix/apps/omn-dock/dock.jsonc`, overridable with `OMN_DOCK_CONFIG`: `pinnedApps`
(ordered `{ id, cmd? }`, 0..=60; the dock hides only when there is neither a pin nor an open
window), `specialIcon` (app id or class to icon name; case and `.desktop` ignored), `dots.show`
and `tooltip.enabled` (both default `true`), the icon size, the magnification mode and anchor, the
three exit timings, the glass and blur fills, the theme and the internal sweep. Same contract:
JSONC, a documented default on the first run, out-of-range values clamp, invalid values warn and
keep the default. The anchor and the sweep are start-up only because they size the surface and
decide the poll; a change there warns that a restart is needed. Every other key applies live, and
a changed pinned list re-resolves off the UI thread. The watcher reads the file and the first run
writes the defaults; the pin toggle is the only other writer — one read plus one atomic rewrite on
the press that flips it.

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

## Working style

- Do not commit or push unless asked; leave changes in the working tree.
- If a commit is requested, use Conventional Commits scoped to the area: `feat(bar): ...`,
  `fix(network): ...`, `test(sound): ...`. A commit that closes a roadmap step ticks the step's
  box in `docs/dock-roadmap.md` in the same commit.
- Audio decisions live in local notes (ignored).
