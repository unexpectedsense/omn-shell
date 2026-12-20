//! Canonical documented default texts shared by each component's first-run writer and the
//! settings window. They are kept as plain strings so no component type enters this crate.

/// The bar's `settings.jsonc` on a fresh first run.
pub const BAR_SETTINGS: &str = "{\n  // Popup cards: a 2 pt border when true, the 1 pt one when false.\n  \"thick_borders\": true,\n  // \"auto\" follows the system locale; any code in lang/ selects that catalog.\n  \"language\": \"auto\",\n  // Which displays draw the bar. \"all\" draws every display; \"selected\" draws only the listed\n  // connector names (Display.name, e.g. \"DP-1\"). A newly connected display needs a restart.\n  \"monitors\": {\n    \"mode\": \"all\",\n    \"selected\": []\n  }\n}\n";

/// The dock's `dock.jsonc` on a fresh first run. Kept in sync with `Config::default().render()`
/// by a test in `omn-dock`.
pub const DOCK: &str = "";
