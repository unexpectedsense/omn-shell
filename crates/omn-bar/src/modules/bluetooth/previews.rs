//! The Bluetooth panel's headless preview: its snapshot window and scenes.

use rune::{Cx, El, col};

use crate::modules::bluetooth::service::agent::{AgentPrompt, AgentPromptKind};
use crate::modules::bluetooth::service::model::{Adapter, Device, DeviceKind};
use crate::theme::palette;
use crate::theme::settings;

use super::panel::{self, Dialog, State};
use super::provider::{self, PanelData};

fn adapter() -> Adapter {
    Adapter {
        id: "/org/bluez/hci0".to_owned(),
        name: "host".to_owned(),
        alias: "My Adapter".to_owned(),
        address: "AA:BB:CC:DD:EE:FF".to_owned(),
        powered: true,
        discovering: true,
        discoverable: true,
        pairable: true,
    }
}

fn device(
    id: &str,
    name: &str,
    kind: DeviceKind,
    paired: bool,
    connected: bool,
    battery: Option<u8>,
) -> Device {
    Device {
        id: id.to_owned(),
        adapter_id: "/org/bluez/hci0".to_owned(),
        name: Some(name.to_owned()),
        alias: None,
        address: "11:22:33:44:55:66".to_owned(),
        kind,
        connected,
        paired,
        bonded: paired,
        trusted: false,
        blocked: false,
        legacy_pairing: false,
        rssi: Some(-52),
        battery,
        uuids: vec!["0000110b-0000-1000-8000-00805f9b34fb".to_owned()],
        connecting: false,
        pairing: false,
    }
}

fn demo_devices() -> Vec<Device> {
    let mut headphones = device(
        "alpha",
        "Studio Headphones",
        DeviceKind::Headphones,
        true,
        true,
        Some(85),
    );
    headphones.trusted = true;
    let mut connecting = device("charlie", "Living Room Speaker", DeviceKind::Speakers, false, false, None);
    connecting.connecting = true;
    let mut pairing = device("echo", "Neo Keyboard", DeviceKind::Keyboard, false, false, None);
    pairing.pairing = true;
    vec![
        headphones,
        device("beta", "Pixel 9", DeviceKind::Phone, true, false, Some(62)),
        connecting,
        pairing,
        device("dock", "USB-C Dock", DeviceKind::Network, false, false, None),
    ]
}

/// The panel state every Bluetooth preview scene starts from.
pub(crate) fn panel_init() -> State {
    let mut state = State::for_display(
        palette::Palette::default(),
        settings::Borders::detached_compositor(true),
        provider::Commands::detached(),
    );
    state.open = true;
    state.max_height = panel::MAX_H;
    state.data = PanelData {
        available: true,
        adapters: vec![adapter()],
        selected_adapter: Some("/org/bluez/hci0".to_owned()),
        devices: demo_devices(),
        ..PanelData::default()
    };
    state
}

fn scene_main(_state: &mut State) {}

fn scene_header(state: &mut State) {
    state.adapter_open = true;
    state.data.error = Some("org.bluez.Error.Failed: not available".to_owned());
}

fn scene_menu(state: &mut State) {
    state.selected = Some("alpha".to_owned());
    state.menu = Some("alpha".to_owned());
    state.menu_highlight = 0;
}

fn scene_info(state: &mut State) {
    state.selected = Some("alpha".to_owned());
    state.dialog = Dialog::Info("alpha".to_owned());
}

fn scene_remove(state: &mut State) {
    state.selected = Some("beta".to_owned());
    state.dialog = Dialog::Remove("beta".to_owned());
}

fn scene_pair(state: &mut State) {
    state.selected = Some("beta".to_owned());
    state.data.prompt = Some(AgentPrompt {
        id: 1,
        device: "beta".to_owned(),
        kind: AgentPromptKind::RequestPinCode,
    });
    state.pin.text = "4821".to_owned();
}

fn scene_passkey(state: &mut State) {
    state.selected = Some("beta".to_owned());
    state.data.prompt = Some(AgentPrompt {
        id: 2,
        device: "beta".to_owned(),
        kind: AgentPromptKind::DisplayPasskey {
            passkey: 123456,
            entered: 2,
        },
    });
}

/// The panel's headless scenes; `--window omn-bar-bluetooth --scene bluetooth-*`.
pub(crate) const BLUETOOTH_SCENES: &[(&str, fn(&mut State))] = &[
    ("bluetooth-main", scene_main),
    ("bluetooth-header", scene_header),
    ("bluetooth-menu", scene_menu),
    ("bluetooth-info", scene_info),
    ("bluetooth-remove", scene_remove),
    ("bluetooth-pair", scene_pair),
    ("bluetooth-passkey", scene_passkey),
];

/// The Bluetooth preview window: the panel over the bar's ground, like the sound card.
pub(crate) fn panel_preview(state: &State, cx: &mut Cx<State>) -> El {
    let dark = state.borders.dark();
    let bg = if dark { "#0b1620" } else { "#f2f2f4" };
    col()
        .w_full()
        .h_full()
        .items_center()
        .justify_center()
        .padding(16.0)
        .fill(rune::color::hex(bg).expect("a six-digit colour literal"))
        .child(panel::view(state, cx))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn find<'a>(name: &'a str) -> &'static fn(&mut State) {
        BLUETOOTH_SCENES
            .iter()
            .find(|(scene_name, _)| *scene_name == name)
            .map(|(_, scene)| scene)
            .unwrap_or_else(|| panic!("the {name} scene exists"))
    }

    #[test]
    fn preview_scenes_render_their_expected_keys() {
        let expectations = [
            ("bluetooth-main", "device-alpha"),
            ("bluetooth-header", "bluetooth-adapters"),
            ("bluetooth-menu", "bluetooth-menu"),
            ("bluetooth-info", "bluetooth-dialog"),
            ("bluetooth-remove", "bluetooth-dialog"),
            ("bluetooth-pair", "bluetooth-pin-input"),
            ("bluetooth-passkey", "bluetooth-prompt-code"),
        ];
        for (name, key) in expectations {
            let mut state = panel_init();
            find(name)(&mut state);
            let mut rt = Runtime::new(
                state,
                panel_preview,
                (320.0, 540.0),
                Env::new(true, 1.0),
            );
            rt.frame(0.0);
            assert!(rt.presented("bluetooth-card").is_some(), "{name}");
            assert!(rt.presented(key).is_some(), "{name} is missing {key}");
        }
    }

    #[test]
    fn the_menu_preview_expands_the_card_around_the_menu() {
        let mut state = panel_init();
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        let mut rt = Runtime::new(
            state,
            panel_preview,
            (320.0, 540.0),
            Env::new(true, 1.0),
        );
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let card = rt.presented("bluetooth-card").expect("card").0;
        let menu = rt.presented("bluetooth-menu").expect("menu").0;
        assert!(card[3] <= panel::MAX_H + 0.01, "{card:?}");
        assert!(
            menu[1] + menu[3] <= card[1] + card[3] + 0.01,
            "preview menu stays inside the card: {menu:?} in {card:?}"
        );
    }

    #[test]
    fn the_snapshot_script_captures_every_bluetooth_scene() {
        let script = include_str!("../../../../../scripts/verify-snapshots.sh");
        assert!(
            script.contains("--window omn-bar-bluetooth"),
            "the snapshot script names the Bluetooth preview window"
        );
        let line = script
            .lines()
            .find(|line| line.trim_start().starts_with("for s in bluetooth-"))
            .expect("the script lists Bluetooth scenes literally");
        let listed: Vec<&str> = line
            .trim()
            .strip_prefix("for s in ")
            .expect("for loop prefix")
            .trim_end_matches("; do")
            .split_whitespace()
            .collect();
        for (name, _) in BLUETOOTH_SCENES {
            assert!(
                listed.contains(name),
                "the snapshot script is missing scene {name}: {listed:?}"
            );
        }
        assert_eq!(
            listed,
            BLUETOOTH_SCENES
                .iter()
                .map(|(name, _)| *name)
                .collect::<Vec<_>>(),
            "every scene is captured in order"
        );
        assert!(script.contains(r#"--scene "$s""#));
        assert!(script.contains(r#"--snap "$SNAPSHOTS/$s.png""#));

        let readme = include_str!("../../../../../README.md");
        for (name, _) in BLUETOOTH_SCENES {
            assert!(readme.contains(name), "README snapshot command lacks {name}");
        }
    }
}
