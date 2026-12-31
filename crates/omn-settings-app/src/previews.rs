//! Headless scenes for the settings window: fixed display lists and states, so a snapshot never
//! depends on the machine or the user's files.

use omn_config::lang::{CatalogMeta, catalogs};
use omn_config::{BluetoothSettings, EffectMode, Effects, Monitors, ProfileStore};
use rune::TextEdit;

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

fn reset_bluetooth_scene(s: &mut App) {
    s.page = Page::Bluetooth;
    let defaults = BluetoothSettings::default();
    s.bluetooth_downloads = TextEdit::new(&defaults.downloads_dir);
    s.bluetooth_opener = TextEdit::new(&defaults.opener);
    s.bluetooth_downloads_dirty = false;
    s.bluetooth_opener_dirty = false;
    s.saved_bluetooth = defaults;
    s.error = None;
}

fn scene_bluetooth(s: &mut App) {
    reset_bluetooth_scene(s);
}

fn scene_bluetooth_custom(s: &mut App) {
    reset_bluetooth_scene(s);
    let custom = BluetoothSettings {
        downloads_dir: "/home/you/Downloads/bluetooth".to_owned(),
        opener: "nautilus --new-window".to_owned(),
    };
    s.bluetooth_downloads = TextEdit::new(&custom.downloads_dir);
    s.bluetooth_opener = TextEdit::new(&custom.opener);
    s.saved_bluetooth = custom;
}

fn reset_effects_scene(s: &mut App) {
    s.page = Page::Effects;
    s.effects = Effects::default();
    s.saved_effects = Effects::default();
    s.bar_glass = true;
    s.glass = false;
    s.profiles = ProfileStore::default();
    s.saved_profiles = ProfileStore::default();
    s.profile_name = TextEdit::default();
    s.error = None;
}

fn scene_effects_default(s: &mut App) {
    reset_effects_scene(s);
}

fn scene_effects_simulated(s: &mut App) {
    reset_effects_scene(s);
    let mut simulated = Effects::default();
    simulated.bar.mode = EffectMode::Simulated;
    simulated.bar.opacity = 0.58;
    simulated.popups.mode = EffectMode::Simulated;
    simulated.popups.opacity = 0.64;
    simulated.dock.mode = EffectMode::Simulated;
    simulated.dock.opacity = 0.72;
    s.effects = simulated;
    s.saved_effects = simulated;
    s.bar_glass = true;
    s.glass = true;
}

fn scene_effects_profiles(s: &mut App) {
    reset_effects_scene(s);
    let base = Effects::default();
    let mut night = base;
    night.bar.mode = EffectMode::Simulated;
    night.bar.opacity = 0.58;
    night.popups.mode = EffectMode::Simulated;
    night.popups.opacity = 0.64;
    night.dock.mode = EffectMode::Compositor;
    night.dock.opacity = 0.78;
    let mut day = base;
    day.bar.mode = EffectMode::Auto;
    day.bar.opacity = 0.5;
    day.dock.mode = EffectMode::Opaque;
    let mut store = ProfileStore::default();
    store.add_profile("Night", night).expect("preview profile");
    store.add_profile("Day", day).expect("preview profile");
    store.active = Some("Night".to_owned());
    store.base = Some(base);
    s.profiles = store.clone();
    s.saved_profiles = store;
    s.effects = night;
    s.saved_effects = night;
    s.bar_glass = true;
    s.glass = true;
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
    ("settings-bluetooth", scene_bluetooth),
    ("settings-bluetooth-custom", scene_bluetooth_custom),
    ("effects-default", scene_effects_default),
    ("effects-simulated", scene_effects_simulated),
    ("effects-profiles", scene_effects_profiles),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effects_scenes_are_registered_and_open_the_effects_page() {
        for name in ["effects-default", "effects-simulated", "effects-profiles"] {
            let scene = SCENES
                .iter()
                .find(|(scene_name, _)| *scene_name == name)
                .unwrap_or_else(|| panic!("{name} scene is registered"));
            let mut state = preview_init();
            (scene.1)(&mut state);
            assert_eq!(state.page, Page::Effects, "{name}");
        }
        let mut state = preview_init();
        scene_effects_profiles(&mut state);
        assert_eq!(state.profiles.active.as_deref(), Some("Night"));
        assert!(state.profiles.profile("Day").is_some());
    }

    #[test]
    fn bluetooth_scenes_are_registered_and_open_the_bluetooth_page() {
        for name in ["settings-bluetooth", "settings-bluetooth-custom"] {
            let scene = SCENES
                .iter()
                .find(|(scene_name, _)| *scene_name == name)
                .unwrap_or_else(|| panic!("{name} scene is registered"));
            let mut state = preview_init();
            (scene.1)(&mut state);
            assert_eq!(state.page, Page::Bluetooth, "{name}");
        }
        let mut state = preview_init();
        scene_bluetooth(&mut state);
        assert_eq!(state.bluetooth_downloads.text, "~/Downloads/bluetooth");
        assert_eq!(state.bluetooth_opener.text, "nautilus");
        assert_eq!(state.saved_bluetooth, BluetoothSettings::default());
        assert!(state.error.is_none());
        scene_bluetooth_custom(&mut state);
        assert_eq!(state.bluetooth_downloads.text, "/home/you/Downloads/bluetooth");
        assert_eq!(state.bluetooth_opener.text, "nautilus --new-window");
        assert_eq!(state.saved_bluetooth.downloads_dir, "/home/you/Downloads/bluetooth");
        assert_eq!(state.saved_bluetooth.opener, "nautilus --new-window");
    }
}
