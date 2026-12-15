# Dock step 2: real icons, the pinned list and `specialIcon`

**Status:** design for approval. Step 2 of [`docs/dock-roadmap.md`](../docs/dock-roadmap.md).

**Goal.** Replace the numbered placeholder squares with a hand-pinned list of real applications,
each drawn with its own icon from the desktop's icon theme. A missing app still draws something
legible in its slot. The AGS dock's `pinnedApps` and `specialIcon` migrate with one command.

**Out of scope.** Launching or focusing (`cmd` is stored, not used; step 4), running apps and
dots (step 3), tooltips (step 4), the popup, monitors and auto-hide.

## Observed and read

- AGS resolves an app through AstalApps and asks GTK's icon theme for the glyph
  (`lib/dock-state.ts:101-130`, `lib/magnifier.ts:197-215`; read in source). Its `findApp` matches
  the `.desktop` entry, then the exec, the name and the icon name (`lib/apps.ts:46-58`).
- The legacy dock read `specialIcon` as a config-level `{ app class: icon name }` map, before the
  theme lookup (`omn-dock-legacy/lib/helpers.ts:84-88`); the current AGS dock does not read it.
- A live AGS config pins 28 apps as `{ id }` or `{ id, cmd }` on one install (observed
  2026-12-14); the shipped default list is shorter (`lib/config-logic.ts:134`).

## Data flow

```
dock.jsonc ──Config::load (existing)──> pinnedApps: Vec<Pin> + specialIcon: map
                                              │
        resolver thread (start-up, then on a pin/icon change) ── .desktop + icon files
                                              │  Arc<Vec<apps::Entry>>
        each display's Dock (update_if) ── Icons::load(scale, icon_size) ── ImageCache decode
                                              │
                                            view
```

The view never touches the filesystem. Resolution (directory walks and `stat`s) runs on a thread;
rasterization runs on Rune's image worker. A `Dock` keeps one `Image` per pinned app and the
`ImageCache` that owns them.

## `dock.jsonc`

Add two keys and remove one:

```jsonc
  // The apps pinned to the dock, left to right. Each entry is a .desktop id plus an optional
  // "cmd" that step 4 runs instead of the entry's Exec. An empty list hides the dock.
  // Up to 60, first occurrence wins on a duplicate id. Examples (not shipped as defaults):
  //   { "id": "org.gnome.Nautilus" }, { "id": "firefox", "cmd": "firefox --new-window" }
  "pinnedApps": [],

  // App id or StartupWMClass to an icon name, checked before the .desktop "Icon". Any app the
  // dock can show uses this map.
  "specialIcon": {},
```

- `items` is removed. A file still carrying it warns once (`items was replaced by pinnedApps`) and
  ignores it. The first-run file documents the two new keys and writes empty defaults.
- `pinnedApps`: an array of objects; an entry needs a non-empty string `id` (a non-object, a
  missing id or an empty id warns and skips). An empty or non-string `cmd` warns and keeps the
  entry without it. Duplicate ids compare case-insensitively and later entries are dropped with a
  warning. More than 60 entries warn and the tail is dropped.
- `specialIcon`: an object of app key to icon name; non-string values warn and drop. Keys and app
  ids compare case-insensitively, with a `.desktop` suffix ignored.
- Empty `pinnedApps` means no dock: the overlay is created and immediately hidden, and shown again
  when a reload makes the list non-empty. The surface geometry uses one item when hidden, so a
  hidden dock still has a legal size.

`Config` loses `Copy` (it now holds a `Vec`); it stays `Clone + PartialEq`. Every call site that
moved it by value takes a reference instead.

## Resolving a pinned app

`apps::resolve(config) -> (Vec<Entry>, Vec<String>)`, in pinned order:

1. Find the `.desktop` file. Search `$XDG_DATA_HOME/applications` (default
   `~/.local/share/applications`) then each `$XDG_DATA_DIRS` entry (default
   `/usr/local/share:/usr/share`) plus `/applications`, in order; the first hit wins. The file name
   is `<id>.desktop` compared case-insensitively; a missing `.desktop` suffix is added. If no file
   matches the id, match the entry's `Name` case-insensitively as a fallback; otherwise the entry
   is unresolved. No substring or exec scanning: it is not predictable.
2. Parse the `[Desktop Entry]` group for `Name`, `Icon`, `Exec`, `StartupWMClass`, `NoDisplay`.
   Only the unlocalised `Name` is read; localised names belong to step 4's tooltip. `NoDisplay` is
   recorded but does not filter a pinned entry: the user asked for it.
3. Choose the icon name: the `specialIcon` value for the id (or the class) if present, else the
   `.desktop` `Icon`, else the id itself.
4. Resolve that name to a file (next section). `Entry { id, name, class, cmd, icon: File(path) }`;
   unresolved becomes `icon: Missing` and a one-line warning. The entry keeps its slot and draws a
   labelled tile.

`Entry` is the shape steps 3-4 will reuse (`name` for the tooltip, `class` and `cmd` for
launch-or-focus).

## Icon theme lookup

`apps::icons` takes an injected `Roots` (so tests never read the real system):

1. Theme name: `$XDG_CONFIG_HOME/gtk-4.0/settings.ini`, then `gtk-3.0/settings.ini`, key
   `gtk-icon-theme-name` in `[Settings]`; default `hicolor`.
2. Root order: `$XDG_DATA_HOME/icons`, `~/.icons`, then `<dir>/icons` for every `$XDG_DATA_DIRS`
   entry, then `<dir>/pixmaps` for each of those roots (legacy unthemed icons).
3. Theme chain: the named theme, then its `Inherits=` list from `<root>/icons/<theme>/index.theme`
   (comma separated), then `hicolor`, with a visited set and a depth cap of 8.
4. For each theme, for each root, probe in this order: `<theme>/scalable/apps/<name>.svg`, then
   `<theme>/<size>x<size>/apps/<name>.svg|.png` for sizes 512, 256, 128, 96, 64, 48, 32, 24, 22,
   16, then flat `<theme>/apps/<name>.svg|.png`. `scalable` first keeps SVGs crisp at any scale;
   the size order prefers the largest raster and is deterministic. Symbolic themes are not used:
   their glyphs are designed to be recoloured, which the dock cannot do.
5. Then `pixmaps/<name>.svg|.png` across the roots.
6. No file: `Missing`.

Rune decodes the chosen file on its worker (`ImageCache::file`), so no new dependency. An SVG
rasterizes to the peak the magnified square reaches (the icon size times `MAX_SCALE * EXPANSION`)
at the window scale, capped at 256 device pixels: decoding at the rest size would be upscaled under
the pointer and soften, while the cap keeps the list's bytes bounded. At rest the same raster is
minified through Rune's prefiltered mips. The AGS rule is kept: the glyph is drawn in its box as
the theme provides it, internal padding included. No per-pixel crop.

## Drawing

- The row still walks `geometry.item_rects()`; the count is `pinnedApps.len()`. Nothing else in
  the curve, the anchor or the band changes.
- A real icon draws `el().size(icon, icon).pixels_fit(icon.pixels(), SurfaceFit::Fit)` in the
  existing `dock-item-<i>` box, and only once `is_ready()`; the box is laid out before the decode
  lands, so nothing jumps.
- The tinted square goes away: the icon sits on the pill, as in AGS. The fallback keeps the old
  look on purpose: a `theme::item(i)` tile with the app's initial in `theme::label()`, its text
  sized from the icon (`icon * 0.52`, at least 9 pt). Both `theme` functions become fallback-only
  and their doc comment says so.
- Keys, roles and the band stay as they are, so the render and motion tests keep reading the same
  tree.

## Caching and reload

- `Dock` gains `apps: Arc<Vec<Entry>>`, `icons: Icons`, `waker: Option<Waker>` and `scale: f32`
  (from `display.scale` when the overlay is built). `setup` stores the waker and loads the icons.
- `Icons` holds one image per entry and is rebuilt only when the list, the icon size or the scale
  changes (one comparison over `(id, source)`); `ImageCache` is content-addressed, so an unchanged
  file is not decoded twice. Bound: the pinned cap (60) times the 256 px raster cap (about
  350 KB each with mips, worst case under 21 MB; typically under 1 MB).
- The watcher resolves only when `pinnedApps` or `specialIcon` changed; otherwise it applies the
  rest of the config as today. A resolution is delivered to every display through `update_if`,
  which loads the images with that dock's waker.
- `Dock::reload` keeps `apps`, `icons`, `waker`, `scale`, `backdrop` and `capture` when it rebuilds
  the pose for a new item count; the runtime reloads the icons right after.
- An empty list hides every overlay; a non-empty one resizes, updates, then shows. No restart is
  needed for pin changes.

## Snapshots and fixtures

- The render path must stay reproducible, so the scenes never read the system theme. `apps` gains
  a small fixture set (invented ids, deterministic SVG glyphs embedded with `include_bytes!`); a
  scene loads them with a no-op waker and blocks on `Image::wait()` before the single captured
  frame, so every icon is decoded in the PNG.
- All dock scenes move from "15 placeholders" to "the first N fixture apps"; the pointer and exit
  scenes keep their counts. Every dock PNG and `SHA256SUMS` is regenerated; the bar's snapshots and
  its verifier stay byte-identical.

## Migration

`omn-dock --migrate-ags [PATH]`, dispatched in `main` before any window is created (it runs
headless):

- `PATH` defaults to `~/.config/omn-dock-ags/config.json`. Unreadable or invalid: one-line error,
  exit 1.
- Read `dock.pinnedApps` (order kept, `cmd` kept) and `dock.specialIcon` (string values). Reuse the
  config parser's rules, so a malformed entry warns and skips and duplicates keep the first. A
  missing key is not an error.
- Write `<target>.new`, where target is `$OMN_DOCK_CONFIG` or the normal `dock.jsonc` path. The
  file is the same documented shape as the first run, with the migrated lists and the target's
  current values for every other key (or the defaults when it does not exist yet). Never overwrite
  `dock.jsonc`; print both paths. Re-running overwrites `.new`.
- `README.md` also documents the manual route for someone who runs no tool: copy the two arrays
  from the AGS file into `dock.jsonc`.

## Verification

- Unit tests: `.desktop` parse and search order; gtk settings and `Inherits` (including a cycle);
  size preference; pixmaps; `specialIcon` precedence and key matching; config defaults, empty list,
  60 cap, duplicates, bad entries, removed `items`; resolve with a missing entry; migration from a
  fixture AGS file (order, `cmd`, map, malformed entries, missing keys, `.new` never touches the
  target).
- Render tests: a real icon draws in its slot; a missing app draws the labelled tile; an empty list
  hides (runtime test); the existing geometry and motion tests still pass, with the scene count
  coming from the fixture list.
- `cargo test --workspace`, both snapshot verifiers, `cargo clippy -p omn-dock -p omn-theme
  --all-targets`, `cargo fmt --check` on the files touched, `git diff --check`, privacy greps.
- Live check, with approval: a scratch `OMN_DOCK_CONFIG` pinning apps that exist on this machine,
  icons visible, a hover with no per-frame file reads (`strace -f -e trace=openat` on the running
  dock), and a reload that adds/removes a pin without restarting. Marked "observed on one install"
  in the roadmap.
