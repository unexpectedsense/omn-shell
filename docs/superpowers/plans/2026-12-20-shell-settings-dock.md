# Shell Settings, Monitor Selection, Dock Visibility and Separator Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the `omn-settings` window, shared monitor selection, dock manual/auto visibility with a control socket, and the dock separator with its `OMN` message and settings launcher.

**Architecture:** A new pure shared crate, `omn-config`, owns surgical JSONC editing, atomic file I/O, canonical default file texts, the monitor-selection value/matcher and language-catalog metadata. The dock grows a visibility state machine in its hub plus a control socket; the bar gates its overlays by the same monitor value and saves through targeted edits. A new `omn-settings` binary owns the single settings window and a serial off-UI save worker. The dock row gains a synthetic separator slot with press routing through the existing `Launcher`.

**Tech Stack:** Rust 2024, Rune pinned in the workspace manifest, `serde_json`, existing `omn-theme::jsonc`, `zbus` unused by this plan, Unix domain sockets, Cargo workspace, Nix flake.

**Spec:** `docs/superpowers/specs/2026-12-20-shell-settings-dock-design.md`

## Global Constraints

- Rust 2024; do not edit Rune's checkout; keep the nine `[patch.crates-io]` entries together.
- The dock never imports `omn-bar`; the bar never depends on the dock; `omn-config`, `omn-theme` and other shared crates never name `omn-bar`, `omn-dock` or `omn-settings`.
- No file read, write or stat on a UI frame, animation frame or input press. The one exception stays the dock pin toggle and the bar control-card save (`Borders::flip`, `Language::set`) which use one read-modify-atomic-write with the surgical editor. `omn-settings` saves only on its workers.
- No sleeping thread drives UI timers: dock auto-hide uses the Rune runtime clock (`wake_after` / `poll`) and a stored deadline.
- Bad config values warn once on stderr and keep the default; out-of-range values clamp; a missing file is not an error.
- JSONC edits preserve every comment, key order, unrelated key and surrounding byte outside the edited span.
- Existing dock config contract: JSONC with trailing commas, documented defaults on first run, watcher never recreates a deleted file; `magnify.anchor` and `sweep` remain start-up keys.
- Monitor selection: default `{ "mode": "all", "selected": [] }`; `mode` exact `all` or `selected`; selected names trimmed, empty names ignored with warning, duplicates removed preserving first occurrence; exact case-sensitive match against `Display::name`; unnamed displays are omitted under `selected` with one warning per unnamed display per start/reload; empty `selected` is valid and selects nothing; disconnected stored names are preserved.
- Defaults for new keys: `autoHide.enabled = false`, `autoHide.delay = 500` ms clamped `0..=5000`; `separator.label = "OMN"` trimmed and capped at 24 Unicode scalar values, empty string valid.
- Settings window: ~720×480 pt fixed logical size (may adjust by a few points), float on open, centered, transparent, borderless, app id `omn-settings`, title `Settings`, starts on Dock page, sidebar order Bar then Dock; radii roughly 12/8/6 pt; Inter typography; Control Center glass/blur with opaque fallback.
- Settings socket path `$OMN_SETTINGS_SOCKET` else `$XDG_RUNTIME_DIR/omn-settings.sock`; dock socket `$OMN_DOCK_SOCKET` else `$XDG_RUNTIME_DIR/omn-dock.sock`; bar sockets unchanged.
- Client modes: answered exit `0`; no socket/listener exit `1`; unknown command exit `2`.
- Existing component tests must never run `niri msg`, `mmsg`, `hyprctl` or state-changing system commands; use fakes, temp dirs and injected env/paths.
- New dock motion ships a `motion_gate` cell. Bar snapshots stay byte-identical; dock snapshots regenerate only after approved visual changes with `UPDATE=1 scripts/verify-dock-snapshots.sh`.
- `flake.nix` default package stays `omn-bar`; expose `packages.omn-bar`, `packages.omn-dock`, `packages.omn-settings` and matching apps.

## Review Focus

- **Rapid settings presses and external edits:** two quick monitor changes, or a watcher read racing a save, must never let an older completion overwrite a newer displayed selection or error; the generation guard and watcher pause must be tested in Task 8.
- **Visibility inputs changing independently:** a monitor reload, pin/window change, manual hide/show, auto-hide expiry/reveal and menu open/close can interleave; effective visibility must always equal selected content AND NOT manual_hidden AND NOT auto_hidden, with the uniform auto-hide deadline restarting correctly when eligible state begins. Pinned in Task 4.
- **Tricky JSONC and malformed files:** edits around comments, strings containing key names, trailing commas, nested missing objects and malformed input must preserve bytes or reject cleanly, and a two-file save must write neither file when preflight fails. Pinned in Tasks 1 and 8.
- **Overlay masking versus manual visibility:** reselecting monitors while the bar or dock is manually hidden, auto-hidden or has an open menu must restore or keep the right state without losing the manual toggle. Pinned in Tasks 4 and 6.
- **Unnamed/disconnected displays and failed launches/sockets:** selected mode with unnamed displays, disconnected stored names and empty selection must show/preserve correctly; missing runtime directory or stale sockets must log/take over safely and launch failures must warn without changing dock state. Pinned in Tasks 2, 5, 7 and 9.

---

## File Structure

**Create**
- `crates/omn-config/Cargo.toml`, `src/lib.rs` — crate root and re-exports.
- `crates/omn-config/src/edit.rs` — pure JSONC surgical scanner/editor.
- `crates/omn-config/src/files.rs` — atomic writes and read-or-default helpers.
- `crates/omn-config/src/defaults.rs` — canonical bar and dock default file texts.
- `crates/omn-config/src/monitors.rs` — `Monitors`, `Mode`, parse/warnings, display matching.
- `crates/omn-config/src/lang.rs` — language catalog metadata discovery.
- `crates/omn-settings/Cargo.toml`, `src/main.rs` — binary entry and client mode.
- `crates/omn-settings/src/socket.rs` — single-instance activation socket.
- `crates/omn-settings/src/worker.rs` — save worker, two-file preflight transaction, generation, stamps.
- `crates/omn-settings/src/app.rs` — window state, sidebar/pages, navigation, actions.
- `crates/omn-settings/src/theme.rs` — glass/slate light/dark colours and radii.
- `crates/omn-settings/src/view.rs` — window view, sidebar, controls, accessibility names.
- `crates/omn-settings/src/previews.rs` — headless render scenes/tests if previews fit.
- `crates/omn-dock/src/runtime/control.rs` — dock control socket and client mode (or split `runtime/ipc/{mod,protocol,server,client}.rs` if cleaner, matching the bar's naming).
- `crates/omn-dock/src/runtime/visibility.rs` — hub visibility inputs, aggregate status, timer/deadline decisions if splitting keeps `row.rs` manageable.
- `crates/omn-dock/src/dock/separator.rs` — separator/message geometry, drawing and hit boxes if splitting `view.rs`/`layout.rs` is cleaner.

**Modify**
- `crates/omn-dock/src/dock/config.rs` — `monitors`, `auto_hide`, `separator`, parsing/render/geometry.
- `crates/omn-dock/src/dock/layout.rs` — separator/message slots, always present, surface width; tests.
- `crates/omn-dock/src/dock/mod.rs`, `view.rs`, `previews.rs`, `motion_tests.rs` — visibility draw states, trigger strip, separator press routing, scenes.
- `crates/omn-dock/src/runtime/{mod,row}.rs` — display names, masking, hub visibility/auto-hide, clock wake/poll, control socket wiring.
- `crates/omn-dock/src/apps/launch.rs` or view action — queue `omn-settings` via `Launcher`.
- `crates/omn-dock/tests/layers.rs` — enforce shared-crate naming rule for `omn-config`/`omn-theme`.
- `crates/omn-bar/src/theme/settings.rs` — `monitors`, targeted saves, `Borders::remember`; tests.
- `crates/omn-bar/src/runtime/{mod,overlays,config_watch}.rs` — monitor masking, desired vs effective visibility, reloads.
- `crates/omn-bar/src/i18n.rs` — consume shared catalog metadata while keeping `Msg`/registry behavior.
- `flake.nix` — build/package all three binaries and apps.
- `docs/dock-roadmap.md`, `AGENTS.md`, `docs/architecture.md`, `README.md` — phase docs and ticked roadmap boxes.
- `scripts/verify-dock-snapshots.sh` and dock snapshot docs — separator/auto-hide cells.

---

## Phase 1 — Shared Config Core, Dock Config, Visibility, Control Socket

### Task 1: `omn-config` JSONC editor, atomic files and canonical defaults

**Files:**
- Create: `crates/omn-config/Cargo.toml`, `src/lib.rs`, `src/edit.rs`, `src/files.rs`, `src/defaults.rs`
- Test: inline `#[cfg(test)]` in `edit.rs` and `files.rs`

**Interfaces:**
- Consumes: `omn_theme::jsonc::normalize`.
- Produces:
  - `pub fn set_path(text: &str, path: &str, value: &serde_json::Value) -> Option<String>` replaces only the value span of a dotted leaf key, or inserts the key into its parent object (creating missing parent objects with compact canonical JSON), returning `None` for malformed JSONC or non-object roots.
  - `pub fn write_atomic(path: &Path, text: &str) -> io::Result<()>` creates parents, writes a sibling temp file, renames over the target.
  - `pub fn read_or_default(path: &Path, default_text: &str) -> io::Result<String>` returns existing bytes, or the in-memory default when the file is missing.
  - `pub mod defaults { pub const BAR_SETTINGS: &str; pub const DOCK: &str; }`.
  - Crate `omn-config` depends only on `omn-theme`, `serde_json`, `rune`; it never names a component crate.

- [ ] **Step 1: Write failing editor tests**

Add tests in `edit.rs`: `preserves_comments_strings_and_trailing_commas` (edit `thick_borders` in a file with comments, a string containing `"thick_borders": false`, and trailing commas; assert exact bytes outside the leaf changed), `replaces_nested_dotted_path` (`monitors.mode`), `inserts_missing_leaf_into_existing_parent`, `creates_missing_parent_with_compact_json`, `ignores_keys_inside_strings_and_comments`, `malformed_input_returns_none`, `non_object_root_returns_none`.

- [ ] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-config edit::tests`
Expected: FAIL — crate/module missing.

- [ ] **Step 3: Implement scanner and file helpers**

Generalise the four-state scanner from `crates/omn-dock/src/apps/pins.rs` (`replace_pins`) into a pure byte scanner tracking depth, object keys and value spans; preserve all bytes outside the chosen span, insert before the parent's closing brace with correct comma handling, and return `None` on malformed input. Add atomic write and read-or-default helpers. Add `defaults::BAR_SETTINGS` (current `file_text(true, "auto")` plus `monitors` block) and `defaults::DOCK` (current default dock render plus the new `monitors`, `autoHide` and `separator` blocks with the comments from the spec); these constants are filled in final form in Tasks 2–3, and this task lands the editor plus bar constant and tests.

- [ ] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-config`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add Cargo.toml Cargo.lock crates/omn-config
git commit -m "feat(config): add surgical JSONC editor and atomic file helpers"
```

### Task 2: `omn-config` monitor selection value and shared language metadata

**Files:**
- Create: `crates/omn-config/src/monitors.rs`, `src/lang.rs`
- Modify: `crates/omn-config/src/lib.rs`, `crates/omn-config/src/defaults.rs`
- Modify: `crates/omn-dock/tests/layers.rs`
- Test: inline tests in `monitors.rs`, `lang.rs`; layer test in `crates/omn-dock/tests/layers.rs`

**Interfaces:**
- Consumes: `omn_theme::jsonc`, `rune::dirs::AppDirs`, `serde_json`.
- Produces:
  - `pub struct Monitors { pub mode: Mode, pub selected: Vec<String> }`, `pub enum Mode { All, Selected }`, `impl Default`, `Monitors::from_value(&Value, &str key_prefix, &mut Vec<String>) -> Monitors`, `Monitors::matches(&self, name: Option<&str>, warnings: &mut Vec<String>) -> bool`, `Monitors::to_value(&self) -> Value`, `Monitors::parse_file(text: &str, path: &str) -> Result<Option<Monitors>, String>` (returns `Ok(None)` when valid JSONC without a `monitors` key, `Err` when malformed; `Some` includes warnings).
  - `pub struct CatalogMeta { pub code: String, pub name: String }`, `pub fn catalogs(dir: &Path, warnings: &mut Vec<String>) -> Vec<CatalogMeta>`, `pub fn lang_dir(env_override: Option<OsString>) -> Option<PathBuf>` (override `OMN_BAR_LANG`, else `~/.config/omynix/apps/omn-bar/lang`), `pub fn choices(metas: &[CatalogMeta]) -> Vec<(String, String)>` returning `("auto", "Automatic")` first.
  - Layer scan in `crates/omn-dock/tests/layers.rs` covers `crates/omn-config/src` and `crates/omn-theme/src` rejecting `omn_bar`, `omn_dock`, `omn_settings`.

- [ ] **Step 1: Write failing monitor tests**

Cases: default is all/empty; exact `all`/`selected`; invalid mode warns/keeps all; non-array selected warns/keeps empty; non-string entries skipped with warning; surrounding whitespace trimmed; empty name ignored with warning; duplicates de-duped preserving first; `all` matches named and unnamed; `selected` matches exact case only; unnamed display under `selected` warns once and is omitted; empty selected matches nothing; parse_file missing key returns `None`; malformed returns `Err`.

- [ ] **Step 2: Write failing language metadata and layer tests**

`lang.rs`: valid catalog with `meta.code`/`meta.name` discovered in deterministic filename order; invalid JSONC/non-object/missing meta warn and are skipped; `auto` first. Layers test asserts a temp shared-crate source naming `omn_settings` fails and the real `omn-config`/`omn-theme` pass.

- [ ] **Step 3: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-config -p omn-dock --test layers`
Expected: FAIL — modules/types missing.

- [ ] **Step 4: Implement value, matcher, metadata helper and layer rule**

Parse with `jsonc::normalize`; warnings use prefixed paths such as `` `monitors.mode` ``. Matching takes `Option<&str>` and records one unnamed-display warning when `Selected` is chosen. Implement catalog discovery with the existing sorting/normalization rules from `omn-bar/src/i18n.rs` (keep `Msg` and the bar registry in `omn-bar`).

- [ ] **Step 5: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-config -p omn-dock --test layers`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-config crates/omn-dock/tests/layers.rs
git commit -m "feat(config): add monitor selection and language catalog metadata"
```

### Task 3: Dock config gains monitors, autoHide and separator

**Files:**
- Modify: `crates/omn-dock/src/dock/config.rs`, `crates/omn-config/src/defaults.rs`
- Test: inline `#[cfg(test)]` in `config.rs`

**Interfaces:**
- Consumes: `omn_config::{Monitors, defaults, edit, files}`.
- Produces:
  - `Config` fields `pub(crate) monitors: Monitors`, `pub(crate) auto_hide: AutoHide { enabled: bool, delay_ms: f32 }`, `pub(crate) separator: Separator { label: String }`; defaults `Monitors::default()`, `AutoHide { enabled: false, delay_ms: 500.0 }`, `Separator { label: "OMN".into() }`.
  - `Config::from_jsonc` parses top-level `monitors`, `autoHide.enabled`, `autoHide.delay` (`millis(value, "autoHide.delay", default, 0.0, 5000.0, warnings)`), `separator.label` (trim, cap 24 Unicode scalars with warning, non-string warns/keeps `"OMN"`).
  - `Config::render()` emits the new documented blocks; `Config::default().render() == defaults::DOCK` byte-for-byte.
  - First-run still writes `Config::default().render()` (or `defaults::DOCK` if templating becomes shared); watcher never recreates deleted files.

- [ ] **Step 1: Write failing config tests**

Tests: defaults for all three sections; `monitors` warnings propagate; `autoHide` bool/delay clamp `0` and `5000`, negative/too large clamp with warning, non-number warns and keeps `500`, non-bool warns and keeps `false`; separator trims, empty stays empty, 25+ scalar chars truncates to 24 with warning (include multi-byte chars), non-string warns and keeps `OMN`; `Config::default().render()` parses cleanly with no warnings and equals `defaults::DOCK`; unknown keys ignored.

- [ ] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock dock::config::tests`
Expected: FAIL — fields and parsing missing.

- [ ] **Step 3: Implement parsing, rendering, defaults**

Update `Config`, `Default`, `from_jsonc`, `render`, `geometry` (items count later handled in Task 9), and `defaults::DOCK` to the exact documented template. Keep `Config::path`/`load`/`read`/`stamp` behavior unchanged.

- [ ] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-dock dock::config::tests`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/dock/config.rs crates/omn-config/src/defaults.rs
git commit -m "feat(dock): parse monitors, auto-hide and separator config"
```

### Task 4: Dock visibility state machine, auto-hide deadline and trigger strip

**Files:**
- Modify: `crates/omn-dock/src/runtime/row.rs`, `crates/omn-dock/src/runtime/mod.rs`, `crates/omn-dock/src/dock/{mod,view,layout,previews,motion_tests}.rs`
- Create: `crates/omn-dock/src/runtime/visibility.rs` if the state helpers are split out
- Test: inline tests in `row.rs`, `dock/mod.rs`, `dock/motion_tests.rs`, `runtime/visibility.rs`

**Interfaces:**
- Consumes: `Config::{monitors, auto_hide, pinned}`, `overlay` display tags, Rune `wake_after`/`poll`, `WindowHandle`/overlay handles.
- Produces:
  - Per-display visibility inputs stored in the hub: display name, base content flag, `manual_hidden: bool`, `auto_hidden: bool`, pointer-inside-band flag, menu-open flag, deadline `Option<Instant>` (monotonic/rune clock) and `selected` from `config.monitors`.
  - Pure decision API in `visibility.rs` (or row helpers): `effective(selected_content, manual_hidden, auto_hidden) -> bool`; uniform deadline rule — when effective would be shown, auto-hide enabled, menu closed and pointer outside, deadline = `now + delay`, else `None`; expiry sets `auto_hidden = true`; pointer entry/re-entry cancels; menu open freezes; disable clears `auto_hidden` and deadline.
  - `Hub` methods for the control socket: `show(&self)`, `hide(&self)`, `toggle(&self) -> bool`, `shown(&self) -> bool`; aggregate over eligible selected displays (selected + content), manual hide sets `manual_hidden` on all displays and closes menus, show clears manual+auto on all displays, toggle hides all if any effective visible else shows all.
  - `push` computes effective visibility per dock overlay using its display selection and manual/auto state; unselected displays are hidden, no exclusive zone reserved; selected displays restore zone/state; menus close when hidden.
  - Auto-hide expiry in `poll` uses runtime clock, returns true only when visible state changed; overlay registers `poll` when auto-hide enabled or anchor pointer/sweep; idle returns false.
  - Dock view draws trigger strip only while `auto_hidden`: 6 pt high at bottom edge, full surface width, `.hit()`, no paint; pointer entry clears auto-hidden and restores zone. Normal band drives pointer-inside and leave events. Reveal/collapse uses a short clock-driven motion (or immediate state if simpler) with a `motion_gate` cell if animated.

- [ ] **Step 1: Write failing pure/hub visibility tests**

Cover: effective truth table; manual hide stops timer and pointer reveal; show clears manual+auto and starts deadline if pointer outside; toggle aggregate all hidden/all shown and hides all if any visible; auto-hide timer starts at start-up/show/content/monitor appearance, cancels on pointer entry, fires after delay only while outside, freezes while menu open and restarts on menu close outside; disable clears pending/auto-hidden immediately; no-content hides regardless; monitor mask hides/unhides on config change without clearing manual/auto; unselected overlay hides and reserves no zone; status matches effective aggregate; fake clock drives deadline without sleeping.

- [ ] **Step 2: Write failing dock trigger/strip and motion-gate tests**

Assert trigger strip exists only when auto-hidden, is 6 pt high at bottom, hit-tested, unfilled; pointer entry reveals; motion gate cells cover any animated transition.

- [ ] **Step 3: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock`
Expected: FAIL — visibility methods/tests missing.

- [ ] **Step 4: Implement visibility state, hub transitions, poll and trigger strip**

Thread display names from `displays` into `Hub`/dock overlays. Make every show/hide/zone/backdrop change go through one hub publish path under the existing lock; keep `update_if` closure commits atomic. Wire `poll` to deadline expiry and menu/pointer state; ensure no per-frame file I/O.

- [ ] **Step 5: Run tests and clippy to verify pass**

Run: `nix develop -c cargo test -p omn-dock` and `nix develop -c cargo clippy -p omn-dock --all-targets`
Expected: PASS, no new warnings in touched files.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-dock/src
git commit -m "feat(dock): add manual visibility and clock-driven auto-hide"
```

### Task 5: Dock control socket and client mode

**Files:**
- Create: `crates/omn-dock/src/runtime/ipc/{mod,protocol,server,client}.rs` or `runtime/control.rs` + tests
- Modify: `crates/omn-dock/src/runtime/mod.rs`, `crates/omn-dock/src/main.rs`
- Test: inline tests with temp socket paths and a fake hub/no live compositor

**Interfaces:**
- Consumes: `Hub::{show, hide, toggle, shown}` from Task 4.
- Produces:
  - Path helper `$OMN_DOCK_SOCKET` else `$XDG_RUNTIME_DIR/omn-dock.sock`; missing runtime dir logs once and dock still runs; stale socket file removed/taken over; live listener owns its socket (second bind reports error without stealing).
  - Protocol one line command in/out: `show|hide|toggle|status` → `shown`/`hidden`; unknown command error; thread only calls hub methods (queues overlay work), never files/UI directly.
  - Client mode in `crates/omn-dock/src/main.rs` before Rune starts: answered exit 0, no socket/listener exit 1, unknown command exit 2; no argument runs dock as today.

- [ ] **Step 1: Write failing protocol/socket tests**

Temp dir tests: status with pinned hub shown; hide → hidden; show → shown; toggle toggles aggregate including auto-hidden/manual states; unknown command; no listener returns connection failure; stale socket file replaced; existing listener not stolen; missing runtime dir produces warning path; exit code mapping for client modes.

- [ ] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock runtime::`
Expected: FAIL — socket module missing.

- [ ] **Step 3: Implement socket server/client and wire at start-up**

Start the socket listener before/alongside Rune run with the hub handle; keep server thread free of direct UI/file access. Add client-arg handling at top of `main`. Match the bar's `path_from`/socket rules where possible without changing bar tests or allowlist.

- [ ] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-dock`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src
git commit -m "feat(dock): add control socket and client mode"
```

---

## Phase 2 — Monitors and Targeted Saves in the Bar

### Task 6: Bar monitors, targeted saves, `Borders::remember` and shared catalogs

**Files:**
- Modify: `crates/omn-bar/src/theme/settings.rs`, `crates/omn-bar/src/runtime/{mod,overlays,config_watch}.rs`, `crates/omn-bar/src/i18n.rs`
- Modify: `crates/omn-config/src/defaults.rs` (`BAR_SETTINGS` final text with `monitors`)
- Test: inline tests in `settings.rs`, `runtime/overlays.rs`, `runtime/mod.rs`, `i18n.rs`

**Interfaces:**
- Consumes: `omn_config::{Monitors, defaults, edit, files, lang}`; `Borders::{thick, flip, width, language, remember}`.
- Produces:
  - `settings::Borders::remember(&self, thick: bool)` updates the shared `AtomicBool` without writing, alongside `Language::remember`.
  - `Borders::flip` and `Language::set` read the existing file or default template, apply one `set_path` edit (`thick_borders`/`language`), validate parse, and `write_atomic`; preserve comments/order/unknown keys. `file_text` default equals `defaults::BAR_SETTINGS` byte-for-byte.
  - Bar `load`/watcher parse `monitors` from `settings.jsonc` with warnings to stderr, default all; `Borders` (or a shared `Monitors` handle) exposes current selection via `remember_monitors` / read path so watcher reloads update live.
  - Bar runtime tracks process-wide desired visibility separately from per-display selection; each display overlay is shown/zone-reserved only when selection matches AND desired visible; unselected displays hide bar, panels, control card and sound card without reserving zone; reselecting restores bar manual state and keeps panels closed. Display names come from Rune display list; log once per reload/start for selected names not in start-up displays and for unnamed displays under selected.
  - `i18n` uses `omn_config::lang::lang_dir`/`catalogs` for discovery metadata while keeping `Registry`, `Msg`, `OMN_BAR_LANG`, and message table behavior identical.

- [ ] **Step 1: Write failing settings/save tests**

Tests: `default_file_matches_shared_template`; flip/set preserve comments, unknown keys and key order around both keys; malformed file leaves old bytes and logs error; missing file on save creates full documented default then applies edit; `Borders::remember` updates `thick()` and `width()` without touching file; monitors parse warnings and defaults; `i18n` discovery matches existing catalog list/order and skips invalid.

- [ ] **Step 2: Write failing runtime masking tests**

With fake displays `[DP-1, HDMI-A-1, None]`: all selects all including unnamed; selected `["DP-1"]` masks others and reserves no zone; empty selected hides all; manual `hide` keeps all hidden across monitor reselection; manual `show` with selected list restores only selected; switching off/on display restores manual state and closed panels; invalid selected names log one warning per reload; existing bar socket tests unchanged.

- [ ] **Step 3: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-bar`
Expected: FAIL — new APIs/masking missing.

- [ ] **Step 4: Implement settings edits, monitors parsing/masking and catalog reuse**

Use `omn-config::edit` + `files` in `settings.rs`; avoid duplicate file-format writers. Add display tags to bar overlays and centralize apply-visibility so a monitor reload does not clear manual hidden state. Update watcher to reload monitors/thick/language.

- [ ] **Step 5: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-bar` and `nix develop -c scripts/verify-snapshots.sh`
Expected: PASS; bar snapshots byte-identical.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-bar crates/omn-config/src/defaults.rs
git commit -m "feat(bar): select monitors and save settings with targeted edits"
```

---

## Phase 3 — `omn-settings`

### Task 7: `omn-settings` crate, window shell, pages and single-instance socket

**Files:**
- Create: `crates/omn-settings/Cargo.toml`, `src/{main,socket,app,theme,view,previews}.rs`
- Test: inline socket tests and render/accessibility tests in `app.rs`/`view.rs`

**Interfaces:**
- Consumes: Rune `run_windows_with`, `WindowSpec`, `WindowOptions`, `float_on_open`, `centered`, `WindowAssigner`/`WindowHandle` from `on_created`, `Cx::system_dark()`, `SystemMaterial::Glass`, `WindowBackdrop::Blur`/`None`, `omn_config::{Monitors, lang}`.
- Produces:
  - Binary `omn-settings`; no args opens window; argument `focus` (or any activation request) is client mode to single-instance socket; answered exit 0, no answer exit 1, unknown exit 2 (socket itself supports `focus`).
  - Socket path `$OMN_SETTINGS_SOCKET` else `$XDG_RUNTIME_DIR/omn-settings.sock`; stale taken over, missing runtime dir logs once but window opens; socket thread sends focus request to app which calls `WindowHandle::focus()` (handle captured on_created), never reads files.
  - `App` state: `page: Page::{Bar, Dock}` starting `Dock`; sidebar order Bar then Dock; displayed values `Monitors` (from precedence read at start-up), `thick_borders: bool`, `language: String`, display list captured from `run_windows_with` with names/primary/size/scale, catalog choices, inline error state and saved/last values prepared for Task 8.
  - Window spec: app id `"omn-settings"`, title `"Settings"`, logical ~720×480 fixed, float/centered, transparent, borderless, resizable false, custom draggable header with close button, Escape closes. Theme uses light/dark from `Cx::system_dark()`, slate-blue accent, glass with opaque readable fallback, radii 12 outer / 8 tiles / 6 controls, Inter styles.
  - Accessibility/render names fixed: sidebar `Bar`, `Dock`; Dock page section `Monitors`, choices `All monitors`, `Selected monitors`; rows use connector name or disabled `Unnamed display`, `Primary` marker, stored missing rows `Not connected`; empty states `No displays detected`, hint when nothing selected, hint when selected names not connected. Bar page `Popup borders`, `Thick borders` switch with checked state, `Language` selector with `Automatic` plus catalog names; unavailable saved code shown as unavailable choice.

- [ ] **Step 1: Write failing shell/socket/render tests**

Socket tests in temp dirs: stale socket takeover, live listener keeps socket, focus message reaches app state/callback, missing runtime dir warning, exit-code mapping. Render tests using headless scene/accessibility tree: starts on Dock page; navigation Bar↔Dock preserves names/order; Monitors controls and checklist rows render from injected displays incl. unnamed, primary, disconnected stored names, no displays; selected-mode hint when empty/none connected; switch exposes label/checked; language selector includes Automatic + catalogs + unavailable saved code.

- [ ] **Step 2: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings`
Expected: FAIL — crate missing.

- [ ] **Step 3: Implement crate shell, theme, views and socket**

Wire `main` to parse client request before `run_windows_with`; start socket listener; build window spec and app state; draw Control Center-style sidebar/content tiles; implement keyboard reachability and Escape close; capture display list at window start. Add preview/scene hooks if the existing headless pattern fits, without live compositor calls.

- [ ] **Step 4: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-settings
git commit -m "feat(settings): add settings window shell, pages and single-instance socket"
```

### Task 8: `omn-settings` save worker, transaction, generation guard and watcher

**Files:**
- Create: `crates/omn-settings/src/worker.rs`
- Modify: `crates/omn-settings/src/{app,view,main}.rs`
- Test: inline worker tests with temp dirs and controlled clocks/channels; render/state tests for errors and watcher updates

**Interfaces:**
- Consumes: `omn_config::{edit, files, defaults, Monitors, lang}`; `App` displayed/saved state and generation from Task 7.
- Produces:
  - Job enum covering monitor save (both files), thick-borders save and language save; each job has `generation: u64`; one worker thread drains in order.
  - Monitor transaction: read dock + bar file or default in memory, apply `monitors.mode`/`monitors.selected` edits to both, parse both results; on any malformed/read/edit/parse failure write neither, report failing path inline; on success atomic write both; if second rename fails attempt atomic restore of first's previous bytes and report error; return result with generation.
  - UI press rule: update displayed value and increment generation/queue one job; never file I/O on UI thread. Stale worker completion (older generation) is ignored and cannot overwrite displayed selection/error. Failure restores last successfully saved selection and shows inline error naming failing path.
  - Watcher polls dock/bar settings stamps every 2 s (same cadence) and after worker completion; external valid changes refresh displayed values via `update_if`; pause/ignore stamps while save in flight; generation guard prevents stale watcher read clobbering a newer local choice. Precedence for display: valid `monitors` in dock else valid in bar else default; malformed JSONC falls through for display and is reported on save.
  - Bar page saves: thick borders edits `thick_borders`, language edits `language` in bar `settings.jsonc` using full default if missing, preflight parse, inline errors, restore last saved value on failure; language code validation keeps unavailable saved choice until changed.
  - Dock page selection changes: `All monitors` writes mode all keeping remembered selected list; `Selected monitors` writes mode selected; check/uncheck updates `selected` preserving disconnected stored names unless explicitly unchecked; saving updates both files.

- [ ] **Step 1: Write failing worker tests**

Tests: both files created from defaults when missing then edited and parsed; comments/unknown keys preserved on both files; malformed dock or malformed bar writes neither and reports path; edit failure writes neither; second rename failure restores first file (inject failure via test hook/permissions) and reports; generation: job 1 then job 2, stale completion 1 ignored, last saved value/error updates only for latest; two quick toggles of thick_borders/language preserve unrelated keys; language missing catalog choice not overwritten by open.

- [ ] **Step 2: Write failing watcher/precedence/render tests**

Tests: dock value wins over bar; dock missing key falls through to bar; malformed dock falls through to bar for display; external edit detected by stamp refresh updates displayed values; save in-flight ignores watcher stamp until completion then re-reads; error display shows inline failing path and restores last saved displayed state; disabled/empty monitor hints update after selection changes.

- [ ] **Step 3: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-settings`
Expected: FAIL — worker API missing.

- [ ] **Step 4: Implement worker, transaction and watcher integration**

Keep all file operations and preflight inside worker/read helpers; UI only mutates display state, generation and sends job. Implement rollback best-effort; add test seam for rename failure without real destructive operations. Render inline error and state from app fields; wire `update_if` commits.

- [ ] **Step 5: Run tests to verify they pass**

Run: `nix develop -c cargo test -p omn-settings`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-settings
git commit -m "feat(settings): save settings through preflighted worker transaction"
```

---

## Phase 4 — Dock Separator, Settings Launcher, Packaging and Docs

### Task 9: Dock separator and `OMN` message layout, drawing and presses

**Files:**
- Modify: `crates/omn-dock/src/dock/{layout,mod,view,previews,tests,motion_tests}.rs`
- Create: `crates/omn-dock/src/dock/separator.rs` if drawing/hit helpers warrant it
- Modify: `crates/omn-dock/src/apps/launch.rs` if a convenience for `omn-settings` belongs there
- Modify: `crates/omn-dock/src/config/docs and README later`
- Test: inline layout/geometry/press/hit tests and preview/motion tests

**Interfaces:**
- Consumes: `Config.separator.label`, existing `Launcher`, `Tx::mods().ctrl`, existing dock theme/layout tokens, `Geometry`.
- Produces:
  - `Geometry` includes synthetic separator slot between pinned and dynamic apps, always present whenever dock shown; left = pinned, right = dynamic when any, else message slot width for label if non-empty. Worst-case surface width reserves enough for message and dynamic apps without clipping; item-count width rules still apply; separator does not take an app slot index and `slot_at`/app activation skip it.
  - Draw separator hairline ~1 pt wide, ~60% icon slot height, centered vertically, existing divider/muted colour, no magnification/scale/rise/tooltip/dot. Message drawn in Inter quiet weight/size, theme text/muted colour, vertically centered, fixed bounded slot width (no text measurement in Rune); empty label hides text only (rule stays). `separator.label` live watcher changes update geometry/resize if width changed.
  - Hit boxes: separator rule (including hit padding, excluding message text) plain left and Ctrl+left queue `omn-settings` through `Launcher` off UI thread; Ctrl+left on message queues `omn-settings`; plain left on message inert (reserved About OMN); right press on rule/message and glass padding do nothing new; app presses/menu/hover/dots/pin toggle unchanged. Launch failure logs stderr without changing visibility/pins and no file I/O on press.
  - Previews: separator/OMN cells (with pins/dynamic/message/empty label cases) and auto-hide/reveal state cells; regenerate dock snapshots after visual change; motion gate for any new motion.

- [ ] **Step 1: Write failing layout/geometry/activation tests**

Tests: separator slot present with zero pins/zero dynamic, pins only, dynamic only, both; message slot appears only when no dynamic apps; empty label keeps rule with zero message width; labels with multi-byte chars/truncated config fit bounded slot; toggling message↔dynamic never clips worst-case surface; existing app slot indices and activation remain correct; `slot_at` skips separator; geometry surface width changes when label width changes.

- [ ] **Step 2: Write failing press/launcher tests**

Recording `Launcher` fake: rule click queues `omn-settings`; Ctrl+rule queues `omn-settings`; Ctrl+message queues `omn-settings`; plain message queues nothing; glass padding/right click queues nothing; app activation never triggers settings; launch failure logs and does not alter visibility/pins. Render/accessibility names/order preserved; cells/snapshots added.

- [ ] **Step 3: Run tests to verify they fail**

Run: `nix develop -c cargo test -p omn-dock`
Expected: FAIL — separator geometry/press missing.

- [ ] **Step 4: Implement layout model, drawing, hit routing and previews**

Extend `Geometry` with separator/message slots and surface-width reservation; draw rule/message in `view.rs` with existing theme/Inter tokens; extend input band `.hit()` regions and press handlers using `Tx::mods().ctrl`; wire live label updates through hub config push; add preview scenes and motion gates if transition animation added.

- [ ] **Step 5: Run dock tests and regenerate dock snapshots**

Run: `nix develop -c cargo test -p omn-dock`
Then: `nix develop -c env UPDATE=1 scripts/verify-dock-snapshots.sh`
Then: `nix develop -c scripts/verify-dock-snapshots.sh`
Expected: PASS; new dock snapshots committed; bar verifier still byte-identical.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-dock scripts/verify-dock-snapshots.sh crates/omn-dock/snapshots
git commit -m "feat(dock): add separator, OMN message and settings launcher"
```

### Task 10: Packaging, roadmap ticks and documentation

**Files:**
- Modify: `flake.nix`, `docs/dock-roadmap.md`, `AGENTS.md`, `docs/architecture.md`, `README.md`
- Test: flake build checks and full workspace verification

**Interfaces:**
- Consumes: all binaries and crates from Tasks 1–9.
- Produces:
  - `flake.nix`: shared Rust build helper for `omn-bar`, `omn-dock`, `omn-settings` (`buildAndTestSubdir`, cargo lock hashes, `preLink`/`preBuild` rune alias, runtime libs wrapper `LD_LIBRARY_PATH`, meta description/mainProgram); `packages.omn-bar`, `packages.omn-dock`, `packages.omn-settings`, `packages.default = omn-bar`; matching `apps` and default app (omn-bar); `packages.omn-shell = symlinkJoin` if roadmap's packaging step requires it (tick roadmap accordingly). Runtime/wayland/keybind docs mention `omn-settings`.
  - `docs/dock-roadmap.md`: tick boxes closed by commits (control socket, auto-hide/visibility, monitors, separator, packaging as applicable) and update undecided notes with chosen decisions (cross signals fixed order warning, coexistence note).
  - `AGENTS.md` / `docs/architecture.md` / `README.md`: new crates, binaries, sockets, config keys, settings workflow, monitor limitation/restart note, separator behavior and snapshot commands; architecture layer rule covers shared crates.

- [ ] **Step 1: Write flake/docs changes**

Update flake outputs and docs as above; keep `default` package/app `omn-bar`. Ensure `omn-shell` package/app wiring if required by roadmap and docs list new commands.

- [ ] **Step 2: Run full test, clippy and snapshot checks**

Run:
- `nix develop -c cargo test --workspace`
- `nix develop -c cargo clippy -p omn-dock -p omn-config -p omn-settings --all-targets`
- `nix develop -c scripts/verify-snapshots.sh`
- `nix develop -c scripts/verify-dock-snapshots.sh`
Expected: all PASS; no new clippy warnings in touched files; bar snapshots byte-identical.

- [ ] **Step 3: Build all packages**

Run: `nix build .#omn-bar .#omn-dock .#omn-settings`
Expected: builds succeed; binaries expose expected `--help`/no-arg startup behavior (do not start live session without approval).

- [ ] **Step 4: Commit**

```bash
git add flake.nix docs AGENTS.md README.md scripts
git commit -m "build(shell): package dock and settings and document new workflow"
```

---

## Verification Before Completion

- [ ] `nix develop -c cargo test --workspace`
- [ ] `nix develop -c cargo clippy -p omn-dock -p omn-config -p omn-settings --all-targets`
- [ ] `nix develop -c scripts/verify-snapshots.sh`
- [ ] `nix develop -c scripts/verify-dock-snapshots.sh`
- [ ] `nix build .#omn-bar .#omn-dock .#omn-settings`
- [ ] `git status` clean except intended commits; no untracked temp/test files.
