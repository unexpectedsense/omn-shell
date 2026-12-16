# Dock Interaction Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Give `omn-dock` its four interactions — launch or focus, the window menu, `Pin It`/`Unpin It`, and `Close` — plus the running-app dots, the hover label and the dynamic row they need, so step 4 of `docs/dock-roadmap.md` is complete.

**Architecture:** `apps/` grows the join between a row entry and its windows, a Desktop-Entry `Exec` parser, the launcher seam, and a bounded catalog for unpinned running apps. `dock/` grows `Dock::set_state`, the dots and label, and a menu state with its pure placement; `runtime/` owns one menu overlay per display, the pin file writer and a `Mutex`-guarded row hub that turns pins plus windows into a row and pushes it once. The compositor and every process stay behind traits or short-lived threads, so the press path only computes and queues.

**Tech Stack:** Rust 2024, `serde_json` for the pin array, `std::process` for `Exec` and `sh`, `std::sync` for the row hub and the pin wake channel, Rune's `OverlayHandle::update_if`/`update`/`resize`/`set_placement`/`set_outside`.

**Spec:** `design/2026-12-15-dock-interaction.md`; the AGS references and the "Done when" list live in `docs/dock-roadmap.md` under "Step 4 — Interaction".

## Global Constraints

- Runtime dependencies stay `rune`, `serde_json` and `zbus`; `std::process` is allowed. No new crate.
- The dock must not import from `omn-bar`; the bar's verifier and captures stay byte-identical.
- No compositor call, process spawn, or `.desktop`/icon/file read on the UI thread during a frame, input or animation. The one exception is the pin toggle's single read plus one atomic temp-and-rename on the press that flips it.
- No polling. The config watcher waits on a channel with a 2 s timeout; a press wakes it, and the stamp check still decides whether to read.
- Tests never run `niri msg`, `mmsg`, `hyprctl`, `gio`, `gtk-launch` or a real app; every compositor and launcher test drives a fake.
- Fixtures use invented ids, names, titles, paths and commands. No personal data.
- Warnings are one line each on stderr, prefixed `omn-dock: `, and never one per frame or per window event.
- Run `cargo fmt --check -p omn-dock`, `cargo test --workspace`, `cargo clippy -p omn-dock -p omn-theme --all-targets`, `scripts/verify-snapshots.sh` and `scripts/verify-dock-snapshots.sh` before the closing commit. The bar's snapshots must print identical throughout.
- Commit style: Conventional Commits scoped `(dock)`.
- Do not push. Step 4's box is ticked only by the closing commit.

## Review Focus

- The join: a `LocalSend` pin (id ≠ app id) dots, focuses and un-dots from a `localsend_app` window; unrelated classes do not match; the class pass runs only after the stem and `Name` passes.
- Launch order: focus beats everything; a pin's `cmd` beats the `.desktop` `Exec`; `Exec` beats the id; a failed parse or spawn reaches the `sh` fallback; no second instance while a window runs. Every path works with a POSIX `sh` and `PATH`, not only NixOS.
- The dynamic row: pins give the surface its width before their resolution lands; a window widens it and a closed window narrows it; the dock hides only with no pins **and** no windows; a reload never rebuilds from the pin count and drops running entries.
- The pin write: comments, key order and every other key survive; the array alone is replaced; a missing key falls back to `Config::render`; a file that does not parse is never overwritten; the rename is atomic; a press wakes the watcher once.
- The menu: one snapshot per open; focus marks update in place; a window-count change, a row change, a config reload, a dock hide, Escape, an outside press and every action close it; a second right press on the icon reaches the outside catcher (the icon is not a hole) and closes it.
- The label: 34 pt of headroom is reserved whenever `tooltip.enabled` is on, the pill keeps its absolute distance from the bottom edge, the label sits above the peak and does not follow one icon's rise; turning it off returns the old surface height.
- No UI-thread I/O: the view reads state only, menus never touch a file, and `niri msg`/`sh`/`Exec` run on short-lived threads.

## File Structure

New and changed files, and the one place this plan tightens the design's seams:

- `crates/omn-dock/src/apps/mod.rs` — `Entry` grows the join, launch and pin fields; `matches`; the shared icon candidates.
- `crates/omn-dock/src/apps/desktop.rs` — the third `find` pass by `StartupWMClass`.
- `crates/omn-dock/src/apps/launch.rs` — `Action`, `Job`, `Launcher`, `Spawn`, test `Fake`, `action`, `exec_argv`.
- `crates/omn-dock/src/apps/running.rs` — `Catalog`, `Resolved`, `running`.
- `crates/omn-dock/src/apps/pins.rs` — the `Pins` trait and the pure `replace_pins` scanner. The design put the whole file in `runtime/`; the layer rule (`dock/` may not name `runtime/`) means the trait and the pure text edit live under `apps/`, and only the file board lives in `runtime/pins.rs`.
- `crates/omn-dock/src/apps/fixtures.rs` — the new `Entry` fields for the eight scene apps.
- `crates/omn-dock/src/dock/layout.rs` — `Geometry.tooltip`, `with_tooltip`, the enlarged `headroom`/`window_h`, the tooltip and dot constants.
- `crates/omn-dock/src/dock/config.rs` — `dots` and `tooltip`, their parse/render, the geometry they ask for.
- `crates/omn-dock/src/dock/mod.rs` — `dots`, `tooltip`, `join`, `set_state`, `set_config`, `activate`, `last_action`, `with_launcher`, `with_menu`, `with_display`; `pressed`/`press` removed.
- `crates/omn-dock/src/dock/menu.rs` — `Menu` state, `Line`, `height`, `placement`, `hole`, `view`, `on_key`, `outside_press`, row actions.
- `crates/omn-dock/src/dock/view.rs` — the dots, the hover label, and the press handlers that call `activate`/`open_menu`.
- `crates/omn-dock/src/dock/theme.rs` — `text`, `dot`, `accent` for the menu and label.
- `crates/omn-dock/src/dock/previews.rs` — every scene reserves the tooltip headroom.
- `crates/omn-dock/src/runtime/menu.rs` — the one menu overlay per display. The design said `dock/menu.rs` owns the overlay; `App::overlay` needs the runtime's `App`, so the state and view stay in `dock/menu.rs` and the `OverlaySpec` is built here, exactly like the bar's `runtime/overlays.rs`.
- `crates/omn-dock/src/runtime/row.rs` — `Layout`, `layout`, `Hub`, the single row push, the menu close rules.
- `crates/omn-dock/src/runtime/pins.rs` — `PinBoard` and its read/write/rename.
- `crates/omn-dock/src/runtime/mod.rs` — the board, menus, hub, watcher and subscription; the old `visible`/`plan`/`apply`/`deliver_windows` go.
- `crates/omn-dock/src/main.rs` — the module list and crate docs.
- `crates/omn-dock/src/apps/mod.rs` tests, `dock/tests.rs`, `dock/config.rs` tests, `runtime/*` tests.
- `README.md`, `AGENTS.md`, `docs/dock-roadmap.md` — behaviour, layout, and the step-4 tick.
- `scripts/verify-dock-snapshots.sh`, `crates/omn-dock/snapshots/*.png`, `SHA256SUMS` — the taller captures.

Design refinements recorded here so the builder does not rediscover them:

- `menu::placement` takes the card height as a parameter; the design's signature is missing it and cannot return a `Rect` without it. `item_half_width` is dropped because it never changes the result.
- `exec_argv` takes `name`, `icon` and the `.desktop` path instead of a whole `Desktop`, because `Entry` keeps only the fields the parser reads.
- `Dock::tooltip` mirrors `geometry.tooltip > 0.0`. Only `rebuild` (from `set_state`'s geometry) writes it, so the headroom and the drawn label cannot disagree; `set_config` does not touch it.
- `apps/pins.rs` + `runtime/pins.rs` as described above.

---

### Task 1: The join, the `Entry` fields, and the class pass

**Files:**
- Modify: `crates/omn-dock/src/apps/mod.rs`
- Modify: `crates/omn-dock/src/apps/desktop.rs`
- Modify: `crates/omn-dock/src/apps/fixtures.rs`

**Interfaces:**
- Consumes: `wm::Window { app_id, .. }`, `desktop::Desktop`, `icons::Roots`.
- Produces: `Entry { id, name, class, desktop: Option<PathBuf>, stem, icon_name, exec, cmd, pin_id, pin_cmd, pinned, icon }`, `Entry::matches(&self, &wm::Window) -> bool`, `desktop::find` with the `StartupWMClass` third pass.

- [ ] **Step 1: Write the failing tests**

In `apps/mod.rs`, add a window helper and the join cases:

```rust
fn window(app_id: &str) -> crate::wm::Window {
    crate::wm::Window {
        id: "1".to_owned(),
        app_id: app_id.to_owned(),
        title: "Invented".to_owned(),
        focused: false,
        urgent: false,
        output: None,
    }
}

#[test]
fn the_join_tries_the_id_the_class_and_the_file_stem_case_insensitively() {
    let entry = entry_with("LocalSend", Some("LOCALSEND_APP"), Some("LocalSend"));
    assert!(entry.matches(&window("localsend_app")));
    assert!(entry.matches(&window("LocalSend")));
    assert!(entry.matches(&window("LocalSend.desktop")));
    assert!(!entry.matches(&window("org.example.Other")));
}
```

`entry_with(id, class, stem)` builds an `Entry` with the new fields; keep every field explicit so a
change fails to compile. The `stem` is the file stem without `.desktop`; the suffixed window cases
exercise `normalise`, which strips the suffix on both sides.

In `apps/desktop.rs`, add the ordering tests:

```rust
#[test]
fn find_matches_the_stem_then_the_name_then_the_class() {
    let dir = scratch("passes");
    write(&dir, "fixture_app.desktop", "[Desktop Entry]\nName=Fixture App\n");
    write(&dir, "by-name.desktop", "[Desktop Entry]\nName=Wanted\n");
    write(&dir, "by-class.desktop", "[Desktop Entry]\nName=Other\nStartupWMClass=Wanted\n");
    assert_eq!(find("Fixture_App", &[dir.clone()]).unwrap().0, dir.join("fixture_app.desktop"), "the stem");
    assert_eq!(find("Fixture App", &[dir.clone()]).unwrap().0, dir.join("fixture_app.desktop"), "the name");
    assert_eq!(find("Wanted", &[dir.clone()]).unwrap().0, dir.join("by-name.desktop"), "the name beats the class");
    assert_eq!(find("wanted-class", &[dir.clone()]).unwrap(), None);
    drop(fs::remove_dir_all(dir));
}

#[test]
fn find_reaches_a_startup_class_after_both_earlier_passes() {
    let dir = scratch("class-pass");
    // Neither the stem (`localsend`) nor the `Name` (`LocalSend`) is `localsend_app`, so only the
    // third pass can answer.
    write(&dir, "localsend.desktop", "[Desktop Entry]\nName=LocalSend\nStartupWMClass=localsend_app\n");
    let (path, desktop) = find("localsend_app", &[dir.clone()]).expect("the class pass");
    assert_eq!(path, dir.join("localsend.desktop"));
    assert_eq!(desktop.class.as_deref(), Some("localsend_app"));
    drop(fs::remove_dir_all(dir));
}
```

The first test's `find("Wanted")` resolves `by-name` by `Name` even though `by-class` carries
`StartupWMClass=Wanted`, which already proves the class pass runs after the `Name` pass and not as
another test inside one walk; `find("Fixture_App")` hits the stem pass and `find("Fixture App")` the
name pass on the same file, so each pass is exercised on its own. The second test is the class-only
lookup. `find("wanted-class")` matches nothing, so a needle that looks like a class but is not one
still misses.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock apps::`
Expected: FAIL — `Entry` has no new fields, `matches` and the class pass do not exist.

- [ ] **Step 3: Implement the fields, the join and the pass**

`Entry` becomes:

```rust
pub(crate) struct Entry {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) class: Option<String>,
    pub(crate) desktop: Option<PathBuf>,
    pub(crate) stem: Option<String>,
    pub(crate) icon_name: Option<String>,
    pub(crate) exec: Option<String>,
    pub(crate) cmd: Option<String>,
    pub(crate) pin_id: String,
    pub(crate) pin_cmd: Option<String>,
    pub(crate) pinned: bool,
    pub(crate) icon: IconSource,
}
```

`matches` normalises the window's `app_id` once and compares it with the normalised `id`, `class` and `stem`, in that order. Keep `normalise` the only case folder.

`resolve` keeps `(path, desktop)` from `find`, sets `desktop = Some(path.clone())`, `stem = path.file_stem().to_str()`, `icon_name = desktop.icon`, `exec = desktop.exec`, `pin_id = pin.id.clone()`, `pin_cmd = pin.cmd.clone()`, `pinned = true`. The no-`.desktop` branch sets `pin_id = pin.id`, `pin_cmd = pin.cmd`, `pinned = true`, and leaves the new `Option`s `None`.

Factor the icon candidate list into one helper used by `resolve` and the catalog:

```rust
fn icon_candidates<'a>(
    id: &'a str,
    class: Option<&'a str>,
    icon: Option<&'a str>,
    special: &'a BTreeMap<String, String>,
) -> (Vec<&'a str>, Vec<&'a str>)
```

The first vector is the `specialIcon` names in order (id, class), the second is the full candidate list (specials, the `Icon` key, the id), de-duplicated by the caller. `resolve` keeps its warnings; `running` will use the chosen name without them.

In `desktop::find`, after the `Name` loop, add the same walk testing `desktop.class.as_deref().is_some_and(|class| class.eq_ignore_ascii_case(needle))`. Do not merge the three passes: first match wins per pass.

Update `fixtures::entry` to the new fields:

```rust
Entry {
    id: format!("fixture-{letter}"),
    name: format!("Fixture {}", letter.to_ascii_uppercase()),
    class: None,
    desktop: None,
    stem: Some(format!("fixture-{letter}")),
    icon_name: None,
    exec: None,
    cmd: None,
    pin_id: format!("fixture-{letter}"),
    pin_cmd: None,
    pinned: true,
    icon: IconSource::Fixture(icon(index)),
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock apps::` and `cargo test -p omn-dock dock::`
Expected: PASS; the scene fixtures still draw.

- [ ] **Step 5: Commit**

```bash
# The design note and this plan land with the first commit, as the step-3 precedent did.
git add crates/omn-dock/src/apps/mod.rs crates/omn-dock/src/apps/desktop.rs \
  crates/omn-dock/src/apps/fixtures.rs \
  design/2026-12-15-dock-interaction.md docs/superpowers/plans/2026-12-15-dock-interaction.md
git commit -m "feat(dock): join each row entry to its windows"
```

---

### Task 2: The Desktop-Entry `Exec` parser

**Files:**
- Create: `crates/omn-dock/src/apps/launch.rs` (the parser only in this task)
- Modify: `crates/omn-dock/src/apps/mod.rs` (add `pub(crate) mod launch;`)

**Interfaces:**
- Consumes: nothing but `std::path::Path`.
- Produces: `pub(crate) fn exec_argv(exec: &str, name: &str, icon: Option<&str>, desktop: &Path) -> Result<Vec<String>, ()>`.

- [ ] **Step 1: Write the failing tests**

Add a table in `launch.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn argv(exec: &str, name: &str, icon: Option<&str>) -> Result<Vec<String>, ()> {
        exec_argv(exec, name, icon, Path::new("/apps/fixture.desktop"))
    }

    #[test]
    fn plain_arguments_and_double_quotes_tokenise() {
        assert_eq!(argv("fixture --new", "Fixture", None).unwrap(), ["fixture", "--new"]);
        assert_eq!(argv("fixture \"a b\"", "Fixture", None).unwrap(), ["fixture", "a b"]);
        assert_eq!(argv("fixture \"\"", "Fixture", None).unwrap(), ["fixture"]);
        // A single quote is not one of the spec's quotes, so an apostrophe stays literal.
        assert_eq!(argv("fixture it's", "Fixture", None).unwrap(), ["fixture", "it's"]);
    }

    #[test]
    fn the_general_escapes_run_before_tokenising() {
        // `\s` is a space by the time the arguments split, so it separates `C:\tmp` and `dir`.
        assert_eq!(argv(r#"fixture C:\\tmp\sdir"#, "Fixture", None).unwrap(), ["fixture", "C:\\tmp", "dir"]);
        // Quoting happens after that pass, so a quoted `\t` is a tab inside one argument.
        assert_eq!(argv(r#"fixture "a\tb""#, "Fixture", None).unwrap(), ["fixture", "a\tb"]);
    }

    #[test]
    fn field_codes_expand_or_are_removed() {
        assert_eq!(argv("fixture %f %U", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(argv("fixture %i", "Fixture", Some("fixture-icon")).unwrap(), ["fixture", "--icon", "fixture-icon"]);
        assert_eq!(argv("fixture %i", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(argv("fixture %c %k", "Fixture App", None).unwrap(), ["fixture", "Fixture App", "/apps/fixture.desktop"]);
        assert_eq!(argv("fixture %d %D %n %N %v %m", "Fixture", None).unwrap(), ["fixture"]);
        assert_eq!(argv("fixture 100%%", "Fixture", None).unwrap(), ["fixture", "100%"]);
        assert_eq!(argv("fixture %%f", "Fixture", None).unwrap(), ["fixture", "%f"], "expanded once");
    }

    #[test]
    fn an_unknown_code_or_an_empty_command_rejects_the_exec() {
        assert!(argv("fixture %z", "Fixture", None).is_err());
        assert!(argv("fixture %", "Fixture", None).is_err());
        assert!(argv("", "Fixture", None).is_err());
        assert!(argv("   ", "Fixture", None).is_err());
    }

    #[test]
    fn a_quoted_dollar_keeps_the_literal_dollar() {
        // The value holds `"\\$HOME"`; the general pass makes it `"\$HOME"`, then quoting makes
        // the argument `$HOME`.
        assert_eq!(argv(r#"fixture "\\$HOME""#, "Fixture", None).unwrap(), ["fixture", "$HOME"]);
        // A single `\$` is not one of the five string escapes, so the Exec is rejected and the
        // launch falls back to `sh -c`.
        assert!(argv(r#"fixture "\$HOME""#, "Fixture", None).is_err());
    }
}
```

Use raw strings so the backslashes in the test source are the ones the spec sees.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock apps::launch`
Expected: FAIL — the module and `exec_argv` do not exist.

- [ ] **Step 3: Implement `exec_argv`**

Three passes, in this order, each a small function:

1. `unescape_general`: one pass over the whole value, quotes or not — the design's order puts
   the string escapes before the quoting rules. `\\`, `\s`, `\n`, `\t`, `\r` are the five
   escapes; any other backslash — including `\"`, `` \` ``, `\$` — is an error, and so is a
   backslash at end of line. The reader in `desktop.rs` returns the raw value, so this pass is
   the only one that unescapes them. A file that writes a quoted `$` the spec's way carries
   `\\$`, which this pass leaves as `\$` for the tokeniser; a file that writes a bare `\$` is
   rejected and its launch reaches the `sh -c` fallback.
2. `tokenise`: split on unquoted spaces, `"` toggles quoting, inside quotes `\"`, `` \` ``, `\$`,
   `\\` are the quoted escapes and any other backslash is kept literal; an unclosed quote is an
   error. A single quote is not a quote here, so an apostrophe stays literal. Empty tokens
   from `""` are dropped. This is why the quoted `\$` case keeps its dollar.
3. `fields`: for each token, walk it once left to right: `%%` → `%`; `%f/%F/%u/%U` → empty;
   `%i` → `--icon` and the `Icon` value as a separate argument (or nothing); `%c` → `name`; `%k` →
   the path; `%d/%D/%n/%N/%v/%m` → empty; any other `%x`, and a trailing `%`, → error. Appended
   text is never rescanned, so `%%f` is a literal `%f`. Drop a token that becomes empty, and
   reject an empty result.

`%i` is the only code that can produce two arguments; when it appears inside a longer token, expand
it in place as two tokens only when the token is exactly `%i`, otherwise reject as invalid. That is
the spec's "`%F`, `%U` and `%i` may only be used as an argument on their own", kept strict for `%i`
only; the permissive file/URL codes are simply dropped.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock apps::launch`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/apps/launch.rs crates/omn-dock/src/apps/mod.rs
git commit -m "feat(dock): parse .desktop Exec lines"
```

---

### Task 3: The launcher seam and the action order

**Files:**
- Modify: `crates/omn-dock/src/apps/launch.rs`

**Interfaces:**
- Consumes: `apps::Entry`, `wm::Window`, `exec_argv`.
- Produces: `Action { Focus(String), Run { argv: Vec<String>, fallback: String }, Shell(String), Nothing }`, `Job { Run { .. }, Shell(String) }`, `pub(crate) trait Launcher: Send + Sync { fn submit(&self, job: Job) -> bool; }`, `Spawn`, test `Fake` with `jobs()`, `pub(crate) fn action(entry: &Entry, windows: &[wm::Window]) -> Action`.

- [ ] **Step 1: Write the failing tests**

```rust
fn entry(exec: Option<&str>, cmd: Option<&str>, id: &str) -> Entry { /* all fields explicit */ }

#[test]
fn focus_beats_a_cmd_which_beats_the_exec_which_beats_the_id() {
    let windows = [window("1", "localsend")];
    let e = entry(Some("fixture --new"), Some("fixture --cmd"), "LocalSend");
    assert_eq!(action(&e, &windows), Action::Focus("1".to_owned()));

    let e = entry(Some("fixture --new"), Some("fixture --cmd"), "LocalSend");
    assert_eq!(action(&e, &[]), Action::Shell("fixture --cmd".to_owned()));
}

#[test]
fn the_exec_runs_directly_and_falls_back_to_its_shell_text() {
    let e = entry_with_desktop("fixture --new", "/apps/fixture.desktop");
    let Action::Run { argv, fallback } = action(&e, &[]) else { panic!("not a run") };
    assert_eq!(argv, ["fixture", "--new"]);
    assert_eq!(fallback, "fixture --new");
}

#[test]
fn an_unparsable_exec_is_the_shell_fallback() {
    let e = entry_with_desktop("fixture %z", "/apps/fixture.desktop");
    assert_eq!(action(&e, &[]), Action::Shell("fixture %z".to_owned()));
}

#[test]
fn an_entry_with_no_data_but_an_id_is_a_shell_of_the_id() {
    let e = entry(None, None, "org.example.Gone");
    assert_eq!(action(&e, &[]), Action::Shell("org.example.Gone".to_owned()));
}

#[test]
fn an_entry_with_no_data_at_all_is_nothing() {
    let e = entry(None, None, "");
    assert_eq!(action(&e, &[]), Action::Nothing);
}

#[test]
fn the_fake_launcher_records_queued_jobs_and_starts_nothing() {
    let fake = Fake::default();
    assert!(fake.submit(Job::Shell("fixture".to_owned())));
    assert_eq!(fake.jobs(), vec![Job::Shell("fixture".to_owned())]);
}
```

`entry_with_desktop` sets `desktop = Some(path)`, `exec`, `name`, `icon_name` and the join fields; `entry` uses the same helper with `None`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock apps::launch`
Expected: FAIL — `Action`, `action`, `Launcher`, `Job` and `Fake` do not exist.

- [ ] **Step 3: Implement the seam**

`action` reads the entry in the roadmap's order: the first matching window (`entry.matches`) → `Focus(window.id)`; `entry.cmd` → `Shell`; `entry.exec` → `Run` with `exec_argv`, or `Shell(exec)` when the parse fails; a non-empty `id` → `Shell(id)`; otherwise `Nothing`. `exec_argv` takes `entry.desktop.as_deref().unwrap_or(Path::new(""))` so `%k` expands to nothing when an entry somehow carries `Exec` without a path.

`Spawn` is a unit struct. `submit` spawns one named thread per job (`omn-dock-launch`); on it:

```rust
match job {
    Job::Shell(command) => {
        let mut shell = Command::new("sh");
        shell.arg("-c").arg(command);
        run(&mut shell, home.as_deref());
    }
    Job::Run { argv, fallback } => {
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        if run(&mut command, home.as_deref()).is_err() {
            let mut shell = Command::new("sh");
            shell.arg("-c").arg(&fallback);
            run(&mut shell, home.as_deref());
        }
    }
}
```

`run` sets `current_dir(home)` when known and `stdin`/`stdout`/`stderr` to `Stdio::null()`, then
`status()` and waits. A direct spawn error is returned so the caller can run the fallback. `home` is
`rune::dirs::home()` resolved **inside** the spawned thread, so the press path never reads the
filesystem. `submit` returns whether the thread started, never whether the app did.
The thread waits for the child so a launcher that does not fork is reaped; the app keeps running
if the dock exits, and a session-long app keeps one thread alive until it exits. `Action` and `Job`
derive `Clone, Debug, PartialEq, Eq`.

Every path is portable: the direct case is `std::process` plus `$PATH` (the inherited environment,
never a hard-coded path), the shell case is a POSIX `sh -c`, and nothing calls `gio`, `gtk-launch`,
`xdg-open`, systemd or a Nix-specific command. `Exec` paths are usually absolute (NixOS store paths);
bare names resolve through the desktop session's `$PATH`. A `DBusActivatable=true` app is launched
through its `Exec`; confirming that choice on a real install is left to the step-9 parity gate.

`Fake` is `#[cfg(test)]`, holds `Mutex<Vec<Job>>`, and `jobs()` clones it.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock apps::launch`
Expected: PASS, no process started.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/apps/launch.rs
git commit -m "feat(dock): add the launcher seam and action order"
```

---

### Task 4: The running row and its bounded catalog

**Files:**
- Create: `crates/omn-dock/src/apps/running.rs`
- Modify: `crates/omn-dock/src/apps/mod.rs` (add `pub(crate) mod running;`)

**Interfaces:**
- Consumes: `apps::Entry`, `apps::desktop`, `apps::icons`, `wm::Window`.
- Produces: `pub(crate) fn running(catalog: &mut Catalog, pinned: &[Entry], windows: &[Window], special: &BTreeMap<String, String>) -> Vec<Entry>`; `Catalog::new(dirs, roots)`, `Catalog::from_env()`, `Catalog::clear()`, `Catalog::len()`.

- [ ] **Step 1: Write the failing tests**

Use a scratch `applications` directory and a custom `icons::Roots` exactly like `apps/mod.rs`'s tests. Invent `localsend_app.desktop` with `Name=LocalSend`, `Icon=localsend`, `Exec=localsend %U`, `StartupWMClass=localsend_app`, and `other.desktop` with `Name=Other`, `Icon=other`, `Exec=other`.

```rust
#[test]
fn a_pinned_window_is_skipped_by_the_join_not_by_its_id() {
    let pinned = [pinned_local_send()]; // id LocalSend, class localsend_app, stem LocalSend
    let row = running(&mut catalog, &pinned, &[window("1", "localsend_app")], &BTreeMap::new());
    assert!(row.is_empty(), "the LocalSend pin owns this window");
}

#[test]
fn running_apps_keep_window_order_and_appear_once() {
    let windows = [window("1", "other"), window("2", "localsend_app"), window("3", "other")];
    let row = running(&mut catalog, &[], &windows, &BTreeMap::new());
    let ids: Vec<&str> = row.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids, ["other", "localsend_app"]);
    assert_eq!(row[1].name, "LocalSend");
    assert_eq!(row[1].pin_id, "localsend_app");
    assert_eq!(row[1].pin_cmd, None);
    assert!(!row[1].pinned);
}

#[test]
fn an_app_without_a_desktop_pins_itself_with_its_id_as_the_command() {
    let row = running(&mut catalog, &[], &[window("1", "org.example.Gone")], &BTreeMap::new());
    assert_eq!(row[0].name, "org.example.Gone");
    assert_eq!(row[0].icon, IconSource::Missing);
    assert_eq!(row[0].pin_id, "org.example.Gone");
    assert_eq!(row[0].pin_cmd.as_deref(), Some("org.example.Gone"));
}

#[test]
fn the_catalog_is_bounded_at_sixty_four_ids() {
    let mut catalog = Catalog::new(dirs(), roots());
    for i in 0..64 {
        catalog.resolve(&format!("fixture-{i}"), &BTreeMap::new());
    }
    assert_eq!(catalog.len(), 64);
    catalog.resolve("fixture-64", &BTreeMap::new());
    assert_eq!(catalog.len(), 1, "the sixty-fifth id clears the map");
}
```

`Catalog::resolve` is `pub(crate)` and returns `Option<Resolved>` (a clone of the cached value), so
the bound is asserted directly; a miss is cached too, which is why every id above is a real slot.
`dirs()` and `roots()` are the module's own scratch helpers, copied from `apps/mod.rs`'s tests.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock apps::running`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement the catalog and `running`**

`Catalog` holds `dirs: Vec<PathBuf>`, `roots: icons::Roots`, `entries: HashMap<String, Option<Resolved>>`, and `order: VecDeque<String>`. `Resolved` keeps `name`, `class`, `desktop: Option<PathBuf>`, `stem`, `icon_name`, `exec`, `icon: IconSource`. On a new normalised app id, call `desktop::find(app_id, &self.dirs)` once; build the icon from the shared candidate list (special id/class, `icon_name`, app id) and `icons::find`; store `None` when no `.desktop` resolves. At 64 entries, clear the map and order (the design's simpler eviction), so the bound is hard and the next scan is one per live app.

`running` walks `windows` in order, normalises `app_id`, skips an id already emitted, skips a window matched by any pinned entry (`entry.matches`), resolves through the catalog, and builds:

- a resolved app: `id = window.app_id`, `name = resolved.name`, `class/stem/desktop/exec/icon_name`
  from the resolution, `cmd = None`, `pin_id = stem` or the app id when there is no stem,
  `pin_cmd = None` (the `.desktop` will resolve again on the next read), `pinned = false`,
  `icon = resolved.icon`.
- no resolution: the app id is the name, `IconSource::Missing`, `pin_id = app id`,
  `pin_cmd = Some(app id)`, and every `Option` field `None`.

No warnings: the fallback glyph is the notice, and a window event must not print.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock apps::running`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/apps/running.rs crates/omn-dock/src/apps/mod.rs
git commit -m "feat(dock): resolve unpinned running apps"
```

---

### Task 5: `dots`, `tooltip`, and the reserved headroom

**Files:**
- Modify: `crates/omn-dock/src/dock/layout.rs`
- Modify: `crates/omn-dock/src/dock/config.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs`

**Interfaces:**
- Consumes: `Config`.
- Produces: `TOOLTIP_HEADROOM = 34.0`, `TOOLTIP_TIP_GAP = 4.0`, `TOOLTIP_H = 20.0`, `DOT_SIZE = 3.0`, `DOT_CENTRE_FROM_BOTTOM = 2.5`; `Geometry { tooltip: f32, .. }`, `Geometry::with_tooltip(bool)`, `Config { dots: bool, tooltip: bool, .. }`, `Dock { dots: bool, tooltip: bool, .. }`, `Dock::set_config(&Config) -> bool`.

- [ ] **Step 1: Write the failing tests**

In `layout.rs`:

```rust
#[test]
fn the_tooltip_only_grows_the_surface_upward() {
    let plain = Geometry::from_icon_size(24.0, EXPANSION).with_items(15);
    let label = plain.with_tooltip(true);
    assert!(close(label.window_h() - plain.window_h(), 34.0), "+34 headroom");
    assert!(close(label.pill_rect()[1] - plain.pill_rect()[1], 34.0), "the pill rises");
    assert!(close(label.pill_rect()[3], plain.pill_rect()[3]), "same pill height");
    assert!(close(label.pill_rect()[0], plain.pill_rect()[0]), "same x");
    assert!(close(label.surface_w(), plain.surface_w()), "no wider");
}
```

In `config.rs`, add both keys to `every_key_is_read`, the default render, `the_rendered_file_round_trips_custom_values`, `the_dock_follows_the_config` and `reloading_a_running_dock_applies_the_keys`, and add:

```rust
#[test]
fn the_interaction_keys_parse_warn_and_default() {
    let (config, warnings) = Config::from_jsonc(r#"{"dots":{"show":false},"tooltip":{"enabled":false}}"#).unwrap();
    assert!(!config.dots && !config.tooltip);
    assert!(warnings.is_empty());
    assert_eq!(config.geometry().tooltip, 0.0, "no headroom");

    let (config, warnings) = Config::from_jsonc(r#"{"dots":{"show":"yes"},"tooltip":{"enabled":1}}"#).unwrap();
    assert!(config.dots && config.tooltip);
    assert_eq!(warnings.len(), 2);
}
```

In `dock/mod.rs` tests:

```rust
#[test]
fn set_config_applies_the_live_keys_without_touching_the_row() {
    let apps = apps::fixtures::apps(3);
    let mut dock = Dock::new(Geometry::from_icon_size(24.0, EXPANSION).with_items(3), Magnify::Full)
        .with_apps(Arc::new(apps.clone()));
    let config = Config { dots: false, mode: Magnify::InPlace, ..Config::default() };
    assert!(dock.set_config(&config));
    assert!(!dock.dots);
    assert_eq!(dock.mode, Magnify::InPlace);
    assert_eq!(*dock.apps, *apps);
    assert_eq!(dock.geometry.items, 3, "the row is untouched");
    assert!(!dock.set_config(&config), "a second identical application commits nothing");
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock dock::config dock::layout dock::tests`
Expected: FAIL — the fields and `with_tooltip` do not exist.

- [ ] **Step 3: Implement the keys and the geometry**

`Geometry` gains `pub(crate) tooltip: f32`; `from_icon_size` sets `0.0`; `with_tooltip(enabled)` sets `TOOLTIP_HEADROOM` or `0.0`. `headroom()` becomes:

```rust
(self.peak() + self.rise_max() - (self.icon + self.pad_top) + self.tooltip).max(0.0)
```

Nothing else moves: the pill and icons stay measured from the bottom edge, so only `window_h` grows.

`Config` gains `dots: bool` and `tooltip: bool`, both default `true`, parsed from `dots.show` and `tooltip.enabled` with `boolean(..., "dots.show", true, ..)` and the same for `tooltip.enabled`. `render()` emits both sections after `specialIcon`, with the exact comments in the design:

```jsonc
  // One 3 pt dot under each entry that has a window.
  "dots": {
    "show": {dots}
  },

  // The name label above the hovered icon. On, the surface reserves 34 pt above the pill.
  "tooltip": {
    "enabled": {tooltip}
  },
```

The `pinnedApps` comment loses "reserved for a later step" (a press writes the `cmd`) and its
"An empty list hides the dock" becomes the new rule: the dock hides only with no pins and no open
window. The `Config` struct's own `pinned` doc comment says the same.

`geometry()` adds `.with_tooltip(self.tooltip)`. `dock()` sets `dock.dots = self.dots`; the tooltip
comes from the geometry it just built, so `Config::dock()` has one path for it.

`Dock` gains:

```rust
pub(crate) dots: bool,
pub(crate) tooltip: bool,
```

`new` sets `dots = true` and `tooltip = geometry.tooltip > 0.0`. Add:

```rust
pub(crate) fn set_config(&mut self, config: &Config) -> bool {
    let mut changed = self.timing != config.timing
        || self.style != Style { glass: config.glass }
        || self.theme != config.theme
        || self.dots != config.dots;
    self.timing = config.timing;
    self.style = Style { glass: config.glass };
    self.theme = config.theme;
    self.dots = config.dots;
    // `mode` is live: today `reload` rebuilds on it, so ignoring it here would stop the key
    // applying between this task and Task 6. The settle is the interim pose update; Task 6
    // swaps it for `self.rebuild(self.geometry)`.
    if self.mode != config.mode {
        self.mode = config.mode;
        self.settle(self.pointer);
        changed = true;
    }
    changed
}
```

`tooltip` is not in `set_config`: it mirrors the geometry, and `set_state`/`rebuild` writes it in
Task 6. Until then the `reload` path below still builds the new geometry from the config, so the
key applies.

Keep `reload` for one more task as the interim runtime path, now built on `set_config`:

```rust
pub(crate) fn reload(&mut self, config: &Config) {
    self.set_config(config);
    let geometry = config.geometry();
    if geometry != self.geometry {
        // The whole-struct rebuild the step-3 `reload` wrote: it preserves the apps, the
        // backend, the windows, the icons, the waker and the scale. Deleted in Task 6, when the
        // row hub owns the geometry and the item count.
        ...the existing body...
    }
    self.load_icons();
}
```

Task 6 deletes `reload` and moves its three tests
(`reloading_a_running_dock_applies_the_keys`, `a_structural_reload_rests_the_row`,
`a_geometry_reload_keeps_the_backend_and_its_windows`) to `set_config`/`set_state` equivalents.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock dock::`
Expected: PASS; the config literals compile with the two new fields.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/dock/layout.rs crates/omn-dock/src/dock/config.rs \
  crates/omn-dock/src/dock/mod.rs
git commit -m "feat(dock): reserve headroom for the hover label"
```

---

### Task 6: `Dock::set_state`, the join cache, and `activate`

**Files:**
- Modify: `crates/omn-dock/src/dock/mod.rs`
- Modify: `crates/omn-dock/src/dock/view.rs`
- Modify: `crates/omn-dock/src/dock/tests.rs`
- Modify: `crates/omn-dock/src/dock/config.rs` (the moved `reload` tests)
- Modify: `crates/omn-dock/src/runtime/mod.rs` (the interim `apply` bridge)

**Interfaces:**
- Consumes: `apps::{Entry, launch::{Action, Job, Launcher}}`, `wm::{Window, Wm}`. The menu field and `with_menu`/`with_display` land in Task 9; this task adds only the display fields they set.
- Produces: `Dock::set_state(Arc<Vec<Entry>>, Vec<Window>, Geometry) -> bool`, `Dock::matching(usize) -> Vec<Window>`, `Dock::window_count(usize) -> usize`, `Dock::activate()`, `Dock::last_action: Option<Action>`, `Dock::with_launcher(Arc<dyn Launcher>)`, `Dock::rebuild(Geometry)`, `Dock::rebuild_join()`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_press_under_the_pointer_records_the_focus_action() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(8);
    let window = a_window("1", "fixture-a");
    let mut dock = Dock::new(g, Magnify::Full)
        .with_wm(Arc::new(crate::wm::Fake::new(vec![window.clone()])));
    // One push: the row, the window and the join must all land together, or `matching` is empty.
    assert!(dock.set_state(Arc::new(apps::fixtures::apps(8)), vec![window], g));
    dock.settle(Some(g.item_center(0)));
    dock.activate();
    assert_eq!(dock.last_action, Some(Action::Focus("1".to_owned())));
}

#[test]
fn a_press_outside_every_slot_records_nothing() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(Arc::new(apps::fixtures::apps(3)));
    dock.settle(Some(g.pill_rect()[0] / 2.0)); // left padding, outside every slot
    dock.activate();
    assert_eq!(dock.last_action, None);
}

#[test]
fn a_press_without_a_window_queues_the_launch_for_the_launcher() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let launcher = Arc::new(launch::Fake::default());
    let mut dock = Dock::new(g, Magnify::Full)
        .with_apps(Arc::new(apps::fixtures::apps(3)))
        .with_launcher(launcher.clone());
    dock.settle(Some(g.item_center(0)));
    dock.activate();
    // The fixture app has no `cmd`, `Exec` or window, so its id is the shell and the job is queued.
    assert_eq!(launcher.jobs(), vec![Job::Shell("fixture-a".to_owned())]);
    assert_eq!(dock.last_action, Some(Action::Shell("fixture-a".to_owned())));
}

#[test]
fn set_state_grows_and_shrinks_the_row_without_losing_the_apps() {
    let two = Geometry::from_icon_size(24.0, EXPANSION).with_items(2);
    let mut dock = Dock::new(two, Magnify::Full);
    let three = apps::fixtures::apps(3);
    let g3 = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    assert!(dock.set_state(Arc::new(three.clone()), Vec::new(), g3));
    assert_eq!(dock.geometry.items, 3);
    assert_eq!(dock.apps.len(), 3);
    assert_eq!(dock.geometry.window_h(), g3.window_h());
    let one = apps::fixtures::apps(1);
    let g1 = Geometry::from_icon_size(24.0, EXPANSION).with_items(1);
    assert!(dock.set_state(Arc::new(one), Vec::new(), g1));
    assert_eq!(dock.geometry.items, 1);
    let apps = dock.apps.clone();
    let windows = dock.windows.clone();
    let geometry = dock.geometry;
    assert!(!dock.set_state(apps, windows, geometry), "a repeat push commits nothing");
}
```

`a_window(id, app_id)` is the existing `dock/tests.rs` helper extended with the app id, which the
join needs; its four present call sites pass `"org.example.Editor"` to keep their meaning. The first test is the new home of the join; the old
`a_press_under_the_pointer_lands_on_the_drawn_icon` in `dock/tests.rs` keeps its coordinate setup
and changes one line: `pressed` is gone, so it asserts
`rt.state.last_action == Some(Action::Shell("fixture-h".to_owned()))` — the eighth fixture app,
unpinned, with no launcher installed, computes its shell action and records it.

Move the three `reload` tests as well:

- `reloading_a_running_dock_applies_the_keys` (config.rs) keeps its `set_config` half here and its
  geometry half becomes `set_state_applies_a_new_geometry_and_keeps_the_backend`: build a dock with
  a `Fake` wm and one window, push `set_state(apps, windows, g40)`, then assert the new
  `geometry.icon`, `wm.is_some()` and the window list.
- `a_structural_reload_rests_the_row` (config.rs) becomes
  `a_wider_row_keeps_the_pointer_settled`: settle at item 3, push 7 items at the same pointer,
  assert `geometry.items == 7`, `pointer` unchanged, `slots.len() == 7` and `gain == 0.0` for the
  centred anchor.
- `a_geometry_reload_keeps_the_backend_and_its_windows` (tests.rs) becomes a `set_state` push with
  `icon_size: 40.0`'s geometry, asserting both survive.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock dock::tests`
Expected: FAIL — `set_state`, `activate` and `last_action` do not exist.

- [ ] **Step 3: Implement the state**

Add `join: Vec<Vec<usize>>`, `launcher: Option<Arc<dyn Launcher>>`, `display_w/display_h`, `last_action: Option<Action>`; remove `pressed` and `press`; `new` initialises the new fields. `set_state`:

```rust
pub(crate) fn set_state(&mut self, row: Arc<Vec<Entry>>, windows: Vec<Window>, geometry: Geometry) -> bool {
    let mut changed = false;
    if geometry != self.geometry {
        self.rebuild(geometry);
        changed = true;
    }
    if *row != *self.apps || windows != self.windows {
        self.apps = row;
        self.windows = windows;
        self.rebuild_join();
        changed = true;
    }
    if changed {
        self.load_icons();
    }
    changed
}
```

`rebuild(geometry)` writes the new geometry, sets `tooltip = geometry.tooltip > 0.0`, and replaces
only the pose: `scales`, `expansion`, `offsets`, `pill`, `band`, `rises`, `slots`. Re-create the
per-icon `Live`s exactly as `Dock::new` does (`geometry.pose(None, self.mode)`, then one `Live` per
entry, `Live::new(pose.pill)`, …), then `self.settle(self.pointer)`; that one call snaps the pose to
the current pointer and handles the pointer anchor (`gain = 1.0` with the pointer inside, `0.0`
outside, `ramp = None`, `anchor_x`) through the path every other pose already uses. Everything else —
`backdrop`, `capture`, `sweep`, `anchor`, `timing`, `style`, `theme`, `wm`, `launcher`, `icons`,
`waker`, `scale` — is untouched. A geometry change under a still pointer lands immediately; there
is no second settle to call. `rebuild` does not load icons; `set_state` does after its own changes.

`set_apps` and `set_windows` become thin sugar over the same push, so no caller can leave the join
stale:

```rust
pub(crate) fn set_windows(&mut self, windows: Vec<Window>) -> bool {
    let apps = self.apps.clone();
    let geometry = self.geometry;
    self.set_state(apps, windows, geometry)
}
```

`set_apps` mirrors it with `self.windows.clone()`. The join is rebuilt from the apps and windows
with `entry.matches`:

```rust
fn rebuild_join(&mut self) {
    self.join = self.apps.iter().map(|entry| {
        self.windows.iter().enumerate()
            .filter(|(_, window)| entry.matches(window))
            .map(|(i, _)| i)
            .collect()
    }).collect();
}
```

`matching(i)` clones `windows[j]` for each `j` in `join[i]`; `window_count(i)` is `join[i].len()`.

`activate`:

```rust
pub(crate) fn activate(&mut self) {
    let Some(i) = self.pointer.and_then(|x| self.slot_at(x)) else { return };
    let Some(entry) = self.apps.get(i).cloned() else { return };
    let action = launch::action(&entry, &self.matching(i));
    match &action {
        Action::Focus(id) => { if let Some(wm) = &self.wm { wm.focus(id); } }
        Action::Run { argv, fallback } => {
            if let Some(launcher) = &self.launcher {
                launcher.submit(Job::Run { argv: argv.clone(), fallback: fallback.clone() });
            }
        }
        Action::Shell(command) => {
            if let Some(launcher) = &self.launcher {
                launcher.submit(Job::Shell(command.clone()));
            }
        }
        Action::Nothing => {}
    }
    self.last_action = Some(action);
}
```

The view's `pressed` handler becomes `s.activate(); tx.live_only();`. Add `open_menu` in Task 9,
not here. A `wm.focus`/`wm.close` that returns false and a `Launcher::submit` that returns false
each print one `omn-dock: ` warning on the press, never per frame; `last_action` records the
decision either way.

Delete `Dock::reload` and move its tests as described in Step 1. The runtime still has to apply a
reloaded file until Task 11 rewires it, so `apply` bridges with one push:

```rust
dock.update(move |s, _| {
    let apps = s.apps.clone();
    let windows = s.windows.clone();
    let geometry = config.geometry();
    let config_changed = s.set_config(&config);
    let state_changed = s.set_state(apps, windows, geometry);
    config_changed || state_changed
});
```

That keeps the old behaviour (items from the pin count) until the hub carries the dynamic row; the
`plan` resize, zone and show/hide stay as they are. Do not short-circuit the two calls.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock dock::tests`
Expected: PASS. The motion gate in `dock/motion_tests.rs` reads `Dock::new`/`settle` only, so it is unchanged.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/dock/mod.rs crates/omn-dock/src/dock/view.rs \
  crates/omn-dock/src/dock/tests.rs crates/omn-dock/src/dock/config.rs \
  crates/omn-dock/src/runtime/mod.rs
git commit -m "feat(dock): hold the row, the windows and the click action"
```

---

### Task 7: The pure pin text edit and the `Pins` trait

**Files:**
- Create: `crates/omn-dock/src/apps/pins.rs`
- Modify: `crates/omn-dock/src/apps/mod.rs` (add `pub(crate) mod pins;`)

**Interfaces:**
- Consumes: `apps::Pin`, `serde_json`.
- Produces: `pub(crate) trait Pins: Send + Sync { fn toggle(&self, pin: &Pin) -> io::Result<bool>; }`, `pub(crate) fn replace_pins(text: &str, pins: &[Pin]) -> Option<String>`.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn the_array_alone_is_replaced_and_every_comment_survives() {
    let text = "{\n  // before\n  \"pinnedApps\": [\n    { \"id\": \"old\" } // gone\n  ],\n  /* after */ \"theme\": \"dark\"\n}\n";
    let out = replace_pins(text, &[pin("new", None)]).expect("a key");
    assert!(out.contains("// before"), "{out}");
    assert!(out.contains("/* after */"), "{out}");
    assert!(!out.contains("old"), "{out}");
    assert!(out.contains("\"theme\": \"dark\""), "{out}");
    assert_eq!(out.matches("\"pinnedApps\"").count(), 1, "{out}");
}

#[test]
fn a_key_inside_a_string_or_a_comment_is_not_the_key() {
    let text = "{\n  // \"pinnedApps\": [1]\n  \"note\": \"pinnedApps: [2]\",\n  \"pinnedApps\": []\n}\n";
    let out = replace_pins(text, &[pin("new", None)]).unwrap();
    assert!(out.contains("// \"pinnedApps\": [1]"));
    assert!(out.contains("\"note\": \"pinnedApps: [2]\""));
    assert!(out.contains("\"pinnedApps\": [{\"id\":\"new\"}]"));
}

#[test]
fn a_file_without_the_key_is_not_edited() {
    assert_eq!(replace_pins("{\"theme\":\"dark\"}", &[]), None);
}

#[test]
fn a_trailing_comma_after_the_array_survives_and_a_cmd_renders() {
    let text = "{\n  \"pinnedApps\": [\n    { \"id\": \"old\" }\n  ],\n  \"theme\": \"dark\",\n}\n";
    let out = replace_pins(text, &[pin("new", Some("sh -c hi"))]).unwrap();
    assert!(out.contains("\"pinnedApps\": [{\"id\":\"new\",\"cmd\":\"sh -c hi\"}]"), "{out}");
    assert!(out.contains("],\n  \"theme\": \"dark\",\n}"), "the comma after the array stays: {out}");
}

#[test]
fn a_bracket_inside_a_string_in_the_array_does_not_close_it() {
    let text = "{\n  \"pinnedApps\": [\n    { \"id\": \"a[b]c\" },\n    { \"id\": \"d\" }\n  ],\n  \"theme\": \"dark\"\n}\n";
    let out = replace_pins(text, &[pin("new", None)]).unwrap();
    assert_eq!(out, "{\n  \"pinnedApps\": [{\"id\":\"new\"}],\n  \"theme\": \"dark\"\n}\n");
}
```

The trailing-comma case proves the walk stops at the array's own `]`, not the last bracket in the
file; the string case proves the depth only moves in `Normal`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock apps::pins`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement the scanner**

A byte scanner with `Normal`, `LineComment`, `BlockComment`, `String` states. In `Normal`, skip strings/comments, look for the exact `"pinnedApps"` key; after it skip whitespace and comments, require `:`, then whitespace, then `[`. From the `[`, walk to the matching `]` with a bracket depth that only changes in `Normal` (so brackets in strings/comments are ignored), track nested arrays. Replace `text[..open] + rendered + text[close + 1..]`. `rendered` is one line, built by hand so the key order is deterministic (`serde_json` maps sort keys): `[` + comma-separated `{"id":<json>}` / `{"id":<json>,"cmd":<json>}`, using `serde_json::to_string` on each string for escaping. Return `None` when the key or the array is absent or malformed.

The trait is the only thing `dock/menu.rs` needs from the pin path; the file board implements it in Task 8.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock apps::pins`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/apps/pins.rs crates/omn-dock/src/apps/mod.rs
git commit -m "feat(dock): replace only the pinnedApps array"
```

---

### Task 8: The pin board and its atomic write

**Files:**
- Create: `crates/omn-dock/src/runtime/pins.rs`
- Modify: `crates/omn-dock/src/runtime/mod.rs` (add `mod pins;`)

**Interfaces:**
- Consumes: `apps::pins::{Pins, replace_pins}`, `dock::config::Config`, `apps::Pin`.
- Produces: `pub(crate) struct PinBoard`, `PinBoard::new(Option<PathBuf>, Sender<()>)`, `impl Pins for PinBoard`.

- [ ] **Step 1: Write the failing tests**

Use a scratch `dock.jsonc` and a channel. The module's test helpers:

```rust
use crate::dock::theme::Theme;

fn pin(id: &str, cmd: Option<&str>) -> Pin {
    Pin { id: id.to_owned(), cmd: cmd.map(str::to_owned) }
}

fn scratch(name: &str) -> PathBuf { /* the migrate.rs helper */ }

/// A scratch directory holding one `dock.jsonc` with `text`.
fn file(name: &str, text: &str) -> (PathBuf, PathBuf) {
    let dir = scratch(name);
    let path = dir.join("dock.jsonc");
    fs::write(&path, text).expect("the fixture file");
    (dir, path)
}
```

```rust
#[test]
fn a_toggle_adds_to_the_end_and_survives_a_re_read() {
    let (dir, path) = file("toggle", "{\n  // keep me\n  \"pinnedApps\": [{\"id\":\"one\"}],\n  \"theme\": \"light\"\n}\n");
    let (tx, rx) = std::sync::mpsc::channel();
    let board = PinBoard::new(Some(path.clone()), tx);
    assert!(board.toggle(&pin("two", None)).unwrap());
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("// keep me"));
    assert!(text.contains("\"theme\": \"light\""));
    assert!(text.contains("\"id\":\"one\""));
    assert!(text.contains("\"id\":\"two\""));
    assert!(rx.try_recv().is_ok(), "the watcher is woken once");
    drop(fs::remove_dir_all(dir));
}

#[test]
fn a_toggle_removes_a_duplicate_id_case_insensitively() {
    let (dir, path) = file("dupes", "{\"pinnedApps\":[{\"id\":\"One\"},{\"id\":\"ONE\"}]}");
    let (tx, _rx) = std::sync::mpsc::channel();
    let board = PinBoard::new(Some(path.clone()), tx);
    assert!(!board.toggle(&pin("one", None)).unwrap(), "nothing is pinned now");
    let config = Config::from_jsonc(&fs::read_to_string(&path).unwrap()).unwrap().0;
    assert!(config.pinned.is_empty());
    drop(fs::remove_dir_all(dir));
}

#[test]
fn a_broken_file_is_an_error_and_is_untouched() {
    let before = "{ \"pinnedApps\": ";
    let (dir, path) = file("broken", before);
    let (tx, _rx) = std::sync::mpsc::channel();
    assert!(PinBoard::new(Some(path.clone()), tx).toggle(&pin("x", None)).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    drop(fs::remove_dir_all(dir));
}

#[test]
fn a_file_without_the_key_gets_a_whole_render_fallback() {
    let (dir, path) = file("no-key", "{\"theme\":\"light\"}");
    let (tx, _rx) = std::sync::mpsc::channel();
    let board = PinBoard::new(Some(path.clone()), tx);
    assert!(board.toggle(&pin("new", None)).unwrap());
    let config = Config::from_jsonc(&fs::read_to_string(&path).unwrap()).unwrap().0;
    assert_eq!(config.pinned.len(), 1);
    assert_eq!(config.pinned[0].id, "new");
    assert_eq!(config.theme, Theme::Light, "the rest of the file is kept");
    drop(fs::remove_dir_all(dir));
}

#[cfg(unix)]
#[test]
fn a_read_only_directory_is_an_error_and_keeps_the_original() {
    use std::os::unix::fs::PermissionsExt;
    let (dir, path) = file("read-only", "{\"pinnedApps\":[]}");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).expect("a read-only directory");
    if fs::write(dir.join(".probe"), b"x").is_ok() {
        // Running as root: the kernel ignores the directory mode, so there is nothing to prove.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("the restored mode");
        drop(fs::remove_dir_all(dir));
        return;
    }
    let (tx, _rx) = std::sync::mpsc::channel();
    let board = PinBoard::new(Some(path.clone()), tx);
    assert!(board.toggle(&pin("new", None)).is_err());
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).expect("the restored mode");
    assert_eq!(fs::read_to_string(&path).unwrap(), "{\"pinnedApps\":[]}");
    drop(fs::remove_dir_all(dir));
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock runtime::pins`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement `PinBoard`**

`toggle`: `path` `None` → `Err(NotFound)`. Read the text; parse with `Config::from_jsonc` (a parse failure is `InvalidData` and no write). Normalise the target id, retain every pin whose normalised id differs, and remember whether anything was removed. If none was removed, reject a list already at `ITEMS_MAX` with `InvalidInput`; otherwise push the new `Pin` at the end. Write `replace_pins(&text, &config.pinned)` when it returns `Some`, else `config.render()`. Write a sibling temporary file (`.<name>.tmp`, same directory), copy the original's permissions when it exists, then `fs::rename` over the original; remove the temp on any failure. On success, send `()` on the wake channel (the sender sits behind a `Mutex` so `PinBoard` is `Sync`). Return whether the app is now pinned.

`Config::from_jsonc` warnings are not printed here: the watcher prints them on its own read. A failed write returns its error to the menu, which prints one warning.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock runtime::pins`
Expected: PASS. No test touches the user's real `dock.jsonc`.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/runtime/pins.rs crates/omn-dock/src/runtime/mod.rs
git commit -m "feat(dock): write a pin back atomically"
```

---

### Task 9: The menu state, its placement, and its view

**Files:**
- Create: `crates/omn-dock/src/dock/menu.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs` (add `pub(crate) mod menu;`, `menu`/`display`/`pins` fields, `open_menu`)
- Modify: `crates/omn-dock/src/dock/view.rs` (the secondary handler)
- Modify: `crates/omn-dock/src/dock/theme.rs` (`text`, `dot`, `accent`)
- Modify: `crates/omn-dock/src/dock/tests.rs`

**Interfaces:**
- Consumes: `apps::{Entry, Pin, pins::Pins}`, `wm::{Window, Wm}`, `theme`, `layout`.
- Produces: `MENU_W/PAD/TITLE_H/ROW_H/SEPARATOR_H/TAIL_H/GAP`, `Menu`, `Line { label, row, focused }`, `Row { Window(usize), Empty, Pin, Close }`, `height(windows)`, `placement(...)`, `hole(...)`, `view`, `on_key`, `outside_press`, `press`.

- [ ] **Step 1: Write the failing pure tests**

```rust
#[test]
fn the_card_is_centred_clamped_and_above_the_tallest_icon() {
    let (place, arrow) = placement(100.0, 300.0, height(2), (800.0, 600.0));
    let OverlayPlacement::Rect { x, y, width, .. } = place else { panic!() };
    assert_eq!(width, MENU_W);
    assert_eq!(x, 200.0);
    assert_eq!(y, 600.0 - 100.0 - MENU_GAP - height(2));
    assert_eq!(arrow, 100.0);
}

#[test]
fn the_card_clamps_at_both_edges_and_the_arrow_stays_inside() {
    let (left, arrow) = placement(100.0, 0.0, height(1), (800.0, 600.0));
    let OverlayPlacement::Rect { x, .. } = left else { panic!() };
    assert_eq!(x, MENU_GAP);
    assert!(arrow > 0.0 && arrow < MENU_W);

    let (right, arrow) = placement(100.0, 800.0, height(1), (800.0, 600.0));
    let OverlayPlacement::Rect { x, .. } = right else { panic!() };
    assert_eq!(x, 800.0 - MENU_W - MENU_GAP);
    assert!(arrow > 0.0 && arrow < MENU_W);
}

#[test]
fn the_height_counts_one_empty_row_or_one_row_per_window_plus_the_actions() {
    assert_eq!(height(0), 2.0 * MENU_PAD + MENU_TITLE_H + MENU_ROW_H + MENU_SEPARATOR_H + MENU_ROW_H + MENU_TAIL_H);
    assert_eq!(height(1) - height(0), MENU_ROW_H, "one window row plus `Close` replaces `No windows`");
    assert_eq!(height(3) - height(1), 2.0 * MENU_ROW_H, "two more windows, the same two actions");
}
```

The three sizes are the design's zero, one and three windows. `height(3)` adds three rows and one
action (`Close`) while `height(0)` has one empty row and one action (Pin), so its delta is
`3*ROW + ROW - ROW` = `3*ROW`; comparing against `height(1)` instead keeps each step one row.

- [ ] **Step 2: Write the failing state and render tests**

State, with fakes. The helpers, in the test module:

```rust
use crate::wm::{Fake, Window};
use crate::dock::theme::Theme;

fn window(id: &str, focused: bool) -> Window {
    Window {
        id: id.to_owned(),
        app_id: "fixture-a".to_owned(),
        title: format!("Window {id}"),
        focused,
        urgent: false,
        output: None,
    }
}

/// A pinned fixture entry: `apps::fixtures::apps(1)`'s only element, `pinned: true`.
fn pinned() -> Entry { apps::fixtures::apps(1)[0].clone() }

/// A running app that is not pinned: the same id the `window` helper carries, so the join holds;
/// its action row reads `Pin It`. The fixture's `pin_id` is already `fixture-a`.
fn dynamic() -> Entry {
    Entry { pinned: false, pin_cmd: Some("fixture-a".to_owned()), ..apps::fixtures::apps(1)[0].clone() }
}

#[derive(Clone, Default)]
struct FakePins { toggled: Arc<Mutex<Vec<Pin>>> }

impl Pins for FakePins {
    fn toggle(&self, pin: &Pin) -> std::io::Result<bool> {
        self.toggled.lock().unwrap().push(pin.clone());
        Ok(true)
    }
}

fn opened(entry: Entry, windows: Vec<Window>, pins: Option<FakePins>, fake: Arc<Fake>) -> Menu {
    let mut menu = Menu::new(Some(fake), pins.map(|p| Arc::new(p) as Arc<dyn Pins>), Theme::Dark);
    menu.open(entry, windows, MENU_W / 2.0);
    menu
}

fn open_menu_with(windows: Vec<Window>) -> (Menu, Arc<Fake>) {
    let fake = Arc::new(Fake::new(windows.clone()));
    let menu = opened(pinned(), windows, None, fake.clone());
    (menu, fake)
}
```

`Entry` has no `Default`, so `dynamic` clones a fixture and overrides the fields; keep every
overridden field explicit. The fixture entry is `pinned: true`, `pin_id: "fixture-a"`.

```rust
#[test]
fn a_window_row_focuses_and_closes_and_close_closes_every_window() {
    let (mut menu, fake) = open_menu_with(vec![window("1", true), window("2", false)]);
    menu.press(Row::Window(0));
    assert_eq!(fake.focused(), vec!["1"]);
    assert!(!menu.is_open());

    let (mut menu, fake) = open_menu_with(vec![window("1", false), window("2", false)]);
    menu.press(Row::Close);
    assert_eq!(fake.closed(), vec!["1", "2"]);
    assert!(!menu.is_open());
}

#[test]
fn a_pin_row_writes_the_pin_id_and_its_cmd_and_closes() {
    let fake = FakePins::default();
    let mut menu = opened(pinned(), vec![window("1", false)], Some(fake.clone()), Arc::new(Fake::new(Vec::new())));
    menu.press(Row::Pin);
    assert_eq!(fake.toggled.lock().unwrap().clone(), vec![Pin { id: "fixture-a".to_owned(), cmd: None }]);
    assert!(!menu.is_open());
}

#[test]
fn a_count_change_or_a_vanished_running_app_closes_but_a_focus_change_marks() {
    let (mut menu, _) = open_menu_with(vec![window("1", true), window("2", false)]);
    menu.on_windows(&[window("1", false), window("2", true)]);
    assert!(menu.is_open());
    assert!(!menu.lines()[0].focused);
    assert!(menu.lines()[1].focused);

    menu.on_windows(&[window("1", true)]);
    assert!(!menu.is_open());

    // A dynamic entry that leaves the row closes even when the count happens to match.
    let mut dynamic_menu = opened(dynamic(), vec![window("1", false)], None, Arc::new(Fake::new(Vec::new())));
    dynamic_menu.on_windows(&[]);
    assert!(!dynamic_menu.is_open());
}
```

The `No windows`/`Pin It` view of the same state is the render test's second call; add one:

```rust
#[test]
fn a_dynamic_entry_without_windows_draws_pin_it_and_no_close() {
    let (menu, size) = opened_render(dynamic(), vec![]);
    let tree = tree_of(menu, size);
    assert!(named(&tree, "Pin It").is_some());
    assert!(named(&tree, "No windows").is_some());
    assert!(named(&tree, "Close").is_none());
}
```

Render:

```rust
fn tree_of(menu: Menu, size: (f32, f32)) -> serde_json::Value {
    let mut rt = Runtime::new(menu, menu::view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    rt.accessibility_json()
}

#[test]
fn the_menu_draws_its_title_rows_and_actions() {
    let (menu, size) = opened_render(pinned(), vec![window("1", true), window("2", false)]);
    let tree = tree_of(menu, size);
    for name in ["Fixture A", "Window 1", "Window 2", "Unpin It", "Close"] {
        assert!(named(&tree, name).is_some(), "missing {name}");
    }
}
```

`opened_render(entry, windows)` wraps `opened(...)` and returns `(menu, (MENU_W, height(windows.len())))`;
`named(tree, name)` is a tiny recursive walk over the accessibility `serde_json::Value` looking for
a node whose `name`/`label` equals the string — the dock has no shared helper yet, so keep it local
(the bar's `accessibility_names` walk is the model). The fixture entry's name is `Fixture A`.

- [ ] **Step 3: Run the tests to verify they fail**

Run: `cargo test -p omn-dock dock::menu`
Expected: FAIL — the module does not exist.

- [ ] **Step 4: Implement the state, placement and view**

Constants from the design (`MENU_W = 200.0`, `MENU_PAD = 8.0`, `MENU_ROW_H = 24.0`, `MENU_TITLE_H = 22.0`, `MENU_TAIL_H = 10.0`, `MENU_GAP = 6.0`) plus `MENU_SEPARATOR_H = 1.0`, `ARROW_HALF = 7.0`, `MENU_RADIUS = 5.0`, `MENU_TEXT = 11.0`, `MENU_TITLE = 12.0`. `height(windows) = 2*PAD + TITLE + max(1, windows)*ROW + SEP + ROW + if windows > 0 { ROW } else { 0 } + TAIL`. The overlay's whole surface is `MENU_W` by `height(n)`; the card view is `height(n) - TAIL` tall and the tail draws in the last `TAIL` points.

`Menu` owns the card, not the display:

```rust
pub(crate) struct Menu {
    open: bool,
    entry: Option<Entry>,
    windows: Vec<Window>,
    arrow_x: f32,
    handle: Option<OverlayHandle<Menu>>,
    wm: Option<Arc<dyn Wm>>,
    pins: Option<Arc<dyn Pins>>,
    theme: Theme,
}
```

`Menu::new(wm: Option<Arc<dyn Wm>>, pins: Option<Arc<dyn Pins>>, theme: Theme) -> Self` starts
closed and empty; there is no display, size or icon field, because the runtime owns the overlay
surface and the placement is passed in on open. The unique namespace (`omn-dock-menu-<display>`)
and the display target belong to the overlay spec in Task 11, not to the state. `set_handle(&mut
self, handle)` stores the handle the runtime installs right after creating the overlay (the bar's
`set_handle` pattern). The rest of the API: `is_open`, `open(entry, windows, arrow_x)`,
`on_windows(&[Window])`, `close`, `lines`, `press`. `Row` derives `Clone, Copy, Debug, PartialEq,
Eq` (each row's `.on_press` closure captures its own value) and `Line` derives `Clone, Debug,
PartialEq, Eq`.

`open` stores the entry, filters the list it was given with `entry.matches` (a caller's superset is
harmless; `Dock::open_menu` already passes `matching(slot)`), stores the `arrow_x`, and marks the
menu open. `on_windows` replaces those windows with the same filter.

`on_windows`: return early when the menu is closed; filter the new list with `entry.matches`; if the
count differs → close; if the filtered list is empty and the entry is not pinned → close; otherwise
replace the windows and their `focused` flags. The menu never resizes while open.

`close` releases keys, clears the outside area and hides through the stored handle; with no handle (tests) it still clears `open`. It hides the surface and keeps it warm; it must not use `tx.close_window()` (the bar's panel pattern), because closing drops the host and the stored handle could never show the menu again.

`lines` returns the card's rows below the title, not the title itself: `Window(i)` with the
window's `title` (fallback `entry.name`), or one `Empty` with `No windows`; then `Pin` with
`Unpin It`/`Pin It` from `entry.pinned`, and `Close` only when windows exist. Each item is a
`Line { label: String, row: Row, focused: bool }`.

`press(Row)` performs its action through `wm`/`pins`, prints one warning on a pin error, and
closes. A `Window(i)` row focuses `windows[i].id`; `Close` closes every id in the snapshot;
`Empty` does nothing; `Pin` toggles `Pin { id: entry.pin_id.clone(), cmd: entry.pin_cmd.clone() }`.
`on_key` claims only Escape (`Key::Escape`); `outside_press` closes on Primary or Secondary, so a
second right click on the icon (which is not a hole in the catcher) closes the menu. Both follow the
bar's panel shape exactly:

```rust
pub(crate) fn on_key(menu: &mut Menu, event: &KeyEvent, _tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => { menu.close(); true }
        _ => false,
    }
}

pub(crate) fn outside_press(menu: &mut Menu, button: PointerButton, _tx: &mut Tx) {
    if matches!(button, PointerButton::Primary | PointerButton::Secondary) {
        menu.close();
    }
}
```

The module imports `Key`, `KeyEvent`, `PointerButton` and `Tx` from `rune`.

`placement(item_top, item_centre, card_height, display) -> (OverlayPlacement, f32)` is pure, with
`display = (w, h)` in logical points and `card_height` the tail-inclusive height from `height(n)`:

```rust
let max_x = (display.0 - MENU_W - MENU_GAP).max(MENU_GAP);
let x = (item_centre - MENU_W / 2.0).clamp(MENU_GAP, max_x);
let y = (display.1 - item_top - MENU_GAP - card_height).max(MENU_GAP);
let arrow = (item_centre - x).clamp(ARROW_HALF + MENU_PAD, MENU_W - ARROW_HALF - MENU_PAD);
```

`max_x` keeps `clamp` legal on a display narrower than the card (a test or a tiny output); the
arrow clamp is always legal because `MENU_W` is fixed.

It returns `(OverlayPlacement::Rect { x, y, width: MENU_W, height: card_height }, arrow)`. The
design names the third parameter `item_half_width`; the card has one fixed width and is clamped,
so that value is unused and the height takes its slot. `item_top` is the icon's drawn top measured
from the display's bottom edge — the dock's own `window_h` coordinate — so the clamped `y` is
measured from the top edge, where `OverlayPlacement::Rect` lives.

`hole(place: OverlayPlacement) -> Option<OutsideArea>` is a free function: for
`Rect { x, y, width, height }` it returns `Some(OutsideArea { holes: vec![[x, y, width, height]] })`;
any other variant returns `None`. One hole over the tail-inclusive rect keeps the whole card and
tail clickable while the rest of the catcher closes.

The view: a column at `(0,0)` of `W=MENU_W` and `H=height` (the overlay's whole surface). Its
first child is the card, `H = height - TAIL`: `theme::pill(false, theme)` (the menu is the dock's
panel, not the glass), a `theme::border` hairline and radius `MENU_RADIUS`, holding the title
(bold, `MENU_TITLE`, `theme::text(theme)`, key `menu-title`) and one row per `lines()` entry. Rows are
controls: `.key(...)`, `.hit()`, `.cursor(Cursor::Pointer)`, `.role("button")`,
`.label(line.label.clone())` (the bar's `control_center.rs` row is the model) and
`.on_press(move |s: &mut Menu| s.press(row))`,
which takes `Fn(&mut S)` and repaints on its own — no `Tx` in the closure. `row` is `Copy`, so each
row captures its own value. A focused row is bold in `theme::accent()`, the rest plain in
`theme::text(theme)`. After
`max(1, windows.len())` window/empty rows comes a 1 pt `theme::border` separator (key
`menu-sep`), then the action rows. Every label is `.truncate()` at `MENU_W - 2*MENU_PAD` and
`MENU_TEXT`; a `Window` row's key is `menu-row-{i}`, the pin's `menu-pin`, close's `menu-close`.
The tail is the column's second child:
`canvas(Shape::new().fill(vec![[arrow - ARROW_HALF, 0.0], [arrow + ARROW_HALF, 0.0],
[arrow, MENU_TAIL_H]], theme::pill(false, theme))).size(MENU_W, MENU_TAIL_H)`, where `arrow` is
the stored `arrow_x`; no icon or display width is needed. Keep the separator's row count on
`max(1, windows.len())` so it sits under `No windows` exactly as under a single window.

`Dock` gains `menu: Option<OverlayHandle<Menu>>`, `display_w: f32`, `display_h: f32`, and
`Dock::with_menu`/`with_display` setters for tests and the runtime. No pins field: the menu owns
the `Pins` it was built with. `open_menu(&mut self)` runs on the press, not in the view:

1. `let Some(x) = self.pointer` and `let Some(slot) = self.slot_at(x)`; otherwise return.
2. Clone the entry at `slot` and `let windows = self.matching(slot)`.
3. `let pose = self.geometry.pose_with(Some(x), self.mode, self.anchor)`; the placement measures
   the settled bell, not a frame mid-animation.
4. The icon's drawn top from the display's bottom edge:
   `let rest = self.geometry.item_rects()[slot][1]; let icon = self.geometry.icon; let top =
   self.geometry.window_h() - (rest + icon - icon * pose.total[slot] - pose.rises[slot]);`
   (the square scales from its bottom centre, so its top rises by `icon * (1 - total)` and the
   slot's own offset is `-rise`).
5. `let card = menu::height(windows.len());` and
   `let (place, arrow) = menu::placement(top, self.display_centre(pose.slots[slot][0]), card, (self.display_w, self.display_h));`.
   The slot centre is in the dock surface's own points, while `OverlayPlacement::Rect` measures
   from the display's top-left, and the dock overlay is `Align::Center` on the edge: `display_centre`
   adds `(display_w - surface_w) / 2.0`. Without it the card centres on the surface's own middle,
   not the icon's, on every display wider than the dock. `display_centre` is
   `pub(crate) fn display_centre(&self, item_centre: f32) -> f32` and is directly testable.

   In `dock/tests.rs`:

   ```rust
   #[test]
   fn the_menu_anchor_is_the_item_centre_in_display_points() {
       let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
       let dock = Dock::new(g, Magnify::Full).with_display((800.0, 600.0));
       assert!(close(dock.display_centre(0.0), (800.0 - g.surface_w()) / 2.0));
       assert!(
           close(dock.display_centre(g.surface_w() / 2.0), 400.0),
           "the surface's middle is the display's"
       );
   }
   ```
6. Clone the handle, then
   `handle.update(move |m, _| m.open(entry, windows, arrow));` `handle.resize((menu::MENU_W, card));`
   `handle.set_placement(Some(place));` `handle.set_outside(menu::hole(place));` `handle.show();`
   `handle.request_keys();`. Every closure takes `(state, tx)`.

`resize` precedes `set_placement`/`show` so the surface is already the card's height when it maps;
the update, resize and placement land in one event-loop turn and the next frame sees all three.
With no handle (tests) steps 1–5 are pure and stop.

The band adds `.on_secondary_press(secondary)`:

```rust
fn secondary(s: &mut Dock, p: PointerPress, tx: &mut Tx) {
    s.move_pointer(p.x); // sets `pointer` and settles the pose at the press point
    s.open_menu();
    tx.live_only();
}
```

While the menu is open its catcher owns the display's presses except the card's hole, so a second
right press (same icon or another) is an outside press that closes the menu; it never reaches the
dock's `open_menu`. Task 11's wiring test covers that path.

`theme::text(theme)` is near-black for the light panel and near-white for the dark; `theme::dot(theme)` is the label colour at 60 %; `theme::accent()` is the menu's focused tint.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p omn-dock dock::menu dock::tests`
Expected: PASS. The menu cannot be captured with `--scene` (a different state type); these render tests and the live check are its coverage.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-dock/src/dock/menu.rs crates/omn-dock/src/dock/mod.rs \
  crates/omn-dock/src/dock/view.rs crates/omn-dock/src/dock/theme.rs \
  crates/omn-dock/src/dock/tests.rs
git commit -m "feat(dock): draw the window menu"
```

---

### Task 10: The row hub

**Files:**
- Create: `crates/omn-dock/src/runtime/row.rs`
- Modify: `crates/omn-dock/src/runtime/mod.rs` (add `mod row;`)

**Interfaces:**
- Consumes: `apps::running`, `apps::{Entry, running::Catalog}`, `dock::{Dock, config::Config}`, `dock::menu::Menu`, `wm::Window`, Rune `OverlayHandle`.
- Produces: `pub(crate) struct Layout { geometry: Geometry, shown: bool }`, `pub(crate) fn layout(&Config, row_len: usize, &[Window]) -> Layout`, `pub(crate) struct Hub`, `Hub::new(docks, menus, config) -> Arc<Hub>`, `set_pins`, `set_windows`, `set_config`.

- [ ] **Step 1: Write the failing pure tests**

```rust
#[test]
fn the_pins_width_is_known_before_their_resolution_lands() {
    let config = Config { pinned: pins(5), ..Config::default() };
    let empty = layout(&config, 0, &[]);
    assert!(empty.shown);
    assert_eq!(empty.geometry.items, 5);
    assert_eq!(empty.geometry, config.geometry());
}

#[test]
fn a_running_app_widens_and_a_closed_one_narrows_the_surface() {
    let config = Config { pinned: pins(2), tooltip: false, ..Config::default() };
    let two = layout(&config, 2, &[]);
    assert!(two.shown);
    let three = layout(&config, 3, &[window("1", "a"), window("2", "b"), window("3", "c")]);
    assert!(three.shown);
    assert!(three.geometry.surface_w() > two.geometry.surface_w());
    let one = layout(&config, 1, &[window("1", "a")]);
    assert!(one.shown);
    assert!(one.geometry.surface_w() < three.geometry.surface_w());
}

#[test]
fn the_dock_hides_only_with_neither_a_pin_nor_a_window() {
    assert!(!layout(&Config::default(), 0, &[]).shown);
    assert!(layout(&Config::default(), 1, &[window("1", "other")]).shown);
    assert!(layout(&Config { pinned: pins(1), ..Config::default() }, 1, &[]).shown);
}

#[test]
fn a_one_item_row_is_the_same_legal_size_as_the_hidden_surface() {
    let hidden = layout(&Config::default(), 0, &[]);
    assert!(!hidden.shown);
    assert_eq!(hidden.geometry.items, crate::dock::layout::ITEMS_MIN);
    let one = layout(&Config { pinned: pins(1), ..Config::default() }, 1, &[]);
    assert_eq!(one.geometry.surface_w(), hidden.geometry.surface_w());
    let two = layout(&Config { pinned: pins(2), ..Config::default() }, 2, &[]);
    assert!(two.geometry.surface_w() > hidden.geometry.surface_w());
    assert!(two.geometry.pill_h() >= hidden.geometry.pill_h());
}
```

The last test is the old `an_empty_list_hides_and_resizes_to_one_item`, restated on `Layout`: the
hidden surface keeps a legal one-item size because the overlay is prewarmed even when hidden.
`pins(n)` is `runtime/mod.rs`'s helper moved or copied, and the second argument is the window's app
id (not focus):

```rust
fn window(id: &str, app_id: &str) -> crate::wm::Window {
    crate::wm::Window {
        id: id.to_owned(),
        app_id: app_id.to_owned(),
        title: format!("Window {id}"),
        focused: false,
        urgent: false,
        output: None,
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock runtime::row`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement `layout` and `Hub`**

`layout(config, row_len, windows)`:

```rust
let items = config.pinned.len().max(row_len).max(crate::dock::layout::ITEMS_MIN);
Layout {
    geometry: config.geometry().with_items(items),
    shown: !config.pinned.is_empty() || !windows.is_empty(),
}
```

`Hub` holds a `Mutex<Inner>` and the dock/menu handles. `Inner` holds `config`, `pinned: Vec<Entry>`, `windows: Vec<Window>`, `row: Vec<Entry>`, `geometry`, `shown`, `blur: bool`, and a `Catalog`. All three setters lock once, compute, and push while holding the lock, so the watcher and the stream thread cannot publish a stale row after a newer one:

```text
row = pinned ++ running(&mut catalog, &pinned, &windows, &config.special)
lay = layout(&config, row.len(), &windows)
if lay.geometry != inner.geometry: resize each dock, set ExclusiveZone::Reserve(pill_h + bottom_gap)
if config.blur != inner.blur: set_window_backdrop on each dock
for each dock: update_if(|s| { set_config; set_state; both })
if lay.shown != inner.shown: show or hide
for each menu (own a clone of windows for the move closure): update(|m, _| m.on_windows(&w))
if row != inner.row || !lay.shown || close_menus: for each menu: update(|m, _| m.close())
inner.config = config; inner.row = row; inner.geometry = lay.geometry; inner.shown = lay.shown
inner.blur = config.blur
```

The last two lines are what makes the next push diff against the pushed state; without them every
push would resize and re-show, and `close_menus` would never be the only reason to close. The
setters write their own input (`pinned`/`windows`/`config`) into `inner` before `push` reads it, so
`push` sees the newest of every source under one lock.

`Hub::new` builds `Inner` with an empty `pinned` row and the geometry `layout(config, 0, &[])`
gives (the pin count is the width, before any `.desktop` resolution), sends one push, and does not
resolve anything: the watcher's first resolve calls `set_pins`. That first push is what shows a
pinned dock at start-up (and hides it when there are no pins and no windows), so `overlay()` no
longer calls `show()`; `Inner.shown` starts `false` so the first push always applies the
visibility. The backdrop comes from `config.blur` and is set at creation and again when it
changes; the exclusive zone from `geometry.pill_h() + geometry.bottom_gap`; both exactly the old
`plan`.

The push must run both setters, and never `a || b` over the calls themselves:

```rust
let row = Arc::new(row);
for dock in &self.docks {
    let config = config.clone();
    let row = row.clone();
    let windows = windows.clone();
    dock.update_if(move |s, _| {
        let config_changed = s.set_config(&config);
        let state_changed = s.set_state(row.clone(), windows.clone(), geometry);
        config_changed || state_changed
    });
}
```

`update_if` commits only when the closure returns true, so this one call is one frame; evaluating
`set_config` and `set_state` inside one closure keeps the dock's keys and its row from landing in
two different frames. `set_state` takes the row as an `Arc`, so the loop wraps it once and each
closure clones the handle.

The three setters call one private `push(&mut self, close_menus: bool) -> bool` that builds the
row, lays it out, delivers it and returns whether it changed; the returned flag and `close_menus`
drive the menu updates the pseudo-code above lists (outside the lock's critical section, as the
code sketch does). `set_pins(entries, config)` stores both and pushes with `close_menus = true` (a
new pin list is a config application, and the design closes the menu on one);
`set_windows(windows)` stores and pushes with `close_menus = false` (the menu follows focus marks
itself and its own count rule closes it); `set_config(config)` stores and pushes with
`close_menus = true`, because the design closes the menu on any config reload, not only when the
row moved. `set_config` also clears the catalog when `config.special` changed, comparing against
`inner.config.special` **before** it stores the new config, so `specialIcon` edits are not stale.
The row is always built from the latest of pins and windows.

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p omn-dock runtime::row`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/omn-dock/src/runtime/row.rs crates/omn-dock/src/runtime/mod.rs
git commit -m "feat(dock): publish one row from pins and windows"
```

---

### Task 11: One menu overlay per display, the board, and the wiring

**Files:**
- Create: `crates/omn-dock/src/runtime/menu.rs`
- Modify: `crates/omn-dock/src/runtime/mod.rs`
- Modify: `crates/omn-dock/src/runtime/row.rs` (only if `Hub::new` needs the menu handles' type; `run` creates them)

**Interfaces:**
- Consumes: `dock::menu::Menu`, `Config`, `wm::Wm`, `apps::pins::Pins`, `PinBoard`, `Hub`.
- Produces: `pub(super) fn overlay(app: &mut App<Menu>, display: &Display, config: &Config, wm: Option<&Arc<dyn Wm>>, pins: Option<Arc<dyn Pins>>) -> OverlayHandle<Menu>`, `pub(super) fn namespace(name: Option<&str>) -> String`, `pub(super) fn logical_size(display: &Display) -> (f32, f32)`, `run(start_wm)` with the new wiring.

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn the_menu_namespace_is_unique_per_display() {
    assert_eq!(namespace(Some("one")), "omn-dock-menu-one");
    assert_eq!(namespace(Some("two")), "omn-dock-menu-two");
    assert_eq!(namespace(None), "omn-dock-menu", "the headless display has no name");
}

#[test]
fn the_placement_size_is_logical_not_physical() {
    let display = Display {
        id: None,
        name: None,
        position: (0, 0),
        size: (3840, 2160),
        scale: 2.0,
        primary: true,
    };
    assert_eq!(logical_size(&display), (1920.0, 1080.0));
    assert_eq!(logical_size(&Display { scale: 1.0, ..display.clone() }), (3840.0, 2160.0));
}
```

`namespace` takes `Option<&str>` because `rune::Display` has no `Default` and the caller passes
`display.name.as_deref()`; the `None` arm is the headless virtual display. Both new tests live in
`runtime/menu.rs`'s test module. `keep_startup_keys` and its two existing tests
(`a_reload_keeps_the_anchor_the_surface_was_built_with`, `a_reload_keeps_the_sweep_the_poll_was_registered_with`)
stay in `runtime/mod.rs` untouched — they already cover the pin-count and `glass` keys surviving.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock runtime::menu`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement the menu overlay**

```rust
let mut state = Menu::new(wm.cloned(), pins, config.theme);
let spec = OverlaySpec {
    name: "omn-dock-menu",
    size: (menu::MENU_W, menu::height(0)),
    edge: ScreenEdge::Bottom,
    margin: 0.0,
    align: Align::Center,
    inset: 0.0,
    interactive: true,
    view: menu::view,
}
.options(OverlayOptions {
    display: target(display),
    input: OverlayInput::All,
    keys: KeyPolicy::OnDemand,
    prewarm: true,
    ..Default::default()
})
.wayland_layer(WaylandLayer::Overlay)
.exclusive_zone(ExclusiveZone::Ignore)
.outside(namespace(display.name.as_deref()), menu::outside_press)
.on_key(menu::on_key);
let handle = app.overlay(spec, state);
let installed = handle.clone();
handle.update(move |state, _| state.set_handle(installed.clone()));
handle
```

No `ContentSizing`: the menu resizes itself on open. It stays hidden until a right press. The
prewarmed one-row height is the smallest legal surface; an open resizes to `height(n)` before it
places and shows.

`namespace(name)` is `format!("omn-dock-menu-{name}")`, or the bare `"omn-dock-menu"` for `None`.
`logical_size(display)` is `(size.0 as f32 / scale, size.1 as f32 / scale)` with a `scale > 0.0`
guard (`Display::scale` is an `f64` and `Display::size` an `(u32, u32)`): `Display::size` is
physical pixels on Wayland while `OverlayPlacement::Rect` measures display-local logical points; X11
and the headless display report `scale: 1.0`.

- [ ] **Step 4: Rewire `run`**

- Build `(wake, rx) = mpsc::channel()` and
  `let board: Arc<dyn apps::pins::Pins> = Arc::new(PinBoard::new(Config::path(), wake));` (the
  annotation is what makes `Some(board.clone())` fit the option's trait-object type).
- `overlay` (the dock builder) gains a `menu: &OverlayHandle<Menu>` parameter beside `wm`, and its
  state gets `.with_menu(menu.clone()).with_display(logical_size(display))`; it keeps its spec, zone
  and backdrop, and loses the creation-time `handle.show()`: the hub's first push decides
  visibility.
- Create one menu per display (before the docks, which need the handle) with
  `menu::overlay(&mut app, display, &config, backend.as_ref(), Some(board.clone()))`, and keep the
  handles in a `Vec<OverlayHandle<Menu>>` next to the docks for the hub.
- Create each dock with `.with_launcher(Arc::new(launch::Spawn))` and the existing wm.
- `let hub = Hub::new(docks.clone(), menus.clone(), config.clone());`
- `watch_config(hub.clone(), config, rx)`.
- Initial windows: `hub.set_windows(wm.windows())`.
- `niri.subscribe` calls `hub.set_windows(niri.windows())`.

`watch_config(hub, applied, rx)` keeps its first resolve before the loop, now as
`let (first, warnings) = apps::resolve_env(&applied.pinned, &applied.special)` (one `eprintln!` per
warning, as today) followed by `hub.set_pins(first, &applied)`, then replaces `sleep(2 s)` with
`rx.recv_timeout(Duration::from_secs(2))` and treats a disconnect as a timeout. On a changed stamp it
reads, keeps the startup-only `anchor`/`sweep`, resolves `next` the same way when the pin list or
`specialIcon` changed and calls `hub.set_pins(entries, next)`, else `hub.set_config(next)`.
`resolve_and_deliver`, `deliver`, `deliver_windows`, `visible`, `plan` and `apply` are deleted; the
hub owns the resize, the zone, the backdrop and the show/hide. Task 10's
`a_one_item_row_is_the_same_legal_size_as_the_hidden_surface` carries the old `plan` assertions, and
`keep_startup_keys` stays where it is (with its tests moved here).

- [ ] **Step 5: Run the tests and the suite**

Run: `cargo test -p omn-dock` then `cargo test --workspace`
Expected: PASS. The headless scene gate still starts no backend, board writes and no process; `PinBoard` with a path is only constructed in a live run.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-dock/src/runtime/menu.rs crates/omn-dock/src/runtime/mod.rs \
  crates/omn-dock/src/runtime/row.rs
git commit -m "feat(dock): wire the menus, the pins and the row hub"
```

---

### Task 12: The dots, the hover label, and the taller scenes

**Files:**
- Modify: `crates/omn-dock/src/dock/view.rs`
- Modify: `crates/omn-dock/src/dock/theme.rs` (if `text`/`dot` did not land in Task 9)
- Modify: `crates/omn-dock/src/dock/previews.rs`
- Modify: `crates/omn-dock/src/dock/tests.rs`

**Interfaces:**
- Consumes: `Dock { dots, tooltip, join, slots, pointer, display_w }`, `Geometry { tooltip, .. }`.
- Produces: the `dock-dot-{i}` and `dock-tooltip` elements; every scene with the 34 pt headroom.

- [ ] **Step 1: Write the failing render tests**

```rust
#[test]
fn a_window_draws_one_dot_under_its_entry_and_none_under_the_others() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(Arc::new(apps::fixtures::apps(3)));
    dock.set_windows(vec![a_window("1", "fixture-a")]);
    let mut rt = runtime(dock);
    rt.frame(0.0);
    assert!(rt.presented("dock-dot-0").is_some());
    assert!(rt.presented("dock-dot-1").is_none());

    let mut no_dots = Dock::new(g, Magnify::Full).with_apps(Arc::new(apps::fixtures::apps(3)));
    no_dots.set_windows(vec![a_window("1", "fixture-a")]);
    no_dots.dots = false;
    let mut rt = runtime(no_dots);
    rt.frame(0.0);
    assert!(rt.presented("dock-dot-0").is_none());
}

#[test]
fn the_hovered_icon_shows_its_name_above_the_peak_and_tooltip_off_hides_it() {
    let g = Geometry::from_icon_size(24.0, EXPANSION).with_items(3).with_tooltip(true);
    let mut dock = Dock::new(g, Magnify::Full).with_apps(Arc::new(apps::fixtures::apps(3)));
    dock.settle(Some(g.item_center(1)));
    let mut rt = runtime(dock);
    rt.frame(0.0);
    let (label, _) = rt.presented("dock-tooltip").expect("the label");
    let icon = rt.presented("dock-item-1").unwrap().0;
    assert!(label[1] + label[3] <= icon[1] + 0.01, "the label clears the icon");
    assert!(inside(label, g.surface_w(), g.window_h()));

    let plain = Geometry::from_icon_size(24.0, EXPANSION).with_items(3);
    let mut off = Dock::new(plain, Magnify::Full).with_apps(Arc::new(apps::fixtures::apps(3)));
    off.settle(Some(off.item_center(1)));
    let mut rt = runtime(off);
    rt.frame(0.0);
    assert!(rt.presented("dock-tooltip").is_none());
}
```

`runtime()` only replaces the dock's apps when they are empty, so these two scenes keep the three
fixture apps they set; no new helper is needed. `presented` returns the element's laid-out rect
when the frame drew it.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -p omn-dock dock::tests`
Expected: FAIL — no dot or label is drawn.

- [ ] **Step 3: Draw both**

Dots: after an entry's slot, when `s.dots && s.window_count(i) > 0`, add

```rust
el().key(format!("dock-dot-{i}"))
    .absolute(s.slots[i][0] - DOT_SIZE / 2.0, g.window_h() - DOT_CENTRE_FROM_BOTTOM - DOT_SIZE / 2.0)
    .w(DOT_SIZE).h(DOT_SIZE).radius(DOT_SIZE / 2.0)
    .fill(theme::dot(s.theme))
```

`s.slots[i][0]` is the settled target slot, refreshed by every pose, so the dot follows the spread;
it never rises. It reads the settled slot, not the spring's in-flight value (`Live::get` reads the
resting value), so during an entry it lands where the icon is heading; a 3 pt dot is not worth a
second binding, and step 7 can revisit it if the live check reads the hop.

Label: when `s.tooltip`, take `let x = s.pointer?` and `let i = s.slot_at(x)?` in a helper returning
`Option<El>` (or an `if let` in `view`), with `name = s.apps[i].name`.
This Rune rev exposes no text measurement (`rune::text` has only `pixel_compare`; verified in the
pinned checkout), so the box hugs its text instead of measuring it. Reserve a fixed room
`max_w = (g.surface_w() * 0.6).min(g.surface_w())`, centre that room on the slot and clamp it, then
let flex centre the panel inside it:

```rust
let max_w = (g.surface_w() * 0.6).min(g.surface_w());
let x = (s.slots[i][0] - max_w / 2.0).clamp(0.0, g.surface_w() - max_w);
let y = g.window_h() - (g.pad_bottom + g.peak() + g.rise_max() + TOOLTIP_TIP_GAP + TOOLTIP_H);
root = root.child(
    el().absolute(x, y).w(max_w).h(TOOLTIP_H).justify_center().child(
        el().key("dock-tooltip")
            .max_w(max_w).h(TOOLTIP_H)
            .radius(6.0).fill(theme::pill(false, s.theme))
            .items_center().justify_center().padding_x(6.0)
            .child(text(&name).truncate().text_style(crate::dock::layout::tooltip_style())
                .color(theme::text(s.theme))),
    ),
);
```

The inner box has a maximum width and no set width, so it takes the text's width up to `max_w`; the
outer row centres it on the slot. A longer name truncates at the cap. `tooltip_style()` returns an
11 pt, family `Inter`, weight 500 `TextStyle` and lives beside the other layout styles, because
`TextStyle` has no const constructor. No shaping or font work happens here: the text is the dock's
existing label path.

`previews.rs`: every `Geometry::from_icon_size(...)` gets `.with_tooltip(true)`; the exit scene's two docks and the pointer scenes too. Update the doc comment and the sample `--size` to the new heights.

- [ ] **Step 4: Update the size assertions**

No existing scene test asserts a scene's height today: `tests.rs`'s `72.23232` and `65.136` are the
plain geometries of `layout.rs`/`Dock`, which keep those values (no `with_tooltip`), so leave them.
Add the coverage here instead:

```rust
#[test]
fn every_scene_reserves_the_tooltip_headroom() {
    for (name, scene) in previews::SCENES {
        let mut dock = Dock::default();
        scene(&mut dock);
        assert!(close(dock.geometry.tooltip, TOOLTIP_HEADROOM), "{name}: the 34 pt allowance");
        assert!(dock.tooltip, "{name}: the label is on with the headroom");
    }
    let mut dock = Dock::default();
    let scene = previews::SCENES
        .iter()
        .find(|(n, _)| *n == "dock-pointer-8")
        .map(|(_, scene)| *scene)
        .expect("the pointer scene");
    scene(&mut dock);
    assert!(close(dock.geometry.window_h(), 99.136), "the pointer scene is 34 taller");
    assert!(close(dock.geometry.surface_w(), 530.8), "and no wider");
}
```

The existing name and ordering assertions still run with both keys off — the fixture row has no
windows, so no dot is drawn, and a geometry without `with_tooltip` draws no label — and they are the
tree regression guard the design asks for.

- [ ] **Step 5: Run the tests to verify they pass**

Run: `cargo test -p omn-dock dock::` and `cargo run -p omn-dock -- --scene dock-dark --snap /tmp/dock-dark.png --size 569.968x106.23232 --scale 2 --theme dark --at 1.0`
Expected: PASS, and the PNG shows the label above icon 8 with the taller surface.

- [ ] **Step 6: Commit**

```bash
git add crates/omn-dock/src/dock/view.rs crates/omn-dock/src/dock/theme.rs \
  crates/omn-dock/src/dock/previews.rs crates/omn-dock/src/dock/tests.rs
git commit -m "feat(dock): draw the running dots and the hover label"
```

---

### Task 13: Document the interaction

**Files:**
- Modify: `README.md`
- Modify: `AGENTS.md`
- Modify: `crates/omn-dock/src/main.rs` (crate docs)
- Modify: `docs/dock-roadmap.md` (current state and config inventory only; the step box stays empty)

**Interfaces:**
- Consumes: everything above.
- Produces: prose only.

- [ ] **Step 1: README**

The dock paragraph gains: a left click focuses the app's first window or launches it; a right click lists the windows and the pin/close actions; one dot per entry with a window; a hover label; running unpinned apps after the pins; and `Pin It` writing `dock.jsonc` in place. The config list gains `dots.show` and `tooltip.enabled`. The `pinnedApps` resolution section gains the `StartupWMClass` third pass. Replace "An empty list hides the dock" with "The dock hides when there is neither a pin nor an open window." Delete "The dock has no window-manager integration, no interaction and no package yet." Replace the step-3 sentence "the running dots and the window popup that step 4 adds" with what now exists.

- [ ] **Step 2: AGENTS layout**

Add `apps/launch.rs`, `apps/running.rs`, `apps/pins.rs`, `dock/menu.rs`, `runtime/menu.rs`, `runtime/row.rs` and `runtime/pins.rs` to the dock's file list. Extend "The dock" section with: a press computes an `Action` and queues it; only the pin toggle touches a file, once, atomically; menus are snapshots and never read a file; the row hub owns the one push.

- [ ] **Step 3: Crate docs**

In `src/main.rs`, replace the "ready for the running dots and the popup" paragraph with the interaction: the join, the four actions, the dynamic row and the hiding rule, the dots/label and their headroom, the menu overlay, and the pin write. Update the config list with the two new keys. The sample commands gain the taller `--size`.

- [ ] **Step 4: Roadmap honesty**

In "Current state", change the empty-list bullet to the new rule and add the interaction bullet with the evidence mark the closing check will produce (leave the details for Task 15). In the config inventory (the table or list that names the keys), add `dots.show` and `tooltip.enabled`. Do **not** tick the step box here.

- [ ] **Step 5: Check the prose builds**

Run: `cargo test -p omn-dock`
Expected: PASS; the docs compile.

- [ ] **Step 6: Commit**

```bash
git add README.md AGENTS.md crates/omn-dock/src/main.rs docs/dock-roadmap.md
git commit -m "docs(dock): describe the interaction"
```

---

### Task 14: Regenerate the dock captures

**Files:**
- Modify: `scripts/verify-dock-snapshots.sh`
- Modify: `crates/omn-dock/snapshots/*.png`, `SHA256SUMS`
- Modify: `crates/omn-dock/src/dock/previews.rs` (doc comment sizes, if not already in Task 12)

**Interfaces:**
- Consumes: the taller geometry from Task 5/12.
- Produces: new captures, no code.

- [ ] **Step 1: Update the script's sizes**

All centred scenes at 24/15 become `569.968x106.23232`; 20 pt `474.97333x94.1936`; 32 pt `759.95733x130.30976`; 5 items `261.168x106.23232`; 30 items `1033.168x106.23232`; the pointer scenes `530.8x99.136`. Update the comment block above the calls, and the previews doc comment.

- [ ] **Step 2: Regenerate and diff**

```bash
nix develop -c env UPDATE=1 scripts/verify-dock-snapshots.sh
nix develop -c scripts/verify-dock-snapshots.sh
```

Expected: the first prints "dock snapshots: rewritten"; the second "all identical". Inspect at least `dock-dark.png` (label visible, headroom above it), `dock-rest.png` (no label), `dock-exit-0.png` (no label, taller surface) and one pointer scene.

- [ ] **Step 3: The bar stays byte-identical**

```bash
nix develop -c scripts/verify-snapshots.sh
```

Expected: "all identical"; no bar PNG or `SHA256SUMS` is staged.

- [ ] **Step 4: Commit**

```bash
git add scripts/verify-dock-snapshots.sh crates/omn-dock/snapshots \
  crates/omn-dock/src/dock/previews.rs
git commit -m "test(dock): capture the taller dock with its label"
```

---

### Task 15: The live check and the step-4 tick

**Files:**
- Modify: `crates/omn-dock/src/runtime/mod.rs` (a temporary trace, then reverted)
- Modify: `docs/dock-roadmap.md` (tick step 4 and record the evidence)

**Interfaces:**
- Consumes: the built binary and the live niri session.
- Produces: evidence and the tick.

- [ ] **Step 1: Ask the owner before touching the live session**

The check opens and closes windows, launches apps, writes `dock.jsonc`, and takes focus. Get an explicit yes. A full niri restart is not needed for step 4; do not do one.

- [ ] **Step 2: Add a temporary trace**

In `Hub::push` (inside the lock, just after the row is built), print one line per push:

```rust
eprintln!("omn-dock: row {:?}", row.iter().map(|e| e.id.as_str()).collect::<Vec<_>>());
```

Build with `nix develop -c cargo build -p omn-dock` and start `./target/debug/omn-dock`.

- [ ] **Step 3: Run the check**

- With an empty `pinnedApps`, open an app: it appears after the pins (none), the dock shows, a dot appears; close it: the dock hides.
- With one pin: left click focuses its window; left click with no window launches it; a second click focuses, never a second instance.
- A pin whose id differs from the window's app id dots and focuses: write a scratch entry under
  `$XDG_DATA_HOME/applications` with `Name=…` and a `StartupWMClass=…` different from its file stem,
  pin the stem-shaped id, and open the app (the fixtures carry no `.desktop`, so they cannot show
  the class pass).
- Right click: the menu lists the windows, the focused one marked; press a row and it focuses; `Close` closes every window; `Pin It` writes the array only, keeping the comments, and survives a dock restart; `Unpin It` removes it.
- Hover: the label shows above the icon and reads the `.desktop` `Name`; `tooltip.enabled = false` removes it after the reload and the surface shrinks.
- Escape and an outside press close the menu; a second right click on the same icon closes it.
- Four idle seconds print no row line (no polling); `pgrep -f "niri msg"` shows one stream and no action child at rest.

Record what was observed with the roadmap's evidence marks ("observed on one install", "read in source", "to confirm").

- [ ] **Step 4: Remove the trace and run the gates**

Delete the `eprintln!`. Run:

```bash
cargo fmt --check -p omn-dock
cargo test --workspace
cargo clippy -p omn-dock -p omn-theme --all-targets
scripts/verify-snapshots.sh
scripts/verify-dock-snapshots.sh
```

Expected: fmt clean; the whole suite passes; clippy adds no finding in `omn-dock`/`omn-theme`; both verifiers print "all identical".

- [ ] **Step 5: Tick the roadmap and commit**

Change `### [ ] Step 4 — Interaction` to `### [x] Step 4 — Interaction` and add one line under "Done when" with the live evidence and any "to confirm" left for step 7/9 (for example the exact row heights and the label delay).

```bash
git add docs/dock-roadmap.md
git commit -m "docs(dock): close step 4 of the roadmap"
```

---

## Self-Review

- **Spec coverage:** the join and the class pass (Task 1), the `Exec` parser (Task 2), the action order and launcher (Task 3), the running row and catalog (Task 4), the two config keys and headroom (Task 5), `set_state`/`activate` (Task 6), the array-only pin edit (Task 7), the atomic board (Task 8), the menu state/placement/view (Task 9), the single row push (Task 10), the menu overlay and wiring (Task 11), dots and label (Task 12), docs (Task 13), captures (Task 14), live check and tick (Task 15).
- **Interfaces:** `Entry` is defined once in `apps/mod.rs` and used by tasks 1, 3, 4, 6, 9; `Action`/`Job` stay in `apps/launch.rs`; `Menu` is defined in `dock/menu.rs` and only constructed in `runtime/menu.rs`; `Hub::set_pins(entries, config)` matches the watcher and `set_windows(windows)` matches the stream; `PinBoard::toggle(&Pin) -> io::Result<bool>` matches the `Pins` trait.
- **Review Focus mapping:** the join (Task 1), launch order and portability (Tasks 2–3), dynamic row and hiding (Tasks 5, 6, 10), reload preservation (Tasks 5–6, 10), pin write (Tasks 7–8), menu close rules (Task 9), headroom and captures (Tasks 5, 12, 14), UI-thread rule (Tasks 3, 6, 8, 10–12).
- **Granularity:** each task leaves the tree compiling and its own tests passing; the pin text edit and the file board are separate so a failure names the layer; the menu state is testable without an overlay.
- **Open decisions left to the builder, as the design says:** the catalog's eviction (this plan clears at 64), the menu's row fonts/truncation and tail drawing, the warning wording, and whether the label needs a delay (the first live check decides).
