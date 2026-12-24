//! Headless scenes for the settings window: fixed display lists and states, so a snapshot never
//! depends on the machine or the user's files.

use omn_config::lang::{CatalogMeta, catalogs};
use omn_config::Monitors;

use crate::app::{App, DisplayInfo, Page};

fn catalog_list() -> Vec<CatalogMeta> {
    let mut warnings = Vec::new();
    catalogs(None, &mut warnings)
}

fn sample_displays() -> Vec<DisplayInfo> {
    vec![
        DisplayInfo {
            name: Some("DP-1".to_owned()),
            primary: true,
            width: 2560,
            height: 1440,
            scale: 1.0,
        },
        DisplayInfo {
            name: Some("HDMI-A-1".to_owned()),
            primary: false,
            width: 1920,
            height: 1080,
            scale: 1.5,
        },
    ]
}

/// The default preview state: the Dock page with both sample displays present.
pub(crate) fn preview_init() -> App {
    App::from_parts(
        sample_displays(),
        Monitors::default(),
        true,
        "auto".to_owned(),
        catalog_list(),
    )
}

fn scene_dock_light(s: &mut App) {
    s.light_theme = true;
}

fn scene_dock_glass(s: &mut App) {
    s.glass = true;
}

fn scene_dock_light_glass(s: &mut App) {
    s.light_theme = true;
    s.glass = true;
}

fn scene_dock_selected(s: &mut App) {
    s.monitors.mode = omn_config::Mode::Selected;
    s.monitors.selected = vec!["DP-1".to_owned(), "DP-9".to_owned()];
}

fn scene_dock_empty(s: &mut App) {
    s.displays.clear();
    s.monitors.mode = omn_config::Mode::Selected;
    s.monitors.selected.clear();
}

fn scene_dock_none_connected(s: &mut App) {
    s.monitors.mode = omn_config::Mode::Selected;
    s.monitors.selected = vec!["DP-9".to_owned()];
}

fn scene_dock_unnamed(s: &mut App) {
    s.displays.push(DisplayInfo {
        name: None,
        primary: false,
        width: 1280,
        height: 720,
        scale: 1.0,
    });
    s.monitors.mode = omn_config::Mode::Selected;
}

fn scene_bar(s: &mut App) {
    s.page = Page::Bar;
    s.thick_borders = false;
    s.language = "es".to_owned();
}

fn scene_bar_light(s: &mut App) {
    scene_bar(s);
    s.bar_light_theme = true;
}

fn scene_bar_solid(s: &mut App) {
    scene_bar(s);
    s.bar_glass = false;
}

fn scene_bar_light_solid(s: &mut App) {
    scene_bar(s);
    s.bar_light_theme = true;
    s.bar_glass = false;
}

fn scene_bar_unavailable(s: &mut App) {
    s.page = Page::Bar;
    s.language = "fr".to_owned();
}

fn scene_bar_open(s: &mut App) {
    s.page = Page::Bar;
    s.language = "es".to_owned();
    s.language_open = true;
}

fn scene_dock_error(s: &mut App) {
    s.error = Some(
        "Could not save /home/you/.config/omynix/apps/omn-dock/dock.jsonc: malformed JSONC"
            .to_owned(),
    );
}

#[allow(clippy::type_complexity)]
pub(crate) const SCENES: &[(&str, fn(&mut App))] = &[
    ("settings-dock", |_| {}),
    ("settings-dock-light", scene_dock_light),
    ("settings-dock-glass", scene_dock_glass),
    ("settings-dock-light-glass", scene_dock_light_glass),
    ("settings-dock-selected", scene_dock_selected),
    ("settings-dock-empty", scene_dock_empty),
    ("settings-dock-none-connected", scene_dock_none_connected),
    ("settings-dock-unnamed", scene_dock_unnamed),
    ("settings-dock-error", scene_dock_error),
    ("settings-bar", scene_bar),
    ("settings-bar-light", scene_bar_light),
    ("settings-bar-solid", scene_bar_solid),
    ("settings-bar-light-solid", scene_bar_light_solid),
    ("settings-bar-unavailable", scene_bar_unavailable),
    ("settings-bar-open", scene_bar_open),
];
