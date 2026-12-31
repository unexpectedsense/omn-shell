//! The Bluetooth card's scrollable device list.

use rune::tok::{self, type_};
use rune::{Color, Cursor, El, Family, Key, ScrollSpec, TextStyle, col, el, row, text};

use crate::i18n::{self, Msg};
use crate::modules::bluetooth::icons::{self, Glyph};
use crate::modules::bluetooth::panel::{self, Dialog, State};
use crate::modules::bluetooth::service::model::{Device, visible_devices};
use crate::modules::bluetooth::view::transfers;
use crate::theme::palette;

const NAME: TextStyle = TextStyle::new(11.0, 500.0).family(Family::Named("Inter"));
const META: TextStyle = TextStyle::new(9.0, 400.0).family(Family::Named("Inter"));
const CHIP: TextStyle = TextStyle::new(8.5, 500.0).family(Family::Named("Inter"));
const TOGGLE: TextStyle = TextStyle::new(10.5, 400.0).family(Family::Named("Inter"));

const ROW_H: f32 = 36.0;
const TOGGLE_H: f32 = 28.0;
const ROW_GAP: f32 = 1.0;
const BODY_GAP: f32 = super::CARD_GAP;

/// The tallest the device list may grow before it scrolls: the card's cap minus its
/// padding, border, title, optional error banner, adapter selector/pills block,
/// divider, unnamed toggle and every gap they introduce.
pub fn list_max_height(state: &State) -> f32 {
    let has_toggle = state
        .data
        .devices
        .iter()
        .any(Device::is_unnamed_discovered);
    let has_error = state.data.error.is_some();
    let border = super::border_width(state);
    // Title, optional error banner, adapter block, divider and the list body itself.
    let children = 4 + usize::from(has_error);
    let gaps = (children - 1) as f32 * super::CARD_GAP;
    let chrome = 2.0 * (super::CARD_PAD + border)
        + super::TITLE_H
        + if has_error {
            super::header::ERROR_BANNER_H
        } else {
            0.0
        }
        + super::header::SECTION_H
        + super::DIVIDER_H
        + gaps
        + if has_toggle { BODY_GAP + TOGGLE_H } else { 0.0 };
    let transfer_extra = if state.data.transfers.is_empty() {
        0.0
    } else {
        transfers::height(state) + BODY_GAP
    };
    (state.max_height - chrome - transfer_extra).max(48.0)
}

/// The list body plus the unnamed-devices toggle when there is something to reveal.
pub(super) fn view(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let visible = visible_devices(&state.data.devices, state.show_unnamed);
    let unnamed = state
        .data
        .devices
        .iter()
        .filter(|device| device.is_unnamed_discovered())
        .count() as u32;

    let mut body = col().w_full().gap(BODY_GAP).shrink().min_h(0.0);
    if let Some(section) = transfers::view(state, colors, t) {
        body = body.child(section);
    }
    let mut list = col()
        .key("bluetooth-devices")
        .w_full()
        .gap(ROW_GAP)
        .shrink()
        .min_h(0.0)
        .max_h(list_max_height(state))
        .on_layout(|state: &mut State, rect| state.record_list_bottom(rect[1] + rect[3]))
        .scroll(ScrollSpec::default());
    if visible.is_empty() {
        list = list.child(
            text(i18n::t(Msg::BluetoothNoDevices))
                .key("bluetooth-empty")
                .font(type_::LABEL)
                .color(colors.variant)
                .px(6.0)
                .py(6.0)
                .single_line()
                .truncate(),
        );
    } else {
        for device in &visible {
            list = list.child(device_row(state, device, colors, t));
        }
    }
    body = body.child(list);

    if unnamed > 0 {
        let label = i18n::t(Msg::BluetoothShowUnnamed { count: unnamed });
        let expanded = state.show_unnamed;
        body = body.child(
            row()
                .key("bluetooth-unnamed")
                .w_full()
                .h(TOGGLE_H)
                .px(6.0)
                .gap(6.0)
                .items_center()
                .radius(8.0)
                .hover(t.hover)
                .hit()
                .cursor(Cursor::Pointer)
                .role("switch")
                .checked(expanded)
                .label(label.clone())
                .focusable(true)
                .press_on_return()
                .on_press(|state: &mut State| {
                    let next = !state.show_unnamed;
                    panel::show_unnamed(state, next);
                })
                .on_layout(|state: &mut State, rect| {
                    state.record_toggle_bottom(rect[1] + rect[3])
                })
                .child(icons::view(
                    if expanded {
                        Glyph::ChevronDown
                    } else {
                        Glyph::ChevronRight
                    },
                    icons::SMALL_SLOT,
                    colors.variant,
                ))
                .child(
                    text(label)
                        .font(TOGGLE)
                        .color(colors.variant)
                        .single_line()
                        .truncate(),
                ),
        );
    }
    let menu_space = super::menu::menu_space(state);
    if menu_space > 0.0 {
        // Anchored popups do not contribute to layout; reserve exactly the room the
        // menu overflows past the card so FitHeight expands just enough to hold it.
        body = body.child(
            el()
                .key("bluetooth-menu-space")
                .w_full()
                .h(menu_space)
                .on_layout(|state: &mut State, rect| state.record_menu_space(rect[3])),
        );
    }
    body
}

fn device_row(
    state: &State,
    device: &Device,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let active = device.connected || device.connecting || device.pairing;
    let ink = if active {
        colors.base
    } else {
        colors.variant
    };
    let selected = state.selected.as_deref() == Some(device.id.as_str());
    let menu_open = state.menu.as_deref() == Some(device.id.as_str());
    let fill = if menu_open {
        colors.accent.alpha(0.16)
    } else if selected {
        colors.accent.alpha(0.09)
    } else {
        Color::TRANSPARENT
    };
    let mut statuses = row().gap(4.0).items_center().shrink();
    if device.connected {
        statuses = statuses.child(status_chip(i18n::t(Msg::BluetoothConnected), colors));
    }
    if device.connecting {
        statuses = statuses.child(status_chip(i18n::t(Msg::BluetoothConnecting), colors));
    }
    if device.pairing {
        statuses = statuses.child(status_chip(i18n::t(Msg::BluetoothPairing), colors));
    }
    if device.paired {
        statuses = statuses.child(status_chip(i18n::t(Msg::BluetoothPaired), colors));
    }
    if device.trusted {
        statuses = statuses.child(status_chip(i18n::t(Msg::BluetoothTrusted), colors));
    }
    let meta = row()
        .w_full()
        .gap(4.0)
        .items_center()
        .shrink()
        .min_h(0.0)
        .child(statuses)
        .child(
            text(format!("{} · {}", super::kind_label(device.kind), device.address))
                .font(META)
                .color(colors.variant.alpha(0.8))
                .grow(1.0)
                .single_line()
                .truncate(),
        );

    let mut name_row = row()
        .w_full()
        .gap(6.0)
        .items_center()
        .child(
            text(device.display_name().to_owned())
                .font(NAME)
                .color(ink)
                .grow(1.0)
                .single_line()
                .truncate(),
        );
    if let Some(level) = device.battery {
        name_row = name_row
            .child(icons::battery_view(level, icons::SMALL_SLOT, ink))
            .child(
                text(format!("{level}%"))
                    .font(META)
                    .color(ink)
                    .single_line(),
            );
    }

    let press_id = device.id.clone();
    let menu_id = device.id.clone();
    let focus_id = device.id.clone();
    let key_id = device.id.clone();
    let layout_id = device.id.clone();
    row()
        .key(format!("device-{}", device.id))
        .w_full()
        .min_h(ROW_H)
        .px(4.0)
        .py(4.0)
        .gap(8.0)
        .items_center()
        .radius(8.0)
        .fill(fill)
        .hover(t.hover)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(device.display_name().to_owned())
        .focusable(true)
        .on_focus_change(move |state: &mut State, focused, _| {
            if focused
                && panel::device(state, &focus_id).is_some()
                && state.dialog == Dialog::None
            {
                state.selected = Some(focus_id.clone());
            }
        })
        .on_press(move |state: &mut State| panel::select_device(state, &press_id))
        .on_layout(move |state: &mut State, rect| {
            state.record_device_rect(layout_id.clone(), rect)
        })
        .on_key(move |state: &mut State, event: &rune::KeyEvent, tx: &mut rune::Tx| {
            if event.key == Key::Enter {
                panel::open_menu(state, &key_id);
                panel::focus_menu_highlight(state, tx);
                true
            } else {
                false
            }
        })
        .on_secondary_press(move |state: &mut State, _point, _tx| {
            panel::toggle_menu(state, &menu_id);
        })
        .child(icons::view(
            icons::device_glyph(device.kind),
            icons::DEVICE_SLOT,
            ink,
        ))
        .child(
            col()
                .grow(1.0)
                .gap(2.0)
                .shrink()
                .min_w(0.0)
                .child(name_row)
                .child(meta),
        )
}

fn status_chip(label: String, colors: &palette::Colors) -> El {
    row()
        .h(16.0)
        .px(5.0)
        .items_center()
        .radius(8.0)
        .fill(colors.accent.alpha(0.16))
        .child(text(label).font(CHIP).color(colors.accent).single_line())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::bluetooth::provider::{self, PanelData};
    use crate::modules::bluetooth::service::model::{Adapter, DeviceKind};
    use crate::theme::{palette, settings};

    fn loaded_state(devices: Vec<Device>, error: Option<&str>) -> State {
        let adapter = Adapter {
            id: "/org/bluez/hci0".to_owned(),
            name: "host".to_owned(),
            alias: "Host".to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered: true,
            discovering: false,
            discoverable: false,
            pairable: false,
        };
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            provider::Commands::detached(),
        );
        state.data = PanelData {
            available: true,
            adapters: vec![adapter],
            selected_adapter: Some("/org/bluez/hci0".to_owned()),
            devices,
            error: error.map(str::to_owned),
            ..PanelData::default()
        };
        state
    }

    fn device(id: &str) -> Device {
        Device {
            id: id.to_owned(),
            adapter_id: "/org/bluez/hci0".to_owned(),
            name: Some(id.to_owned()),
            alias: None,
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Headphones,
            connected: false,
            paired: false,
            bonded: false,
            trusted: false,
            blocked: false,
            legacy_pairing: false,
            rssi: None,
            battery: None,
            uuids: Vec::new(),
            connecting: false,
            pairing: false,
        }
    }

    #[test]
    fn list_max_height_counts_the_real_selector_block_and_error_banner() {
        let state = loaded_state(vec![device("a")], None);
        let border = super::super::border_width(&state);
        let base_chrome = 2.0 * (super::super::CARD_PAD + border)
            + super::super::TITLE_H
            + super::super::header::SECTION_H
            + super::super::DIVIDER_H
            + 3.0 * super::super::CARD_GAP;
        let expected_without = state.max_height - base_chrome;
        assert!(
            (list_max_height(&state) - expected_without).abs() < 0.01,
            "without banner: got {}, want {expected_without}",
            list_max_height(&state)
        );

        let with_error = loaded_state(vec![device("a")], Some("boom"));
        // One extra child adds its own height and one more card gap.
        let expected_with = expected_without
            - super::super::CARD_GAP
            - super::super::header::ERROR_BANNER_H;
        assert!(
            (list_max_height(&with_error) - expected_with).abs() < 0.01,
            "with banner: got {}, want {expected_with}",
            list_max_height(&with_error)
        );
        assert_eq!(super::super::header::SECTION_H, 48.0);
        assert_eq!(super::super::header::ERROR_BANNER_H, 28.0);
    }
}
