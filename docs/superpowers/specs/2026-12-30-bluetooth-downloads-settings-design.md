# Bluetooth downloads folder and opener settings — design

## Intent

The completed-transfer folder button in the bar's Bluetooth panel currently calls `xdg-open`.
On this desktop `inode/directory` resolves to `disktree.desktop`, so the button opens disktree
instead of the user's file manager (Nautilus). The user also wants to configure, from
`omn-settings-app`, where received Bluetooth files go and which program opens that folder.

The bar will launch the configured opener directly (default `nautilus <folder>`) instead of going
through the directory MIME default. A new **Bluetooth** page in `omn-settings-app` edits the
downloads folder and the opener command in the bar's `settings.jsonc`; the running bar applies
both live.

## Decisions (from the user)

1. **Opener**: free-text command field with optional arguments, default `nautilus`. A short help
   line sits immediately above the field and mentions popular file managers.
2. **Downloads folder**: one accepted path field supporting absolute paths and `~/...`; the folder
   is created if missing.
3. **Default opener**: fixed `nautilus` (no automatic detection and no fallback to `xdg-open`).

## Configuration schema

Add an optional `bluetooth` object to the bar's `~/.config/omynix/apps/omn-bar/settings.jsonc`
(`$OMN_BAR_SETTINGS` overrides the path):

```jsonc
"bluetooth": {
  // Where completed Bluetooth transfers are moved. Absolute path or `~/...`; created if missing.
  "downloads_dir": "~/Downloads/bluetooth",
  // Program that opens a completed transfer's folder. May include arguments.
  "opener": "nautilus"
}
```

- Both keys are strings. Missing keys use the defaults above.
- `downloads_dir`: trimmed; `~` or `~/...` expands `$HOME`; absolute paths are accepted as-is.
  Empty, relative paths, or `~` without a home fall back to `~/Downloads/bluetooth` with a one-time warning,
  matching the other settings files.
- `opener`: trimmed; empty falls back to `nautilus` with a warning. Parsed into program plus
  arguments with whitespace splitting that honours single quotes, double quotes and backslash
  escapes (no shell). Unclosed quotes make the value invalid and fall back to the default with a
  warning.
- The canonical default text in `crates/omn-config/src/defaults.rs` (`BAR_SETTINGS`) gains the
  commented `bluetooth` block so a first run writes it. Existing files are left untouched until
  an edit writes the `bluetooth.*` leaves through `omn_config::set_path`, preserving comments,
  key order and unknown keys.

## Bar behaviour

### Opening the completed transfer's folder

- `panel::open_file_location` resolves the transfer's parent directory as today, then builds the
  command from the live opener setting: parsed program + arguments, with the directory appended
  as the final argument.
- The program is spawned directly with `std::process::Command`; no shell, no `xdg-open`. The child
  is waited in a short-lived thread as today. Spawn failure logs
  `omn-bar: bluetooth: open location …` with the directory and the OS error.
- Missing opener does not hide the button or disable transfers; the press logs the failure like
  any other launch error.
- Example: default `nautilus` with `/home/me/Downloads/bluetooth` runs `nautilus /home/me/Downloads/bluetooth`.
  `nautilus --new-window` runs `nautilus --new-window <folder>`.

### Receiving files

- OBEX keeps writing into obexd's allowed root (`~/.cache/obexd`) and moving/copying the completed
  file into the downloads folder with the existing unique-name rule.
- The destination is resolved from the live setting when the transfer completes, so changing the
  folder while a transfer is active only affects the destination selected at completion time.
  `finalize_completed` already creates the destination directory; its `create_dir_all` now covers
  the configured path.
- `ObexHost` receives a destination provider from the bar rather than reading a file. The provider
  thread gets the shared Bluetooth settings handle; no file is read on the UI or provider threads.

### Live application

- `settings::Saved` gains `bluetooth: BluetoothSettings` (the raw/validated strings).
- The `Borders` handle, already shared with every panel and the provider wiring, carries the
  Bluetooth settings behind an `Arc<RwLock<…>>` like language/effects. It exposes the opener
  command and resolved downloads folder.
- The existing 2 s `settings.jsonc` watcher calls `borders.remember_bluetooth(saved.bluetooth)`.
  Panels read the opener at press time, and OBEX reads the destination provider at completion
  time, so both apply without a provider restart or repaint.
- `~`/home expansion happens when resolving the path (using `$HOME`), not when saving.

## Settings app

### Navigation and page

- Add `Page::Bluetooth` to the sidebar, ordered: Bar, Dock, Bluetooth, Effects, Lens. Header title
  and accessible name `Bluetooth`; key `nav-bluetooth`.
- Add a Rune-drawn `SidebarIcon::Bluetooth` Bluetooth rune. Because the Bluetooth icon constraint
  forbids `stroke_svg`/SVG assets for built-in Bluetooth glyphs, it is drawn with
  `Shape::stroke_with` polylines on the same 24 px grid, in the existing settings icon slot,
  colour and stroke conventions.
- Page body (key `bluetooth-page`), a vertical form using the existing tile/field styles:
  - Section `Downloads` or `File transfers`.
  - **Downloads folder**: label, text field (`key "bluetooth-downloads"`, accessible label
    `Downloads folder`, placeholder `~/Downloads/bluetooth`), and a small hint that absolute paths and
    `~/...` are accepted and the folder is created when needed.
  - **Open with**: short help text immediately above the field:
    `Program that opens the folder. Examples: nautilus, dolphin, thunar, nemo. Arguments are allowed, e.g. nautilus --new-window.`
    Then the text field (`key "bluetooth-opener"`, accessible label `Open downloads with`,
    placeholder `nautilus`).
  - A `Save` button (`key "bluetooth-save"`, accessible label `Save Bluetooth settings`) that
    commits both fields; pressing Return in either field also commits.

### Editing, saving and errors

- Both fields bind to `TextEdit` buffers in `App`; typing only updates the draft and does not
  queue writes (so partially typed paths never become the live destination).
- On Save/Return, validate drafts:
  - downloads folder trimmed must be absolute or start with `~/` (or be `~`); empty is invalid;
  - opener trimmed must parse into a non-empty program with balanced quotes.
  On a validation error, show the existing inline error banner and keep the drafts; do not queue
  a job.
- A valid press updates the displayed values, bumps the generation and queues one
  `Job::Bluetooth` carrying both strings. The UI thread performs no file work.
- The worker reads the current bar `settings.jsonc` (or `BAR_SETTINGS` default when missing),
  applies `set_path` for `bluetooth.downloads_dir` and `bluetooth.opener`, validates the result as
  a JSON object and writes atomically once. Failure leaves the file untouched and reports the path;
  success echoes `Saved::Bluetooth` with both values.
- On a latest failure, the drafts restore the last successfully saved values and the inline error
  names the file; on success the saved values update.
- `DiskState` / `read_bar_settings` read the `bluetooth` block with the same defaults and
  warnings as the bar. External watcher refreshes (for example a Theme toggle rewriting
  `settings.jsonc`) update the saved Bluetooth values; they replace a field's draft only when that
  field has no unsaved local edit, so a watcher refresh cannot clobber typing. On a refresh the
  drafts showing untouched saved text follow the new on-disk value.

## Files touched

- `crates/omn-config/src/defaults.rs` — canonical `bluetooth` block in `BAR_SETTINGS`.
- `crates/omn-bar/src/theme/settings.rs` — Bluetooth settings parse/validate, shared handle,
  `Borders` accessors, watcher remember, tests.
- `crates/omn-bar/src/runtime/config_watch.rs` — remember Bluetooth settings on reload.
- `crates/omn-bar/src/runtime/mod.rs`, `runtime/providers.rs`,
  `modules/bluetooth/provider.rs` — pass the shared Bluetooth settings/destination provider into
  `ObexHost` wiring.
- `crates/omn-bar/src/modules/bluetooth/service/obex.rs` — destination provider at completion
  instead of a fixed `PathBuf`; tests update the provider live.
- `crates/omn-bar/src/modules/bluetooth/panel.rs` — direct opener spawning and command parsing;
  read live opener from panel state; tests for parsing/building and no-`xdg-open`; existing tests
  updated for the new handle accessor without changing panel layout.
- `crates/omn-settings-app/src/app.rs` — `Page::Bluetooth`, drafts/saved fields, DiskState/read,
  validate/save/complete/external handling.
- `crates/omn-settings-app/src/view.rs` — sidebar row/header, `bluetooth_page`, fields, hint, Save
  button, key handling.
- `crates/omn-settings-app/src/icons.rs` — Bluetooth sidebar glyph.
- `crates/omn-settings-app/src/worker.rs` — `Job::Bluetooth`, `Saved::Bluetooth`, atomic single-file
  edit, watcher tests.
- `crates/omn-settings-app/src/previews.rs` — `settings-bluetooth` scene with defaults and an
  edited example.
- `README.md`, `AGENTS.md` — document `settings.jsonc` `bluetooth` keys, the direct opener default
  and the Bluetooth settings page.

## Tests and verification

- `omn-bar` settings tests: defaults, valid absolute/`~/`/`~`, invalid path warning fallback,
  opener parsing (quotes, escapes, args, unclosed quote, empty → default), comment-preserving
  edit insertion, `remember_bluetooth`.
- `omn-bar` panel tests: opening builds `program args… <folder>` directly and never invokes
  `xdg-open`; quotes/args parsing; failure logging path is covered without spawning external
  programs (no test launches a real program).
- `omn-bar` OBEX tests: completion uses the live destination provider; changing it moves later
  transfers to the new folder; folder creation; unique names unchanged.
- `omn-settings-app` tests: read defaults/values/warnings; Bluetooth job preserves comments and
  unknown keys, edits only the two leaves, validates, reports failure without touching the file;
  validation rejects empty/relative/unclosed quote and accepts examples; validation error keeps
  drafts; completion restores on failure; external refresh respects dirty fields; view
  accessibility tree and scene render include sidebar/header/fields/help/Save; icon draws.
- Run `cargo test --workspace`, `cargo check -p omn-bar --all-targets`, and
  `scripts/verify-snapshots.sh`: no existing bar/Bluetooth snapshot should change because panel
  rendering is untouched; only new settings preview scene is added (not in the bar snapshot
  list). No existing `bluetooth-menu.png` or other Bluetooth snapshots change.
- Rebuild `target/debug/omn-bar` and `target/debug/omn-settings-app` for the user's live testing;
  ensure one bar process is running.
