# Portable effects, settings and named profiles — design

## Intent

Make the glass/effect appearance configurable from `omn-settings` without tying the project to a
single Wayland compositor, and let users save named effect profiles, apply them later, and unapply
them to restore the previous effect state.

The architecture deliberately separates:

- **Effect settings** stored in the active component configs (`settings.jsonc` for bar/popups,
  `dock.jsonc` for dock). These are the source of truth for the running views.
- **Effect profiles** stored in a separate library file. A profile is a named snapshot of effect
  settings for all three surfaces. Applying a profile copies its values into the active configs;
  unapplying restores the values that were active before the first profile was applied.

Profiles never replace themes or `colors.jsonc`: colours continue to come from the existing
theming/palette. Profiles only capture effect parameters.

## Goals

- A shared effect model in `omn-config` with modes `auto`, `compositor`, `simulated` and `opaque`.
- Configurable per surface (`bar`, `popups`, `dock`): mode, opacity, border, blur sigma, frost.
  Radius is included in the schema and applied to rounded surfaces where the component has a
  configurable radius; bar/dock keep their geometry unchanged unless the visual radius applies
  without changing row layout.
- `auto`: use compositor blur when supported, otherwise use the dense opaque fallback.
- `compositor`: always request compositor blur/material (the compositor may ignore it).
- `simulated`: render a Rune-only themed background inside the surface and blur it with
  `El::backdrop_blur`; never claims to blur the desktop.
- `opaque`: dense solid themed tint, no blur material and no compositor backdrop request.
- Settings window gains an **Effects** page with per-surface controls and a **Profiles** section:
  save current state under a custom name, apply an existing profile, update a profile, delete it,
  and unapply the active profile.
- Applying/unapplying writes both component files through the existing worker's preflight and
  rollback transaction, preserving comments, key order and unknown keys.
- Existing `style.glass` / `style.blur` keys keep working as legacy inputs when `effects` is
  absent; new writes use the `effects` blocks.

## Non-goals

- No attempt to read the desktop or other windows with Rune.
- No compositor-specific protocol code in the bar/dock views; capability checks stay behind
  Rune's `window_backdrop_supported` and existing wiring.
- No theme/palette snapshot in profiles.
- No cloud sync or profile import/export UI.
- No new workspace dependency outside the existing Rune/omn crates.

## Configuration schema

Each component file gets an `effects` object for its surfaces. Missing keys use the component's
current defaults, preserving today's appearance:

```jsonc
"effects": {
  "mode": "auto",          // auto | compositor | simulated | opaque
  "opacity": 0.52,         // 0.05..=1.0 tint alpha
  "radius": 28,            // 0..=64 pt where the surface has rounded corners
  "border": 1,             // 0..=4 pt hairline
  "blur_sigma": 18,        // 0..=80 pt, simulated mode only
  "frost": 0.55            // 0..=1, simulated/preview amount
}
```

- `settings.jsonc`: `effects.bar` and `effects.popups`.
- `dock.jsonc`: `effects.dock`.
- Bar defaults: `auto`, opacity `0.42` dark / `0.50` light (existing palette values), border `1`.
  `style.glass=false` with no `effects` maps to `opaque`; otherwise `auto`.
- Popups default to `auto` and follow the bar's palette/tint rules.
- Dock defaults: existing `style.glass=false`, `style.blur=false` maps to `opaque`. Legacy
  `style.blur=true` maps to `compositor`; legacy `style.glass=true` maps to `auto`.
- If an `effects` object is present, it takes precedence over legacy style keys for that surface.
- Invalid values warn once and keep defaults; out-of-range values clamp.

## Profile storage

File: `~/.config/omynix/apps/omn-settings/effect-profiles.jsonc`
(override: `OMN_SETTINGS_PROFILES`, matching the existing env-override pattern).

```jsonc
{
  "version": 1,
  "active": "Night",          // null when no profile is active
  "base": {                   // present only while a profile is active
    "bar": { "mode": "auto", "opacity": 0.42, "radius": 0, "border": 1, "blur_sigma": 18, "frost": 0.55 },
    "popups": { "mode": "auto", "opacity": 0.42, "radius": 18, "border": 1, "blur_sigma": 18, "frost": 0.55 },
    "dock": { "mode": "opaque", "opacity": 0.52, "radius": 5, "border": 1, "blur_sigma": 18, "frost": 0.55 }
  },
  "profiles": [
    { "name": "Night", "effects": { "bar": {}, "popups": {}, "dock": {} } }
  ]
}
```

### Profile semantics

- Name is trimmed, non-empty, at most 40 Unicode scalar values. Duplicate names are rejected on
  create; the UI offers **Update** on the active/selected profile to overwrite it with current
  values.
- **Save profile**: appends a new named snapshot of the current displayed effect values.
- **Update profile**: replaces the named profile's effect snapshot without touching `base` or
  `active`.
- **Apply**: if `active` is `None`, stores the current active effects in `base`; writes the
  profile's effects into `settings.jsonc` and `dock.jsonc`; sets `active` to that name. Applying a
  second profile while one is active keeps the original `base` and replaces `active`.
- **Unapply**: restores `base` to both component files, clears `active`/`base`. Disabled/no-op
  when no profile is active.
- **Delete**: deletes an inactive profile. Deleting the active profile is rejected with an inline
  error asking to unapply first.
- Manual edits to effect controls while a profile is active are allowed; `active` stays selected
  and `Unapply` still restores the original `base`. The UI shows the active name and an **Update**
  action to save the new values into that profile.
- The profile file is written atomically with pretty JSON and version `1`; parsing accepts JSONC
  comments/trailing commas via `omn_theme::jsonc::normalize`.

## Backend behavior

- **Bar** (layer-shell surface):
  - `auto`: `system_material(SystemMaterial::Glass)` when
    `cx.window_backdrop_supported(WindowBackdrop::Blur)`, else dense tint.
  - `compositor`: request `system_material(SystemMaterial::Glass)` with configured opacity/border.
  - `simulated`: draw a themed internal underlay in the bar band and apply `El::backdrop_blur` +
    tint; no compositor material.
  - `opaque`: dense tint, no material/backdrop.
- **Bar popups** (Wi-Fi, sound, control centre cards): same backend rule per card, using the
  `effects.popups` values for opacity/border/radius/blur sigma, on their existing surfaces.
- **Dock**:
  - `auto`: request `WindowBackdrop::Blur`; if the compositor reports unsupported in the view,
    paint the dense fallback tint.
  - `compositor`: request `WindowBackdrop::Blur` (current `style.blur` path).
  - `simulated`: no compositor backdrop; pill uses an internal themed underlay + `backdrop_blur`
    with `blur_sigma`; dock geometry/layout stays unchanged.
  - `opaque`: no `WindowBackdrop`, dense themed pill.
- `style.glass`/`style.blur` are not deleted by edits; setting effects writes only under `effects`.

## Settings UI

New sidebar page **Effects** between Dock and Lens:

1. **Surfaces**: `Bar`, `Popups`, `Dock` cards with controls for:
   - Mode selector: Auto / Compositor / Simulated / Opaque.
   - Opacity slider.
   - Border width (where applicable).
   - Blur sigma and frost sliders (labelled as simulated/preview only).
   - Read-only capability note: `Compositor blur: available/unavailable` from
     `cx.window_backdrop_supported`.
2. **Profiles** section:
   - Active profile label (`None` or name).
   - Name text field + `Save` (new profile) and `Update` (selected active) buttons.
   - Profile list with `Apply` and `Delete` actions; disabled states explained inline.
   - `Unapply` button when active.
3. Existing Bar/Dock `Glass` switches remain as shortcuts:
   - Off writes `mode: "opaque"`.
   - On restores `auto` (or the last non-opaque mode) for that surface.

All presses update displayed state, bump generation and queue worker jobs; no file work on the UI
thread.

## Worker and watcher

- New `JobKind`/`Job`/`Saved` variants for effect edits and profile actions.
- Effect edits and apply/unapply are two-file transactions: read both files, preflight both edits,
  write atomically, and roll back the first if the second fails.
- Profile file actions are serialized in the same worker; a failed profile write reports its path
  and leaves active config unchanged when applying (or restores both configs if rollback fails).
- Watcher continues to poll `dock.jsonc` and `settings.jsonc`, and also polls the profile file so
  external profile edits refresh the list/active state.
- Existing generation guard ignores stale completions; a failed profile/effect action restores
  only the affected displayed field/selection.

## Tests and verification

- `omn-config`: parse/clamp/warn tests for effects, legacy mapping, profile CRUD, name validation,
  apply/unapply preserving original base across second apply, atomic profile save.
- `omn-bar`: config/handle tests for effects precedence, legacy mapping, mode resolution,
  simulated/opaque/compositor view selection, live reload, existing snapshots byte-identical for
  default states; new preview scenes for simulated/opaque.
- `omn-dock`: config tests for legacy mapping and `effects.dock`; runtime tests for
  `WindowBackdrop` set/clear and live reload; view tests for tint/border/blur paths; existing dock
  snapshots unchanged when defaults are preserved.
- `omn-settings`: `DiskState`/app tests for new fields, worker round-trips preserving comments and
  rollback, profile apply/unapply/delete/update flows, watcher refresh, UI previews for Effects
  page and Profiles section; no `rustfmt` on `crates/omn-settings/src/main.rs`.
- End with `cargo test --workspace`, dock snapshot verifier unchanged, live check under
  `nix develop -c` on niri, and documentation in `README.md` / `AGENTS.md`.
