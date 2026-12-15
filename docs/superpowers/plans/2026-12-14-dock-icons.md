# Dock Icons Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Replace the dock's numbered placeholder squares with a pinned list of real applications drawn with icons from the desktop's icon theme, add `specialIcon`, and migrate the AGS dock's lists with one command.

**Architecture:** A new `crates/omn-dock/src/apps/` resolves the pinned list — `.desktop` lookup, icon-theme lookup, and the AGS migration — with no UI dependency. Each display's `Dock` keeps the resolved entries and one decoded `Image` per app (`dock/icons.rs`); the resolver runs on a thread and delivers entries through `update_if`, and Rune's image worker does the rasterization. `dock.jsonc` gains `pinnedApps` and `specialIcon` and loses `items`.

**Tech Stack:** Rust 2024, Rune (`efdfd97`), `serde_json`; no new dependency, no unsafe, no async runtime.

**Spec:** [`design/2026-12-14-dock-icons.md`](../../../design/2026-12-14-dock-icons.md)

## Global Constraints

- Committed code, comments, docs and commit messages are English. Plans and tests keep the privacy rule: invented app ids in fixtures, `/home/person` in tests, no machine paths, no store paths, no real window titles.
- Do not add dependencies. `serde_json` and Rune already cover this step.
- Do not commit or push unless the owner asks: per `AGENTS.md`, each task ends with its changes in the working tree and the verification green. If the owner asks for a commit, use `feat(dock): ...` and tick the step's box in `docs/dock-roadmap.md` in the same commit.
- Never run `cargo fmt` over the workspace (it fails on pre-existing bar files). Format only the files the task touches, by hand.
- The bar must not depend on the dock and the dock must not import `omn-bar`; `crates/omn-dock/tests/layers.rs` enforces both.
- A running scene or live check uses `RUNE_DIRS_ROOT=/tmp/opencode/verify-root` (or another scratch root), so `Config::load()` never writes the real `~/.config/omynix/apps/omn-dock/dock.jsonc`.
- The view never touches the filesystem: resolution happens on a thread, decode on Rune's worker.
- Keep `crates/omn-bar/snapshots/` and `scripts/verify-snapshots.sh` byte-identical.
- Every warning is one line on stderr, prefixed by `omn-dock:` at the runtime boundary, and uses the exact wording the tests in this plan assert.

## Review Focus

- A `specialIcon` (or `.desktop` `Icon=`) name that the icon theme does not contain must draw the labelled fallback, not a blank slot or a panic. Tested in Tasks 2 and 3.
- An `index.theme` whose `Inherits=` loops, is unreadable or is garbage must terminate the theme walk and still reach `hicolor`/`pixmaps`. Tested in Task 2.
- Duplicate pins that differ only by case or a `.desktop` suffix must claim one slot, the first one. Tested in Task 4.
- An empty `pinnedApps` at startup that becomes non-empty on reload must show a correctly sized surface and exclusive zone without a restart. Tested in Tasks 4 and 6.
- More than 60 pins must draw exactly 60, keep the geometry legal, and warn. Tested in Task 4.

---

## Task 1: `.desktop` reader and search

**Files:**
- Create: `crates/omn-dock/src/apps/mod.rs`
- Create: `crates/omn-dock/src/apps/desktop.rs`
- Modify: `crates/omn-dock/src/main.rs` (add `mod apps;` beside `mod dock;`)

**Interfaces:**
- Consumes: nothing.
- Produces:
  ```rust
  // apps/desktop.rs
  pub(crate) struct Desktop {
      pub(crate) name: Option<String>,
      pub(crate) icon: Option<String>,
      pub(crate) exec: Option<String>,
      pub(crate) class: Option<String>,
      pub(crate) no_display: bool,
  }
  pub(crate) fn parse(text: &str) -> Desktop;
  pub(crate) fn search_dirs(
      var: &dyn Fn(&str) -> Option<std::ffi::OsString>,
      home: Option<&std::path::Path>,
  ) -> Vec<std::path::PathBuf>;
  pub(crate) fn find(id: &str, dirs: &[std::path::PathBuf])
      -> Option<(std::path::PathBuf, Desktop)>;
  ```

- [ ] **Step 1: Write the failing tests in `apps/desktop.rs`**

Use a temp-dir helper with the config tests' pattern (`std::env::temp_dir().join(format!("omn-dock-desktop-{}", std::process::id()))`, removed first). Assert:

```rust
#[test]
fn parses_the_fields_the_dock_uses() {
    let text = "[Desktop Entry]\nName=Fixture Editor\nIcon=fixture-editor\nExec=fixture --new\nStartupWMClass=fixture-editor\nNoDisplay=true\n";
    let d = parse(text);
    assert_eq!(d.name.as_deref(), Some("Fixture Editor"));
    assert_eq!(d.icon.as_deref(), Some("fixture-editor"));
    assert_eq!(d.exec.as_deref(), Some("fixture --new"));
    assert_eq!(d.class.as_deref(), Some("fixture-editor"));
    assert!(d.no_display);
}

#[test]
fn a_localised_name_does_not_override_the_plain_one() { /* Name=Fixture / Name[es]=Ficticio */ }

#[test]
fn only_the_desktop_entry_group_is_read() { /* a later [Desktop Action new-window] with Name=Other */ }

#[test]
fn an_invalid_no_display_reads_as_false() { /* NoDisplay=maybe */ }
```

Search tests: two temp data dirs, first with `x.desktop`; assert first-dir wins, the id matches case-insensitively and without `.desktop`, a file named `fixture_app.desktop` with `Name=Fixture App` is found by `"Fixture App"`, a directory named `bad.desktop` and a non-UTF-8 file are skipped without panic, and an unknown id is `None`.

- [ ] **Step 2: Run the tests and watch them fail**

Run: `cargo test -p omn-dock apps::desktop`
Expected: FAIL — the module and functions do not exist.

- [ ] **Step 3: Implement the parser and the search**

Rules the tests pin:
- Only the `[Desktop Entry]` group is read; other groups and comment/blank lines are ignored; `key=value` splits on the first `=`.
- `no_display` is `true` only for `NoDisplay=true` (case-insensitive).
- `search_dirs`: `$XDG_DATA_HOME/applications` (when set and absolute), else `<home>/.local/share/applications`; then `$XDG_DATA_DIRS` split on `:`, else `/usr/local/share:/usr/share`, each with `/applications`; skip empty and relative entries; deduplicate.
- `find`: normalise the id (strip a `.desktop` suffix, lowercase). First try each directory in order with a directory listing, matching `file_stem().eq_ignore_ascii_case(id)`; parse the first hit. Only when no file name matches, scan the same directories in order and return the first entry whose `Name` is `eq_ignore_ascii_case(id)`. Ignore entries that are not regular files, are not UTF-8, or whose extension is not `.desktop`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p omn-dock apps::desktop`
Expected: PASS.

---

## Task 2: Icon-theme lookup

**Files:**
- Create: `crates/omn-dock/src/apps/icons.rs`
- Modify: `crates/omn-dock/src/apps/mod.rs` (add `pub(crate) mod icons;`)

**Interfaces:**
- Consumes: nothing.
- Produces:
  ```rust
  pub(crate) struct Roots {
      pub(crate) data_home: Option<std::path::PathBuf>,
      pub(crate) data_dirs: Vec<std::path::PathBuf>,
      pub(crate) home: Option<std::path::PathBuf>,
      pub(crate) config_home: Option<std::path::PathBuf>,
  }
  pub(crate) fn roots_from(
      var: &dyn Fn(&str) -> Option<std::ffi::OsString>,
      home: Option<&std::path::Path>,
  ) -> Roots;
  pub(crate) fn theme_name(config_home: Option<&std::path::Path>) -> Option<String>;
  pub(crate) fn find(name: &str, roots: &Roots) -> Option<std::path::PathBuf>;
  ```

- [ ] **Step 1: Write the failing tests in `apps/icons.rs`**

Build temp trees and assert:

```rust
#[test]
fn the_theme_chain_follows_inherits_and_stops_on_a_cycle() {
    // a/index.theme: [Icon Theme]\nInherits=b ; b: Inherits=a
    // icon only in hicolor/apps: found through a -> b -> hicolor, and the walk ends.
}

#[test]
fn scalable_wins_over_a_raster_size() { /* both exist; the answer ends in /scalable/apps/x.svg */ }

#[test]
fn the_largest_raster_size_wins() { /* only 48x48 and 256x256; picks 256 */ }

#[test]
fn pixmaps_are_the_last_fallback() { /* only <root>/pixmaps/x.png */ }

#[test]
fn a_missing_icon_is_none() {}

#[test]
fn roots_follow_xdg_order() { /* the same name in data_home and data_dirs; data_home wins */ }

#[test]
fn gtk_settings_pick_the_theme() {
    // config_home/gtk-4.0/settings.ini: [Settings]\ngtk-icon-theme-name=Papirus
    // config_home/gtk-3.0/settings.ini: [Settings]\ngtk-icon-theme-name=Adwaita
    // theme_name(...) == Some("Papirus"); with only gtk-3.0, Some("Adwaita"); with neither, None.
}

#[test]
fn a_name_with_a_slash_is_not_a_path() { /* find("/etc/passwd", ...) == None */ }

#[test]
fn a_broken_index_theme_does_not_stop_the_search() { /* garbage bytes; hicolor still found */ }
```

- [ ] **Step 2: Run the tests and watch them fail**

Run: `cargo test -p omn-dock apps::icons`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement the lookup**

Rules the tests pin:
- `config_home` is `$XDG_CONFIG_HOME` when set and absolute, else `<home>/.config`.
- Icon roots in order: `data_home/icons`, `home/.icons`, then `<dir>/icons` for each `data_dirs` entry. Pixmap roots: `<root>/pixmaps` for `data_home` and each `data_dirs` entry (not `~/.icons`, which is an icon theme root).
- `theme_name`: read `<config_home>/gtk-4.0/settings.ini`, then `gtk-3.0/settings.ini`; return the `gtk-icon-theme-name` value from `[Settings]`. `None` when neither has it.
- `find`: `None` when `name` contains `/` or `\`. Theme chain starts at `theme_name(...).unwrap_or("hicolor")`; append `Inherits=` from the first `<root>/icons/<theme>/index.theme` found (comma-split, trimmed, empty dropped), then `hicolor`; dedupe case-sensitively and stop after 8.
- Probe each theme, each root: `<theme>/scalable/apps/<name>.svg`; then `<theme>/<size>x<size>/apps/<name>.svg`, `<name>.png` for sizes `[512, 256, 128, 96, 64, 48, 32, 24, 22, 16]` in that order; then flat `<theme>/apps/<name>.svg|.png`. A probe counts only for a regular file.
- Then every pixmap root: `<name>.svg`, `<name>.png`.
- Read `index.theme` with `std::fs::read_to_string`; a read error is not fatal.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p omn-dock apps::icons`
Expected: PASS.

---

## Task 3: Entry types, resolution and fixtures

**Files:**
- Modify: `crates/omn-dock/src/apps/mod.rs`
- Create: `crates/omn-dock/src/apps/fixtures.rs`
- Create: `crates/omn-dock/tests/fixtures/icons/fixture-0.svg` … `fixture-7.svg`

**Interfaces:**
- Consumes: `desktop::{find, search_dirs, Desktop}`, `icons::{find as find_icon, roots_from, Roots}`.
- Produces:
  ```rust
  #[derive(Clone, Debug, PartialEq, Eq)]
  pub(crate) struct Pin { pub(crate) id: String, pub(crate) cmd: Option<String> }

  #[derive(Clone, Debug, PartialEq, Eq)]
  pub(crate) enum IconSource {
      File(std::path::PathBuf),
      Fixture(&'static [u8]),
      Missing,
  }

  #[derive(Clone, Debug, PartialEq, Eq)]
  pub(crate) struct Entry {
      pub(crate) id: String,
      pub(crate) name: String,
      pub(crate) class: Option<String>,
      pub(crate) cmd: Option<String>,
      pub(crate) icon: IconSource,
  }

  pub(crate) fn resolve(
      pins: &[Pin],
      special: &std::collections::BTreeMap<String, String>,
      dirs: &[std::path::PathBuf],
      roots: &icons::Roots,
  ) -> (Vec<Entry>, Vec<String>);
  pub(crate) fn resolve_env(
      pins: &[Pin],
      special: &std::collections::BTreeMap<String, String>,
  ) -> (Vec<Entry>, Vec<String>);

  // apps/fixtures.rs
  pub(crate) fn apps(n: usize) -> std::sync::Arc<Vec<Entry>>;
  ```

- [ ] **Step 1: Write the failing tests in `apps/mod.rs`**

```rust
#[test]
fn resolve_keeps_the_pinned_order() {
    // three invented .desktop files and a matching icon tree; assert the ids in order,
    // each Entry.icon is IconSource::File(.../scalable/apps/<name>.svg), names from Name.
}

#[test]
fn a_missing_desktop_is_a_labelled_glyph() {
    // Entry.icon == Missing, Entry.name == the id, exactly one warning containing the id.
}

#[test]
fn special_icon_beats_the_desktop_icon() {}

#[test]
fn special_icon_matches_the_class_and_ignores_case() {
    // desktop: StartupWMClass=Fixture-Class, Icon=theme-icon; map: "fixture-class" -> "special";
    // the chosen file ends in special.svg.
}

#[test]
fn a_special_icon_without_a_file_warns_and_falls_back() {
    // the map names a missing icon; the .desktop Icon is used and a warning names both.
}

#[test]
fn the_fixture_set_cycles_eight_apps() {
    assert_eq!(fixtures::apps(30).len(), 30);
    assert_eq!(fixtures::apps(1)[0].name, "Fixture A");
    assert!(matches!(fixtures::apps(1)[0].icon, IconSource::Fixture(_)));
}
```

Resolve tests use explicit `dirs`/`roots` built from temp trees, never the environment.

- [ ] **Step 2: Run the tests and watch them fail**

Run: `cargo test -p omn-dock apps::`
Expected: FAIL — `Pin`, `Entry`, `resolve` and the fixture module are missing.

- [ ] **Step 3: Implement the types, `resolve`, and the fixture set**

Rules the tests pin:
- For each pin, `desktop::find(&pin.id, dirs)`.
- Unresolved: warning ``no .desktop entry for `{id}`; drawing a labelled glyph``; `Entry { id: pin.id, name: pin.id, class: None, cmd: pin.cmd, icon: Missing }`; keep the position.
- Resolved: `name` is `Name` or the id; `class` is `StartupWMClass`; `cmd` is the pin's.
- Icon candidates in order: the `specialIcon` value for the normalised id, then for the normalised class, else the `.desktop` `Icon`, then the id. Normalise by dropping a trailing `.desktop` and lowercasing. Probe candidates with `icons::find` in order, skipping repeats. Nothing resolved: `Missing`, with one warning naming the last candidate: ``the icon `{name}` for `{id}` is not in the icon theme; drawing a labelled glyph``. When a `specialIcon` was present but a later candidate resolved instead, the warning names both: ``the icon `{special}` for `{id}` is not in the icon theme; using `{chosen}```.
- `resolve_env` builds `desktop::search_dirs`/`icons::roots_from` from `std::env::var_os` and `rune::dirs::home()`.
- Fixtures: 8 apps named `Fixture A`..`Fixture H`, ids `fixture-a`..`fixture-h`, `IconSource::Fixture(include_bytes!("../../tests/fixtures/icons/fixture-N.svg"))`; `apps(n)` repeats the set in order.
- Create the eight SVGs: 48×48 `viewBox`, no `<text>` (system fonts would break snapshot determinism), one distinct shape each — filled circle, rounded square, triangle, diamond, hexagon, ring, two bars, four dots — in eight distinct fills.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p omn-dock apps::`
Expected: PASS.

---

## Task 4: `dock.jsonc` schema and the default file

**Files:**
- Modify: `crates/omn-dock/src/dock/config.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs` (only if a shared type needs a re-export; `Config` stays here)
- Modify: `crates/omn-dock/src/runtime/mod.rs` (compile fixes for `Config: !Copy` only)

**Interfaces:**
- Consumes: `apps::Pin` (from `dock/config.rs` the path is `crate::apps::Pin`).
- Produces:
  ```rust
  pub(crate) struct Config {
      pub(crate) icon_size: f32,
      pub(crate) pinned: Vec<apps::Pin>,
      pub(crate) special: std::collections::BTreeMap<String, String>,
      pub(crate) mode: Magnify,
      pub(crate) anchor: Anchor,
      pub(crate) timing: Timing,
      pub(crate) glass: bool,
      pub(crate) blur: bool,
      pub(crate) theme: Theme,
      pub(crate) sweep: bool,
  }
  impl Config {
      pub(crate) fn items(&self) -> usize;          // self.pinned.len()
      pub(crate) fn render(&self) -> String;        // the documented JSONC file
      pub(crate) fn geometry(&self) -> Geometry;    // with_items(items().max(1))
  }
  pub(crate) fn pinned_from(value: &Value, warnings: &mut Vec<String>) -> Vec<apps::Pin>;
  pub(crate) fn special_from(value: &Value, warnings: &mut Vec<String>)
      -> std::collections::BTreeMap<String, String>;
  ```

**Tests to write first:** in `config.rs`, remove the three `items` tests and the `items` field uses, then add:

```rust
#[test]
fn the_default_file_documents_the_pinned_list() {
    let text = Config::default().render();
    assert!(text.contains("\"pinnedApps\": []"));
    assert!(text.contains("\"specialIcon\": {}"));
    assert!(!text.contains("\"items\""));
    let (parsed, warnings) = Config::from_jsonc(&text).expect("the documented default parses");
    assert_eq!(parsed, Config::default());
    assert!(warnings.is_empty());
}

#[test]
fn pinned_apps_keep_order_and_read_cmd() {}

#[test]
fn a_bad_pin_warns_and_skips() { /* "x", 7, {}, {"id": 3}, {"id": ""} -> all skipped, one each */ }

#[test]
fn a_bad_cmd_warns_and_keeps_the_entry() {}

#[test]
fn duplicate_ids_keep_the_first() { /* "org.example.Editor", "org.example.editor", "org.example.Editor.desktop" -> one */ }

#[test]
fn more_than_sixty_pins_drop_the_tail() { /* 61 -> 60, one warning */ }

#[test]
fn special_icon_reads_string_values_and_drops_others() {}

#[test]
fn a_non_object_list_or_map_keeps_its_default() {
    let (config, warnings) = Config::from_jsonc(r#"{"pinnedApps": 3, "specialIcon": []}"#)
        .expect("valid JSONC");
    assert!(config.pinned.is_empty() && config.special.is_empty());
    assert_eq!(warnings, vec![
        "`pinnedApps` is not an array; keeping the default",
        "`specialIcon` is not an object; keeping the default",
    ]);
}

#[test]
fn the_removed_items_key_warns_once() {
    let (_, warnings) = Config::from_jsonc(r#"{"items": 9}"#).expect("valid JSONC");
    assert_eq!(warnings, vec!["`items` was replaced by `pinnedApps`; ignoring it"]);
}
```

- [ ] **Step 1: Add the failing tests and run them**

Run: `cargo test -p omn-dock dock::config`
Expected: FAIL — `pinned`, `special`, `render`, `items()` and the helpers do not exist.

- [ ] **Step 2: Implement the fields, parsing and rendering**

- `Config` derives `Clone` (not `Copy`); `Default` has empty `pinned`/`special`; delete the `items` field and the `items(...)` parser.
- Parse `pinnedApps` and `specialIcon` with the helpers; warn and skip malformed entries; dedupe on the normalised id (first wins); cap at `layout::ITEMS_MAX` (60) with one warning; a non-array `pinnedApps` warns ``"`pinnedApps` is not an array; keeping the default"``; a non-object `specialIcon` warns ``"`specialIcon` is not an object; keeping the default"``; a non-string value warns and drops the key.
- `items()` is `pinned.len()`; `geometry()` is `Geometry::from_icon_size(self.icon_size, self.anchor.ambient()).with_items(self.items().max(layout::ITEMS_MIN))`. `layout::ITEMS_DEFAULT` loses its only user: delete it.
- Replace `const FIRST_RUN` with `Config::render(&self)`: a JSONC document with the same comments as today, `"pinnedApps"` and `"specialIcon"` after `magnify`, and no `items`. Serialise the two lists with `serde_json::to_string` per entry (`BTreeMap` keeps the map sorted); an empty list is `[]`/`{}` on one line. `write_default` writes `Config::default().render()`.
- The warning texts are exactly the ones the tests assert.
- Compile fixes: `run()` in `runtime/mod.rs` moves `config` into the `displays.iter().map(...)` closure; pass `&config` and make `overlay` take `&Config` (it only calls `config.geometry()`, `config.dock()`, `config.blur`, `config.sweep`, `config.anchor`). `watch_config(&docks, config)` still takes it by value after the map.

- [ ] **Step 3: Run the config tests and the crate tests**

Run: `cargo test -p omn-dock dock::config`
Expected: PASS.

Run: `cargo test -p omn-dock`
Expected: PASS for everything except the dock snapshots, which Task 5 regenerates; if the render tests still pass, the placeholder scenes are unchanged so far.

---

## Task 5: Decoded icons, the drawn row, scenes and snapshots

**Files:**
- Create: `crates/omn-dock/src/dock/icons.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs`
- Modify: `crates/omn-dock/src/dock/view.rs`
- Modify: `crates/omn-dock/src/dock/theme.rs` (doc comments only)
- Modify: `crates/omn-dock/src/dock/previews.rs`
- Modify: `crates/omn-dock/src/dock/tests.rs`
- Modify: `scripts/verify-dock-snapshots.sh` (add `UPDATE=1`)
- Rewrite: `crates/omn-dock/snapshots/*.png`, `crates/omn-dock/snapshots/SHA256SUMS`

**Interfaces:**
- Consumes: `apps::{Entry, IconSource}`, `apps::fixtures::apps` (from `dock/` the paths are `crate::apps::...`).
- Produces:
  ```rust
  // dock/icons.rs
  pub(crate) struct Icons {
      images: Vec<Option<rune::Image>>,
      key: Option<(Vec<(String, apps::IconSource)>, f32, f32)>,
      cache: Option<rune::ImageCache>,
  }
  impl Icons {
      pub(crate) fn load(&mut self, waker: rune::Waker, scale: f32, icon: f32, entries: &[apps::Entry]);
      pub(crate) fn load_blocking(&mut self, scale: f32, icon: f32, entries: &[apps::Entry]);
      pub(crate) fn get(&self, i: usize) -> Option<&rune::Image>;
  }

  // dock/mod.rs
  impl Dock {
      pub(crate) fn with_apps(mut self, apps: std::sync::Arc<Vec<apps::Entry>>) -> Self;
      pub(crate) fn with_scale(mut self, scale: f32) -> Self;
      pub(crate) fn setup(&mut self, waker: rune::Waker);
      pub(crate) fn set_apps(&mut self, apps: std::sync::Arc<Vec<apps::Entry>>) -> bool;
      pub(crate) fn load_icons(&mut self);
      pub(crate) fn load_icons_blocking(&mut self);
  }
  ```

**Tests to write first:** in `tests.rs` (add `use crate::apps;`):

```rust
#[test]
fn a_real_icon_draws_in_its_slot_and_a_missing_one_falls_back() {
    let g = Geometry::from_icon_size(24.0, Anchor::Center.ambient()).with_items(2);
    let mut dock = Dock::new(g, Magnify::Full).with_scale(2.0);
    let mut entries = (*apps::fixtures::apps(1)).clone();
    entries.push(apps::Entry { id: "gone".into(), name: "Gone".into(), class: None, cmd: None, icon: apps::IconSource::Missing });
    dock = dock.with_apps(std::sync::Arc::new(entries));
    dock.load_icons_blocking();
    assert!(dock.icons.get(0).is_some_and(|i| i.is_ready()));
    assert!(dock.icons.get(1).is_none());
    let mut rt = runtime(dock);
    assert!(rt.presented("dock-item-0").is_some());
    assert!(rt.presented("dock-item-1").is_some());
}
```

Also keep one test asserting the `dock-item-<i>` box is the icon's size and does not move when the icon arrives (draw before `load_icons_blocking`, then after; same rect).

- [ ] **Step 1: Run the new tests and watch them fail**

Run: `cargo test -p omn-dock a_real_icon_draws`
Expected: FAIL — `Icons`, `with_apps`, `setup` and the fixture load are missing.

- [ ] **Step 2: Implement `Icons` and the `Dock` plumbing**

- `Icons::load`: skip when `(entries.map(id, icon), icon, scale)` equals the stored key. Otherwise request one image per entry: `File(path)` → `cache.file(path, icon, scale)`, `Fixture(bytes)` → `cache.svg(*bytes, icon, scale)`, `Missing` → `None`. Create `ImageCache::new(waker)` once and keep it. `get(i)` returns `images.get(i).and_then(Option::as_ref)`.
- `Icons::load_blocking`: same, with `ImageCache::new(std::sync::Arc::new(|| {}))`, then `wait()` every image; ignore an error (the slot falls back).
- `Dock`: add `apps: Arc<Vec<apps::Entry>>`, `icons: Icons`, `waker: Option<Waker>`, `scale: f32`; `Dock::new` initialises empty/`None`/`1.0`. Declare `pub(crate) mod icons;` in `dock/mod.rs`.
- `with_apps`, `with_scale`, `setup(waker)` (store, then `load_icons`), `set_apps` (store when `*apps != *self.apps`, then `load_icons` if a waker is set; return whether it changed), `load_icons` (needs a waker) and `load_icons_blocking`.
- `Dock::reload`: when it rebuilds (`*self = config.dock()`), preserve `apps`, `icons`, `waker`, `scale`, `backdrop` and `capture`, and call `load_icons()` in both branches when the geometry or the icon size changed.

- [ ] **Step 3: Draw the row**

In `view.rs` (add `SurfaceFit` to the `rune` import), keep the three nested boxes and the keys. For each `(i, entry)` from `s.apps.iter().enumerate()` zipped with `g.item_rects()`:
- `square` gets `.label(&entry.name)` and, when `s.icons.get(i).filter(|icon| icon.is_ready())` is `Some(icon)`, a child `el().w_full().h_full().pixels_fit(icon.pixels(), SurfaceFit::Fit)`; no fill, no radius.
- Otherwise the fallback: `.radius(g.item_radius()).fill(theme::item(i)).items_center().justify_center()` and a `text(initial)` child keyed `dock-label-{i}`, where `initial` is the first `char` of `entry.name` uppercased (or `?`), with `TextStyle::new((g.icon * 0.52).max(9.0), 600.0).family(Family::Named("Inter"))`.
- The row loop count is `s.apps.len()`; when it exceeds the geometry's items, draw only the geometry's slots.
- Update `theme.rs`'s module and function docs: `item`/`label` are the labelled fallback, not placeholders.

- [ ] **Step 4: Move the scenes to fixtures**

In `previews.rs`:
- `scene(s, icon, items, mode, focus)` does
  `*s = Dock::new(Geometry::from_icon_size(icon, Anchor::Center.ambient()).with_items(items), mode).with_scale(2.0).with_apps(apps::fixtures::apps(items));`,
  then `s.load_icons_blocking()`, then `s.backdrop = true; s.sweep = false;` and the existing `settle`.
- `pointer_scene` does the same with its 15 fixture apps and 2.0 scale.
- `exit_scene`: add `.with_scale(2.0).with_apps(apps::fixtures::apps(15))` to the `live` dock and call `live.load_icons_blocking()` before the `Runtime` is built; at the end, the `*s = Dock::new(g, Magnify::Full)` return value gets the same `.with_scale(2.0).with_apps(...)` plus `s.load_icons_blocking()`, so the captured PNG has the decoded glyphs.

- [ ] **Step 5: Run the render tests**

Run: `cargo test -p omn-dock`
Expected: PASS; the scene count/geometry tests still read `15`, `5`, `30` because the fixture list supplies those counts.

- [ ] **Step 6: Add `UPDATE=1` to `scripts/verify-dock-snapshots.sh`**

Before the final `sha256sum -c`, add:

```sh
if [ "${UPDATE:-0}" = 1 ]; then
  sha256sum "$SNAPSHOTS"/*.png > "$SNAPSHOTS/SHA256SUMS"
  echo "dock snapshots: rewritten"
  exit 0
fi
```

- [ ] **Step 7: Regenerate and verify the dock captures**

Run: `RUNE_DIRS_ROOT=/tmp/opencode/verify-root UPDATE=1 scripts/verify-dock-snapshots.sh`
Expected: `dock snapshots: rewritten`.

Run: `RUNE_DIRS_ROOT=/tmp/opencode/verify-root scripts/verify-dock-snapshots.sh`
Expected: `dock snapshots: all identical`.

Run: `RUNE_DIRS_ROOT=/tmp/opencode/verify-root scripts/verify-snapshots.sh`
Expected: `snapshots: all identical` (the bar is untouched).

---

## Task 6: Runtime resolution, setup and empty hiding

**Files:**
- Modify: `crates/omn-dock/src/runtime/mod.rs`
- Modify: `crates/omn-dock/src/dock/mod.rs` (only if `setup` needs exporting)

**Interfaces:**
- Consumes: `apps::resolve_env`, `apps::Pin`, `Dock::set_apps`, `Config::pinned`, `Config::special`.
- Produces:
  ```rust
  fn visible(config: &Config) -> bool;  // !config.pinned.is_empty()
  fn deliver(docks: &[OverlayHandle<Dock>], entries: Vec<apps::Entry>);
  ```

- [ ] **Step 1: Write the failing tests in `runtime/mod.rs`**

```rust
#[test]
fn an_empty_pinned_list_hides_the_dock() {
    assert!(!visible(&Config::default()));
    let one = Config { pinned: vec![apps::Pin { id: "fixture-a".into(), cmd: None }], ..Config::default() };
    assert!(visible(&one));
}
```

- [ ] **Step 2: Run the test and watch it fail**

Run: `cargo test -p omn-dock an_empty_pinned_list_hides_the_dock`
Expected: FAIL — `visible` is missing.

- [ ] **Step 3: Wire the overlay, the resolver and the watcher**

- `overlay`: build `let mut dock = config.dock().with_scale(display.scale as f32);`, add `.setup(Dock::setup)` to the configured overlay (the builder chain beside `.exclusive_zone`, as the bar does), and after `handle.show()` call `handle.hide()` when `!visible(config)`.
- `run()`: after the docks are built, call `watch_config(&docks, config)` (which now always spawns). If `Config::path()` is `None`, the watcher still resolves once and then exits.
- `watch_config(docks: &[OverlayHandle<Dock>], applied: Config)`: clone the handles and `applied`; in the thread, first resolve `apps::resolve_env(&applied.pinned, &applied.special)`, print each warning as `omn-dock: {warning}`, and `deliver`; then, when a path exists, run the existing 2 s loop.
- In the loop, after `keep_startup_keys`, compare `next.pinned`/`next.special` with the applied values *before* `keep_startup_keys` overwrites `applied` (capture the old values first). If either changed, resolve and `deliver` the new entries, then `apply`.
- `deliver`: for every dock `update_if(|s, _| s.set_apps(Arc::new(entries.clone())))`.
- `apply`: keep the resize/zone/backdrop/update, then `if visible(config) { dock.show() } else { dock.hide() }`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p omn-dock`
Expected: PASS.

---

## Task 7: Migrating the AGS pinned list

**Files:**
- Create: `crates/omn-dock/src/apps/migrate.rs`
- Modify: `crates/omn-dock/src/apps/mod.rs` (add `pub(crate) mod migrate;`)
- Modify: `crates/omn-dock/src/main.rs`
- Modify: `crates/omn-dock/src/dock/config.rs` (make `pinned_from`/`special_from` `pub(crate)`)
- Modify: `README.md`

**Interfaces:**
- Consumes: `Config::{from_jsonc, path, render, default}`, `config::{pinned_from, special_from}`, `omn_theme::jsonc`.
- Produces:
  ```rust
  pub(crate) fn run(arg: Option<&std::ffi::OsStr>) -> Result<std::path::PathBuf, String>;
  pub(crate) fn migrate(source: &std::path::Path, target: &std::path::Path)
      -> Result<std::path::PathBuf, String>;
  ```

- [ ] **Step 1: Write the failing tests in `apps/migrate.rs`**

Fixture JSON (invented data only):

```json
{"dock":{"pinnedApps":[{"id":"org.example.Files"},{"id":"org.example.Editor","cmd":"editor --new"},{"id":7},{"id":"org.example.Files"}],"specialIcon":{"org.example.Files":"folder-symbolic","org.example.Editor":9}}}
```

Assert `migrate(&ags, &target)`:
- returns `target + ".new"`, which exists and whose `Config::from_jsonc` gives `pinned == [Files, Editor{cmd}]` in order and `special` with only the string value;
- never creates or modifies `target`;
- a second run rewrites `.new`;
- a missing `dock` key gives empty lists and is not an error;
- invalid JSON is `Err`;
- the target's existing `theme`/`magnify` values survive into `.new` when the target exists.

- [ ] **Step 2: Run the tests and watch them fail**

Run: `cargo test -p omn-dock apps::migrate`
Expected: FAIL — the module does not exist.

- [ ] **Step 3: Implement the migration and the CLI**

- `run`: source = the argument or `rune::dirs::home().join(".config/omn-dock-ags/config.json")`; target = `Config::path()`; missing home/target is an `Err`.
- `migrate`: read the source, `jsonc::normalize`, parse; take `dock.pinnedApps`/`dock.specialIcon` through `pinned_from`/`special_from`; read the target with `std::fs::read_to_string` + `Config::from_jsonc` (`NotFound` → default, other errors → `Err`); set the two fields; write `target + ".new"` (create the parent directory) with `render()`.
- `main`: if the first argument is `--migrate-ags`, call `apps::migrate::run(...)`, print `wrote {path}` on success, or `omn-dock: {err}` and exit 1; else `runtime::run()`.
- `README.md`: a "Migrating the AGS dock" section with the command, the default AGS path, the `.new` review step, and the manual procedure (copy `dock.pinnedApps` and `dock.specialIcon` into `dock.jsonc`).

- [ ] **Step 4: Run the tests**

Run: `cargo test -p omn-dock apps::migrate`
Expected: PASS.

---

## Task 8: Documentation, roadmap and the full verification

**Files:**
- Modify: `crates/omn-dock/src/main.rs` (crate docs)
- Modify: `README.md`
- Modify: `AGENTS.md`
- Modify: `design/2026-12-11-dock-spike.md` (`TODO(icons)`)
- Modify: `docs/dock-roadmap.md` (step 2, schema table, current state)

**Interfaces:**
- Consumes: everything above.
- Produces: no code.

- [ ] **Step 1: Update the crate docs and the README**

- `main.rs`: the doc paragraph changes from placeholder squares to the pinned list and its icons; the settings paragraph lists `pinnedApps`/`specialIcon` and says an empty list hides the dock; the examples gain `omn-dock --migrate-ags`.
- `README.md`: the dock's configuration section gains `pinnedApps` and `specialIcon` and loses `items`; document the resolution order (`.desktop`, `specialIcon`, theme, labelled fallback) and that the dock is hidden with no pins.
- `AGENTS.md`: add `apps/` (`mod.rs`, `desktop.rs`, `icons.rs`, `migrate.rs`), `dock/icons.rs`, `tests/fixtures/icons/`, and the snapshot rule that the dock captures regenerate while the bar's stay byte-identical.
- `design/2026-12-11-dock-spike.md`: replace the `TODO(icons)` block with the decision (the AGS box, no per-pixel crop) and the lookup summary, pointing at the new design note.

- [ ] **Step 2: Close the roadmap step**

Tick `[ ] Step 2` to `[x]`, add the "Observed on one install (2026-12-14)" paragraph with the live-check results, update the schema table (`pinnedApps`/`specialIcon` landed), and the "current state" sentence that still says placeholder squares.

- [ ] **Step 3: Run the whole verification**

```sh
cargo test --workspace
cargo clippy -p omn-dock -p omn-theme --all-targets
cargo fmt --check -p omn-dock
RUNE_DIRS_ROOT=/tmp/opencode/verify-root scripts/verify-snapshots.sh
RUNE_DIRS_ROOT=/tmp/opencode/verify-root scripts/verify-dock-snapshots.sh
git diff --check
```

Expected: every test green; clippy with no new warnings; fmt clean for the dock; both verifiers print "all identical"; `git diff --check` silent.

- [ ] **Step 4: Privacy and layering greps**

```sh
git diff -U0 | grep -Ei '/home/|/nix/store|nixunx' || true
grep -rn 'omn_bar\|omn-bar' crates/omn-dock/src crates/omn-dock/tests || true
```

Expected: nothing from the first command except the sanctioned `/home/person` in new tests; the second finds no code import (the comments/tests that already name the bar stay).

- [ ] **Step 5: Live check (owner approval required before starting it)**

With a scratch config, never the real one:

```sh
OMN_DOCK_CONFIG=/tmp/opencode/dock-icons.jsonc ./target/debug/omn-dock
```

- Pin apps that exist on this machine, plus one invented id; confirm two real icons and one labelled fallback draw.
- Remove a pin and add another while it runs: the row resizes without a restart.
- With the config reverted to `pinnedApps: []`, the dock disappears; restore a pin and it returns.
- While the pointer moves over the row, `strace -f -e trace=openat,newfstatat` on the dock (when `strace` is available) shows no reads under any `icons/` directory after the first decode.
- `pkill -x omn-dock` and confirm no `omn-dock` layer remains (`niri msg layers`).

Record the result in the roadmap's observed paragraph, or mark the live reload "to confirm" if the owner declines.

---

## Self-review notes

- **Spec coverage:** every spec section has a task — schema (4), `.desktop` (1), theme/inheritance/sizes/pixmaps (2), `specialIcon` + fallback (3), drawing + cache + snapshots (5), off-thread resolution + empty hiding (6), migration (7), docs/roadmap/live (8).
- **Types:** `Pin`, `IconSource`, `Entry` are defined once in Task 3 and used unchanged; `Config::pinned`/`special` names match Tasks 4-7; `Icons::load`/`get` match Task 5's tests.
- **No commits** are planned because `AGENTS.md` forbids them without a request; each task ends with its tests green.
