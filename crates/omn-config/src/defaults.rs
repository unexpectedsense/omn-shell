//! Canonical documented default texts shared by each component's first-run writer and the
//! settings window. They are kept as plain strings so no component type enters this crate.

/// The bar's `settings.jsonc` on a fresh first run.
pub const BAR_SETTINGS: &str = r#"{
  // Popup cards: a 2 pt border when true, the 1 pt one when false.
  "thick_borders": true,
  // "auto" follows the system locale; any code in lang/ selects that catalog.
  "language": "auto",
  // The bar's appearance: "dark" (the default slate) or "light".
  "theme": "dark",
  // The frosted glass treatment. true draws the translucent tint and asks the compositor for
  // behind-window blur when available; false skips the blur material and uses a dense solid
  // tint. Applies live to the bar and its Wi-Fi, sound and control-centre cards.
  "style": {
    "glass": true
  },
  // Portable glass effects. "mode" is auto, compositor, simulated or opaque; colors still come
  // from the theme/palette. opacity is 0.05..=1, radius 0..=64 pt, border 0..=4 pt, blur_sigma
  // 0..=80 pt (simulated mode) and frost 0..=1.
  "effects": {
    "bar": {
      "mode": "auto",
      "opacity": 0.42,
      "radius": 0,
      "border": 1,
      "blur_sigma": 18,
      "frost": 0.55
    },
    "popups": {
      "mode": "auto",
      "opacity": 0.42,
      "radius": 6,
      "border": 1,
      "blur_sigma": 18,
      "frost": 0.55
    }
  },
  // Bluetooth file transfers. `downloads_dir` is an absolute path or `~/...`; completed
  // files are moved there and the folder is created when missing.
  "bluetooth": {
    "downloads_dir": "~/Downloads/bluetooth",
    // Program that opens a completed transfer's folder. May include arguments.
    "opener": "nautilus"
  },
  // Which displays draw the bar. "all" draws every display; "selected" draws only the listed
  // connector names (Display.name, e.g. "DP-1"). A newly connected display needs a restart.
  "monitors": {
    "mode": "all",
    "selected": []
  }
}
"#;

/// The dock's `dock.jsonc` on a fresh first run. Kept in sync with `Config::default().render()`
/// by a test in `omn-dock`.
pub const DOCK: &str = r#"{
  // The row's magnification. The icon size is in logical points; the row clamps it to
  // 16..=96 and warns. The curve's factors (a 2.2 peak, the shared 1.12 growth and a 0.12
  // rise) are built in until a later step exposes them.
  "magnify": {
    // The square each item occupies at rest.
    "icon_size": 24,

    // "full" spreads the row and widens the pill; "in-place" keeps every item on its rest
    // slot and only scales it.
    "mode": "full",

    // "center" keeps the magnified row centred on the display; "pointer" keeps the rest
    // point under the pointer. Read at start-up: it sizes the surface and decides whether
    // the overlay registers a poll, so a change needs a restart.
    "anchor": "center"
  },

  // Which displays draw the dock. "all" draws every display; "selected" draws only the listed
  // connector names (Display.name, e.g. "DP-1"). A newly connected display needs a restart.
  "monitors": {
    "mode": "all",
    "selected": []
  },

  // The apps in the dock, left to right. Each entry is a `.desktop` id, for example
  // { "id": "org.example.App" }; the optional "cmd" is the command to launch, which a press
  // that pins an app writes here. The dock hides only with no pins and no open window, and at
  // most 60 entries are kept.
  "pinnedApps": [],

  // Per-app icon overrides: an app's `.desktop` id (or its StartupWMClass) mapped to an
  // icon-theme name. It is used only when the icon theme has that icon.
  "specialIcon": {},

  // One 3 pt dot under each entry that has a window.
  "dots": {
    "show": true
  },

  // The name label above the hovered icon. On, the surface reserves 36 pt above the pill.
  "tooltip": {
    "enabled": true
  },

  // Milliseconds. The entry is fixed at 150 ms; these three run the exit.
  "timing": {
    // Grace after the pointer leaves before the row starts back (0..=1000).
    "exit_delay": 120,

    // The row's return to rest (20..=2000).
    "out": 150,

    // The shared 1.12 growth's return to rest (20..=2000).
    "base_out": 200
  },

  // Hide the dock after the pointer leaves it and reveal it when the pointer enters the bottom
  // strip. Manual `omn-dock hide` is separate and only `show`/`toggle` undoes it.
  "autoHide": {
    "enabled": false,
    "delay": 500
  },

  // The pill. "glass" paints the white 18 % fill and its white hairline; "blur" also asks
  // the compositor for a blurred backdrop, which needs a layer rule, and implies "glass".
  "style": {
    "glass": false,
    "blur": false
  },

  // Portable glass effects. "mode" is auto, compositor, simulated or opaque; colors still come
  // from the dock theme. opacity is 0.05..=1, radius 0..=64 pt, border 0..=4 pt, blur_sigma
  // 0..=80 pt (simulated mode) and frost 0..=1.
  "effects": {
    "dock": {
      "mode": "opaque",
      "opacity": 0.86,
      "radius": 5,
      "border": 1,
      "blur_sigma": 18,
      "frost": 0.55
    }
  },

  // The dock's colours: "dark" (the default slate) or "light".
  "theme": "dark",

  // The vertical rule between pinned apps and unpinned running apps. When no unpinned app is
  // running, this optional text sits to the right of the settings icon. Empty text (the default)
  // hides the message and keeps only the rule and icon.
  "separator": {
    "label": ""
  },

  // The internal 60 fps measurement pass, not a user setting. Read at start-up; leave it
  // false so the resting dock draws nothing.
  "sweep": false
}
"#;
