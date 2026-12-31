# Bluetooth downloads folder and opener settings Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans or test-driven-development task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the bar's completed-transfer folder button launch a configured file manager directly (default `nautilus`) and move completed OBEX transfers into a configurable downloads folder (default `~/Downloads/bluetooth`), both editable from a new Bluetooth page in `omn-settings-app` and applied live in the running bar.

**Architecture:** A shared parser/validator in `omn-config::bluetooth` reads and validates the `bluetooth.downloads_dir` and `bluetooth.opener` leaves in `settings.jsonc`. The bar's `settings::Borders` handle carries the live values to the Bluetooth panel and to the OBEX destination provider, and the existing 2 s settings watcher updates them without restart. The panel builds a direct `Command` from the opener string plus the transfer's parent folder; OBEX resolves the downloads folder when a transfer reaches `Complete`. `omn-settings-app` adds a Bluetooth page with draft text fields and one Save job; its existing worker edits only the two leaves atomically, preserving comments and unknown keys, and its watcher refreshes non-dirty drafts.

**Tech Stack:** Rust 2024, Rune UI, `omn-config` surgical JSONC edits, existing `omn-bar` and `omn-settings-app` watchers/workers; no new dependencies.

**Spec:** `docs/superpowers/specs/2026-12-30-bluetooth-downloads-settings-design.md`

## Global Constraints

- Work on branch `development`; do not commit or push; leave changes in the working tree.
- No new dependencies. `omn-settings-app` must not import `omn-bar` or `omn-dock`; the bar must not import the settings app. Shared parsing/validation belongs in `omn-config`.
- `modules/bluetooth/service/` stays free of Rune imports and the bar architecture test must keep passing.
- Built-in Bluetooth glyphs stay Rune-drawn. The settings sidebar Bluetooth icon must use `Shape::stroke_with` polylines, never `stroke_svg` or SVG assets.
- Tests must not touch live BlueZ/D-Bus, run `nmtui`/`bluetoothctl`, or launch external programs. All opener tests use pure command building or an injected spawn error; all OBEX tests use temp directories.
- No file reads, writes or stats on UI frames or press paths. The settings worker does all config reads, validation, atomic writes and rollback; the watchers own external reloads.
- Preserve comments, key order and unknown keys in `settings.jsonc`; missing files use `defaults::BAR_SETTINGS`. Malformed JSONC is left untouched and reported with its path.
- Existing bar/Bluetooth snapshots must remain byte-identical; do not regenerate them. The settings preview scene is additive and not part of `scripts/verify-snapshots.sh`.
- Keep the default downloads folder `~/Downloads/bluetooth` and default opener `nautilus`.
- Respond to the user in Spanish; the live bar/settings binaries are rebuilt and restarted only after the full suite passes.

## Review Focus

- Changing `bluetooth.opener` while the bar runs changes the next folder-button press without restarting or repainting; the program is launched directly with the folder as the last argument, never via `xdg-open` or a shell.
- Changing `bluetooth.downloads_dir` while a transfer is active moves the file to the folder configured at completion time, creates missing directories (`~/Downloads/bluetooth` included), and never overwrites an existing file.
- Empty, relative or malformed downloads paths and empty/unclosed-quote opener strings fall back to the documented defaults with warnings in both the bar and settings app.
- Settings drafts never write while typing. Save/Return validates both fields; invalid input keeps drafts and queues no job. A failure restores the last saved drafts and names the file; an external refresh never clobbers a dirty field.
- Comments and unknown keys survive the two-leaf `set_path` edit and one atomic write; a missing `settings.jsonc` is created from the new documented default containing `bluetooth`.
- No existing bar/dock/Bluetooth snapshot changes.

---

### Task 1: Shared Bluetooth settings parser in `omn-config`

**Files:**
- Create: `crates/omn-config/src/bluetooth.rs`
- Modify: `crates/omn-config/src/lib.rs`
- Modify: `crates/omn-config/src/defaults.rs` (`BAR_SETTINGS`)
- Tests: inline `#[cfg(test)]` in `crates/omn-config/src/bluetooth.rs`

**Interfaces:**
- `pub const DEFAULT_DOWNLOADS_DIR: &str = "~/Downloads/bluetooth";`
- `pub const DEFAULT_OPENER: &str = "nautilus";`
- `#[derive(Clone, Debug, PartialEq, Eq)] pub struct BluetoothSettings { pub downloads_dir: String, pub opener: String }`, with `impl Default` returning the two constants.
- `pub fn parse_bluetooth(object: &serde_json::Map<String, serde_json::Value>, warnings: &mut Vec<String>) -> BluetoothSettings`
  reads root `"bluetooth"`. Missing block/keys use defaults without warnings; non-object block, non-string leaves and invalid path/opener values warn using `bluetooth.downloads_dir` / `bluetooth.opener` and fall back to their defaults.
- `pub fn validate_downloads_dir(raw: &str) -> Result<String, &'static str>` trims and accepts only `"~"`, `"~/..."` or an absolute path (`Path::is_absolute`); empty, relative paths and `~user` fail.
- `pub fn parse_command(raw: &str) -> Result<(String, Vec<String>), String>` splits without a shell: whitespace separates tokens, single quotes keep their contents literal, double quotes group whitespace, backslash escapes the next character (outside single quotes), and unclosed quotes or a trailing backslash are errors. The first token is the program and must be non-empty.
- `pub fn validate_opener(raw: &str) -> Result<String, &'static str>` trims, runs `parse_command`, rejects empty/unbalanced input, and returns the trimmed original text (preserving the user's quoting).
- `pub fn resolve_downloads_dir(settings: &BluetoothSettings, home: Option<&Path>) -> PathBuf` validates/falls back, expands `~` and `~/rest` with `home` (`~` = home, `~/x` = `home/x`) and leaves absolute paths unchanged. When `home` is `None`, a `~` path resolves against the current-directory-relative fallback (`PathBuf::from(".")` for `~`, `PathBuf::from(rest)` for `~/rest`); callers warn once.
- Re-export the module and types from `crates/omn-config/src/lib.rs`.

- [x] **Step 1: Write failing parser/default tests**

In `bluetooth.rs` tests cover:
- `BluetoothSettings::default()` equals `~/Downloads/bluetooth` and `nautilus`; `parse_bluetooth` on `{}` and on the full default `BAR_SETTINGS` gives defaults with no warnings.
- valid absolute path, `~/...`, `~` and quoted/argument openers round-trip trimmed; invalid path (`""`, `"Downloads"`, `"~bob/x"`), invalid types and non-object `bluetooth` warn and fall back.
- `parse_command("nautilus --new-window")`, `parse_command(r#"'my opener' "a b" c\ d"#)`, empty input, unmatched single/double quote and trailing backslash error.
- `resolve_downloads_dir` with `Some("/home/me")` for `~`, `~/Downloads/bluetooth`, and `/tmp/x`; with `None` keeps relative fallback behavior.
- `BAR_SETTINGS` contains the commented `bluetooth` block with both defaults and parses cleanly.

- [x] **Step 2: Run the new tests and verify they fail**

Run: `nix develop -c cargo test -p omn-config bluetooth`
Expected: FAIL (module/functions missing or defaults absent).

- [x] **Step 3: Implement the shared parser, validators, path resolution and default block**

Add the module and exports. In `defaults::BAR_SETTINGS`, add before `"monitors"`:

```jsonc
  // Bluetooth file transfers. `downloads_dir` is an absolute path or `~/...`; completed
  // files are moved there and the folder is created when missing.
  "bluetooth": {
    "downloads_dir": "~/Downloads/bluetooth",
    // Program that opens a completed transfer's folder. May include arguments.
    "opener": "nautilus"
  },
```

Keep comments and formatting of the other blocks unchanged.

- [x] **Step 4: Run `omn-config` tests**

Run: `nix develop -c cargo test -p omn-config`
Expected: PASS.

---

### Task 2: Live Bluetooth handle in bar settings and watcher

**Files:**
- Modify: `crates/omn-bar/src/theme/settings.rs`
- Modify: `crates/omn-bar/src/runtime/config_watch.rs`
- Tests: inline tests in `crates/omn-bar/src/theme/settings.rs`

**Interfaces:**
- `Saved` gains `pub(crate) bluetooth: omn_config::BluetoothSettings`; `parse` fills it through `parse_bluetooth(object, &mut warnings)`.
- `Borders` gains `bluetooth: Arc<RwLock<BluetoothSettings>>`; every constructor (`detached*`, `with_path`, `with_state`, `load`) initializes it from default or `saved.bluetooth`.
- `Borders::bluetooth(&self) -> BluetoothSettings` returns a clone.
- `Borders::downloads_dir(&self) -> PathBuf` resolves the live setting with `resolve_downloads_dir(&settings, std::env::var_os("HOME")...)`. If a `~` path is present and `HOME` is missing, log one process-wide warning via `std::sync::Once` before resolving.
- `Borders::opener_command(&self) -> (String, Vec<String>)` parses the live opener with `parse_command`; on an impossible parse fall back to `(DEFAULT_OPENER.to_owned(), Vec::new())`.
- `Borders::remember_bluetooth(&self, next: BluetoothSettings) -> bool` replaces the stored value under the lock and returns whether it changed; no file write and no repaint notification.
- `config_watch.rs` calls `borders.remember_bluetooth(saved.bluetooth);` when the settings stamp changes (after remembering effects, before monitor application).

- [x] **Step 1: Write failing bar-settings tests**

Add tests in `theme/settings.rs`:
- `load`/`parse` defaults yield `~/Downloads/bluetooth` + `nautilus`; a file with custom values and comments loads both with no warnings; invalid `bluetooth` values warn and fall back.
- `remember_bluetooth` updates `bluetooth()` and returns true only on an actual change, without writing a temp file.
- `downloads_dir()` expands `~/Downloads/bluetooth` using a controlled handle/home path (test the shared resolver directly for `Some(home)` and `None`; do not mutate process env).
- `opener_command()` returns `("nautilus", [])`, and for a remembered `"nautilus --new-window"` returns `("nautilus", ["--new-window"])`.
- `BAR_SETTINGS`/`file_text` still match after the default block addition.

- [x] **Step 2: Run focused tests and verify they fail**

Run: `nix develop -c cargo test -p omn-bar theme::settings`
Expected: FAIL (missing field/handle methods).

- [x] **Step 3: Implement the handle, accessors, parse wiring and watcher call**

Add the `bluetooth` field/signature parameters, parse via `parse_bluetooth`, resolve with `omn_config::bluetooth::resolve_downloads_dir`, and update `config_watch.rs`. Leave `detached*` constructors using defaults so existing panel/preview call sites compile unchanged.

- [x] **Step 4: Run bar settings tests**

Run: `nix develop -c cargo test -p omn-bar theme::settings`
Expected: PASS.

---

### Task 3: Direct opener launch in the panel and live OBEX destination

**Files:**
- Modify: `crates/omn-bar/src/modules/bluetooth/panel.rs`
- Modify: `crates/omn-bar/src/modules/bluetooth/view/transfers.rs`
- Modify: `crates/omn-bar/src/modules/bluetooth/service/obex.rs`
- Modify: `crates/omn-bar/src/modules/bluetooth/provider.rs`
- Modify: `crates/omn-bar/src/runtime/providers.rs`
- Modify: `crates/omn-bar/src/runtime/mod.rs`
- Tests: inline tests in `panel.rs`, `obex.rs`, `provider.rs`

**Interfaces:**
- `panel::open_file_location(state: &State, path: &str)` reads `state.borders.opener_command()` and `location_directory(path)`, builds a direct `std::process::Command` from the program plus parsed arguments plus the directory as the last argument, spawns it, and waits in a short-lived thread. Remove all `xdg-open` use.
- Extract pure/testable helpers in `panel.rs`:
  - `fn open_command(opener: (String, Vec<String>), directory: &Path) -> Result<std::process::Command, String>` (program, ordered args, directory final).
  - `fn launch_open<F>(opener: (String, Vec<String>), directory: &Path, spawn: F) -> Result<(), String> where F: FnOnce(std::process::Command) -> std::io::Result<()>`; production passes a closure that spawns and starts the waiter thread; errors format directory + OS error so `open_file_location` can log `omn-bar: bluetooth: open location …`.
- `view/transfers.rs`: change the completed-row folder button handler to `move |state: &mut State| panel::open_file_location(state, &destination)`.
- OBEX:
  - `pub type DownloadsProvider = Arc<dyn Fn() -> PathBuf + Send + Sync>;`
  - `Inner` stores `downloads: DownloadsProvider` instead of `download_dir: PathBuf`.
  - Replace `obex_channels()` / `obex_channels_in(PathBuf)` with `pub fn obex_channels_with(downloads: DownloadsProvider) -> (ObexClient, ObexHost)`.
  - `watch_transfer` receives the `DownloadsProvider`; at `status == TransferStatus::Complete && moved`, call the provider once to get the folder, then `finalize_completed(&source, &downloads, &prompt.filename)`. `finalize_completed` keeps `create_dir_all` and unique naming.
- Provider/runtime:
  - `provider::spawn` and `Provider::new` take a `DownloadsProvider`; `Provider::new` passes it to `obex_channels_with`.
  - `runtime::providers::start` takes `borders: &settings::Borders` (or a cloned `Borders`) and builds `let downloads: DownloadsProvider = Arc::new(move || borders.downloads_dir());` before spawning Bluetooth.
  - `runtime/mod.rs` passes the shared `Borders` clone into `providers::start`.

- [x] **Step 1: Write failing panel/OBEX tests**

Panel tests:
- `open_command(("nautilus", vec!["--new-window"]), Path::new("/tmp/x"))` has program `nautilus`, args `["--new-window", "/tmp/x"]`, and never mentions `xdg-open`.
- `launch_open` with a closure returning `PermissionDenied` returns an error containing the directory and the OS error, without launching anything.
- Existing `location_directory` tests remain unchanged; transfer-row render test still sees `bluetooth-transfer-open-0` but does not click it (no external launch).

OBEX tests:
- Keep unique-name/copy+remove tests; update helper channel constructions to `obex_channels_with(Arc::new(move || dir.clone()))`.
- Add a live-destination test using `Arc<RwLock<PathBuf>>` behind the provider: complete one source file while it points at folder A; change it to missing folder B; complete a second source; assert the first lands in A, the second lands in B with B created, and no existing file is overwritten.
- Add a test that an `ObexHost` built with a provider compiles/uses a `Send + Sync` closure (channel prompt test covers construction).

Provider tests:
- Update `direct_provider*` helpers to pass a fixed temp/closure provider; no real file IO occurs except when a transfer completes in a test.

- [x] **Step 2: Run focused tests and verify they fail**

Run: `nix develop -c cargo test -p omn-bar bluetooth`
Expected: FAIL (missing new signatures/open helper/live provider).

- [x] **Step 3: Implement direct opener, live OBEX provider and wiring**

Implement the helpers and panel handler change; replace the fixed `download_dir` field with the provider; update `watch_transfer` to resolve at completion; thread the provider from `providers::start` through `provider::spawn`/`Provider::new`. Keep `modules/bluetooth/service/` free of Rune imports; use `std::process::Command` only in `panel.rs`.

- [x] **Step 4: Run Bluetooth tests**

Run: `nix develop -c cargo test -p omn-bar bluetooth`
Expected: PASS.

---

### Task 4: Settings-app Bluetooth state, validation, worker and watcher

**Files:**
- Modify: `crates/omn-settings-app/src/app.rs`
- Modify: `crates/omn-settings-app/src/worker.rs`
- Tests: inline tests in `app.rs` and `worker.rs`

**Interfaces:**
- `Page` gains `Bluetooth` in order `Bar, Dock, Bluetooth, Effects, Lens` (keep `#[default] Dock`). Update the doc comment listing pages.
- `App` gains:
  - `pub(crate) bluetooth_downloads: TextEdit`
  - `pub(crate) bluetooth_opener: TextEdit`
  - `pub(crate) saved_bluetooth: BluetoothSettings`
  - `pub(crate) bluetooth_downloads_dirty: bool`
  - `pub(crate) bluetooth_opener_dirty: bool`
  Defaults: empty texts during `from_parts` then loaded from disk in `load_from_paths_with_profiles`; `saved_bluetooth` defaults to `BluetoothSettings::default()`.
- `App::edit_bluetooth_downloads(&mut self) -> &mut TextEdit` and `App::edit_bluetooth_opener(&mut self) -> &mut TextEdit` mark the corresponding dirty flag and return the edit.
- `App::save_bluetooth(&mut self)` validates trimmed draft values with `validate_downloads_dir` / `validate_opener`:
  - invalid: set `self.error = Some(message)`, keep both drafts and dirty flags, queue no job;
  - valid: clear `error`, clear both dirty flags for the submitted draft, bump generation via `next_generation`, and send `Job::Bluetooth { generation, value: BluetoothSettings { downloads_dir, opener } }`. No file work.
- `DiskState` gains `pub(crate) bluetooth: BluetoothSettings`; `BarSettings` gains `bluetooth`; `read_bar_settings` fills it with `parse_bluetooth(object, warnings)` and defaults to `BluetoothSettings::default()` on missing/malformed files.
- Worker:
  - `JobKind::Bluetooth`.
  - `Job::Bluetooth { generation: u64, value: BluetoothSettings }`.
  - `Saved::Bluetooth(BluetoothSettings)`.
  - `save_bluetooth_with(fs, path, &value) -> Result<(), SaveError>` reads existing or `defaults::BAR_SETTINGS`, validates both values, applies `set_path(..., "bluetooth.downloads_dir", ...)` then `set_path(..., "bluetooth.opener", ...)`, validates the edited JSON object, and calls `write_atomic` once. On any error return `SaveError::at(path, ...)` without writing.
  - `run_job_with_paths` maps the job when `bar` is `Some`, else the usual no-settings-path error.
- Completion/external handling:
  - `Saved::Bluetooth(value)`: if generation is newer than `saved_generation`, update `saved_bluetooth`; when it is the latest generation, update each draft to `TextEdit::new(saved text)` only if that field's dirty flag is false, and clear the error.
  - `Failed { kind: JobKind::Bluetooth, .. }` for the latest generation: restore both drafts from `saved_bluetooth`, clear dirty flags, set `error` to the worker error (which names the path).
  - `apply_external`: always replace `saved_bluetooth` when disk changed; replace a draft with `TextEdit::new(state.bluetooth.<field>)` only when its dirty flag is false. Do not clobber a dirty field; clear/update `changed` and old error behavior as with other fields.

- [x] **Step 1: Write failing app/worker tests**

App tests:
- `App::load_from_paths` reads missing/file defaults and a custom `settings.jsonc` (`bluetooth.downloads_dir`, `bluetooth.opener`) into `saved_bluetooth` and both drafts; invalid values warn and show defaults.
- `save_bluetooth` rejects `""`, `"Downloads/bluetooth"` (relative), `"~bob/x"` (downloads) and `"nautilus --new-window '"` / `""` (opener); each keeps drafts, sets an inline error, and leaves the job receiver empty.
- Valid Save trims values, queues exactly one `Job::Bluetooth` with one new generation, and no file write occurs on the UI method (receiver captures the job only).
- Latest success updates saved/draft values unless the corresponding dirty flag was set again after Save; latest failure restores both drafts and shows the path-bearing error.
- External refresh updates saved values and clean drafts but leaves a dirty draft untouched; clearing dirty and refreshing picks up the disk value.

Worker tests:
- `Job::Bluetooth` on a custom file with comments and unknown keys writes both leaves, preserves comments/key order/unknown keys, validates the JSON, and returns `Saved::Bluetooth(value)`.
- Missing file is created from `defaults::BAR_SETTINGS` with the requested values while preserving default comments/bluetooth block.
- Existing malformed JSONC or a `set_path` failure leaves the file bytes unchanged and returns `Outcome::Failed { kind: JobKind::Bluetooth, error }` containing the path.
- `Watcher::poll` observes an external `bluetooth` change and reports it in `DiskState.bluetooth`.

- [x] **Step 2: Run focused tests and verify they fail**

Run: `nix develop -c cargo test -p omn-settings-app`
Expected: FAIL (missing page/fields/jobs/read support).

- [x] **Step 3: Implement state, reads, validation, jobs, worker save and completion/external logic**

Add fields, methods, `Page::Bluetooth`, `DiskState` plumbing, worker arms and save helper. Keep `Job::generation` exhaustive and make `apply_completion`/`apply_external` handle all fields. No file IO in `App::save_bluetooth`.

- [x] **Step 4: Run settings-app state/worker tests**

Run: `nix develop -c cargo test -p omn-settings-app app::tests worker::tests`
Expected: PASS.

---

### Task 5: Bluetooth settings page, sidebar glyph, previews, docs and verification

**Files:**
- Modify: `crates/omn-settings-app/src/icons.rs`
- Modify: `crates/omn-settings-app/src/view.rs`
- Modify: `crates/omn-settings-app/src/previews.rs`
- Modify: `README.md`
- Modify: `AGENTS.md`
- Tests: inline tests in `icons.rs`, `view.rs`, `previews.rs`

**Interfaces:**
- `SidebarIcon::Bluetooth` drawn with `Shape::new().stroke_with(points, false, STROKE, LineCap::Round, color).view_box(GRID, GRID)` using the six-point Lucide Bluetooth rune on the 24 grid (`[[7,7],[17,17],[12,22],[12,2],[17,7],[7,17]]`). No `stroke_svg`.
- Sidebar order: `Bar`, `Dock`, `Bluetooth`, `Effects`, `Lens`; `nav-bluetooth` key, label `Bluetooth`, active icon mapping, header title `Bluetooth`, content match `Page::Bluetooth => bluetooth_page(s, &c)`.
- `bluetooth_page(s: &App, c: &Colors) -> El`:
  - root key `bluetooth-page`, `w_full`, `grow(1.0)`, vertical gap matching other pages;
  - section label `File transfers`;
  - a tile with:
    - label `Downloads folder`;
    - `text_input(&s.bluetooth_downloads, VALUE)` key `bluetooth-downloads`, `.single_line()`, `.label("Downloads folder")`, placeholder `~/Downloads/bluetooth`, styling from existing `profile-name` field, `.on_edit(|state: &mut App| state.edit_bluetooth_downloads())`, `.on_submit(|state: &mut App, _: &mut Tx| state.save_bluetooth())`;
    - hint key `bluetooth-downloads-hint`, small muted text: `Absolute paths or ~/... are accepted; the folder is created when needed.`;
    - label `Open with`;
    - help key `bluetooth-opener-hint`, positioned immediately above the opener field: `Program that opens the folder. Examples: nautilus, dolphin, thunar, nemo. Arguments are allowed, e.g. nautilus --new-window.`;
    - `text_input(&s.bluetooth_opener, VALUE)` key `bluetooth-opener`, `.single_line()`, `.label("Open downloads with")`, placeholder `nautilus`, same editor styling, `.on_edit(|state: &mut App| state.edit_bluetooth_opener())`, `.on_submit(|state: &mut App, _: &mut Tx| state.save_bluetooth())`;
    - `text_button("bluetooth-save", "Save Bluetooth settings", "Save", true, c, |state| state.save_bluetooth())`.
- Preview scenes in `previews.rs`:
  - `scene_bluetooth`: `page = Page::Bluetooth`, reset Bluetooth drafts/saved to defaults, no error;
  - optional `scene_bluetooth_custom`: same page with drafts/saved set to `/home/you/Downloads/bluetooth` and `nautilus --new-window`;
  - register `("settings-bluetooth", scene_bluetooth)` (and `("settings-bluetooth-custom", scene_bluetooth_custom)` if added).
- Docs:
  - `README.md`: document `settings.jsonc` `bluetooth.downloads_dir` (default `~/Downloads/bluetooth`, accepts absolute or `~/...`, created when missing) and `bluetooth.opener` (default `nautilus`, direct launch with optional arguments, no shell/`xdg-open`), plus the new Bluetooth page and live reload.
  - `AGENTS.md`: add `crates/omn-config/src/bluetooth.rs` to the shared layout, mention the Bluetooth settings page between Dock and Effects in the component summary/layout, and add the `bluetooth` block to the Configuration section (including the default downloads folder and opener behavior).
  - Update the `view.rs` module doc comment to list the Bluetooth page.

- [x] **Step 1: Write failing icon/view/preview tests**

- `icons.rs` test `SidebarIcon::Bluetooth` draws a non-empty shape (and contains no SVG path call; the test at least asserts non-empty and source review keeps `stroke_with`).
- `view.rs`: render `Page::Bluetooth`; assert sidebar has `nav-bluetooth` radio with label `Bluetooth` and active state; header shows `Bluetooth`; root has `bluetooth-page`; fields have keys `bluetooth-downloads`/`bluetooth-opener`, accessible labels `Downloads folder`/`Open downloads with`, initial values `~/Downloads/bluetooth`/`nautilus`, and placeholder/labels; help text contains `nautilus, dolphin, thunar, nemo` and `nautilus --new-window`; Save button exists with role button/label `Save Bluetooth settings`; clicking Save with invalid drafts sets inline error and queues no job; modifying fields directly and clicking Save queues `Job::Bluetooth` with trimmed values. Use state setup and runtime click, not real files.
- `previews.rs`: `settings-bluetooth` scene is registered, sets `Page::Bluetooth`, renders with default values; custom scene if added has its example values.
- Existing settings view tests still find all prior pages/nav rows unchanged apart from the added Bluetooth row.

- [x] **Step 2: Run focused tests and verify they fail**

Run: `nix develop -c cargo test -p omn-settings-app icons::tests view::tests previews::tests`
Expected: FAIL (missing page/icon/widgets/scenes).

- [x] **Step 3: Implement icon, page, navigation, previews and docs**

Add `SidebarIcon::Bluetooth` with `stroke_with`; add the page builder, sidebar row, header/content arms and editable fields with `on_submit`; register preview scenes; update README/AGENTS/view docs. Keep existing layout dimensions/keys intact.

- [x] **Step 4: Run settings-app tests**

Run: `nix develop -c cargo test -p omn-settings-app`
Expected: PASS.

- [x] **Step 5: Full verification**

Run, in order:
1. `nix develop -c cargo test -p omn-config -p omn-bar -p omn-settings-app`
2. `nix develop -c cargo test --workspace`
3. `nix develop -c cargo check -p omn-bar --all-targets`
4. `nix develop -c scripts/verify-snapshots.sh` (expect all existing captures identical; do not regenerate)
5. `nix develop -c cargo build -p omn-bar -p omn-settings-app`

If any test/snapshot fails, fix before building live binaries. Note pre-existing clippy errors in `modules/network` are not part of this task; do not introduce new clippy errors in touched files.

- [x] **Step 6: Rebuild and restart the live binaries for user testing**

Ensure only one `omn-bar` runs (`pgrep -x omn-bar`, `./target/debug/omn-bar status`), stop stale processes if any, then launch `./target/debug/omn-bar` and `./target/debug/omn-settings-app` from the repository root. Confirm one bar process and that `./target/debug/omn-bar status` responds. Leave changes uncommitted and ask the user to test:
- completed transfer folder button opens Nautilus at the folder;
- `settings.jsonc` has `bluetooth` accepted live;
- Bluetooth settings page edits/saves both fields, rejects invalid input, creates `~/Downloads/bluetooth` on the next completed transfer, and survives comments/unknown keys.
