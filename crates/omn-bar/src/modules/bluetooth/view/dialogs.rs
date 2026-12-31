//! Bounded glass dialogs inside the Bluetooth card: device information, remove
//! confirmation and the BlueZ pairing prompts. A dialog replaces the card's body
//! (same glass fill, border and radius) instead of drawing an opaque scrim over it;
//! its header stays fixed and its body scrolls inside the panel's height cap.

use rune::tok;
use rune::{
    Cursor, El, Family, ScrollSpec, TextStyle, Transition, Tx, col, row, text, text_input,
};

use crate::i18n::{self, Msg};
use crate::modules::bluetooth::icons::{self, Glyph};
use crate::modules::bluetooth::panel::{self, Dialog, State};
use crate::modules::bluetooth::service::agent::AgentPromptKind;
use crate::modules::bluetooth::service::model::Device;
use crate::theme::palette;

const TITLE: TextStyle = TextStyle::new(12.0, 700.0).family(Family::Named("Inter"));
const LABEL: TextStyle = TextStyle::new(9.5, 500.0).family(Family::Named("Inter"));
const VALUE: TextStyle = TextStyle::new(10.0, 400.0).family(Family::Named("Inter"));
const MESSAGE: TextStyle = TextStyle::new(10.5, 400.0).family(Family::Named("Inter"));
const BUTTON: TextStyle = TextStyle::new(10.5, 500.0).family(Family::Named("Inter"));
const CODE: TextStyle = TextStyle::new(18.0, 700.0)
    .family(Family::Named("Inter"))
    .features("'tnum' 1");

const HEADER_H: f32 = 24.0;
const FOOTER_H: f32 = 24.0;
const GAP: f32 = 7.0;

/// The bounded dialog body for the active prompt or local dialog, if one is open.
pub(super) fn view(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    match panel::active_dialog(state) {
        Dialog::None => None,
        Dialog::Transfer(_) => transfer_prompt(state, colors, t),
        Dialog::Info(id) => info(state, &id, colors, t),
        Dialog::Remove(id) => remove_confirm(state, &id, colors, t),
        Dialog::Prompt(_) => prompt(state, colors, t),
    }
}

/// The height available to the dialog inside the outer card's padding and border.
fn content_max_h(state: &State) -> f32 {
    let border = super::border_width(state);
    (state.max_height - 2.0 * (super::CARD_PAD + border) - 2.0).max(120.0)
}

/// The body's max height after the fixed header and optional footer.
fn body_max_h(state: &State, has_footer: bool) -> f32 {
    let footer = if has_footer { FOOTER_H + GAP } else { 0.0 };
    (content_max_h(state) - HEADER_H - GAP - footer).max(60.0)
}

fn shell(
    state: &State,
    title: String,
    close_action: fn(&mut State),
    dismiss: fn(&mut State),
    body: El,
    footer: Option<El>,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let mut card = col()
        .key("bluetooth-dialog")
        .role("dialog")
        .label(title.clone())
        .w_full()
        .max_h(content_max_h(state))
        .gap(GAP)
        .transition(Transition::none())
        .modal_tx(true, move |state: &mut State, tx: &mut Tx| {
            dismiss(state);
            panel::focus_panel(state, tx);
        })
        .child(header(title, close_action, colors, t))
        .child(body);
    if let Some(footer) = footer {
        card = card.child(footer);
    }
    card
}

fn header(
    title: String,
    close_action: fn(&mut State),
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    row()
        .key("bluetooth-dialog-header")
        .w_full()
        .h(HEADER_H)
        .gap(6.0)
        .items_center()
        .child(
            text(title)
                .font(TITLE)
                .color(colors.heading)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(
            row()
                .key("bluetooth-dialog-close")
                .size(20.0, 20.0)
                .items_center()
                .justify_center()
                .radius(5.0)
                .hover(t.hover)
                .hit()
                .cursor(Cursor::Pointer)
                .role("button")
                .label(i18n::t(Msg::BluetoothClose))
                .focusable(true)
                .press_on_return()
                .on_press_tx(move |state: &mut State, tx: &mut Tx| {
                    close_action(state);
                    panel::focus_panel(state, tx);
                })
                .child(icons::view(
                    Glyph::Close,
                    icons::SMALL_SLOT,
                    colors.variant,
                )),
        )
}

fn body(state: &State, has_footer: bool, children: Vec<El>) -> El {
    let mut body = col()
        .key("bluetooth-dialog-body")
        .w_full()
        .max_h(body_max_h(state, has_footer))
        .min_h(0.0)
        .shrink()
        .gap(7.0)
        .scroll(ScrollSpec::default());
    for child in children {
        body = body.child(child);
    }
    body
}

fn info(
    state: &State,
    id: &str,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    let device = panel::device(state, id)?;
    let title = i18n::t(Msg::BluetoothInfoTitle);
    let rows: Vec<El> = info_rows(state, device)
        .into_iter()
        .enumerate()
        .map(|(index, (label, value))| {
            info_row(
                format!("bluetooth-info-row-{index}"),
                label,
                value,
                colors,
            )
        })
        .collect();
    let body = body(state, false, rows);
    Some(shell(
        state,
        title,
        panel::close_dialog,
        panel::close_dialog,
        body,
        None,
        colors,
        t,
    ))
}

/// The cached fields shown by the info dialog, in display order.
pub fn info_rows(state: &State, device: &Device) -> Vec<(String, String)> {
    let none = i18n::t(Msg::BluetoothNone);
    let yes = i18n::t(Msg::BluetoothYes);
    let no = i18n::t(Msg::BluetoothNo);
    let flag = |on: bool| if on { yes.clone() } else { no.clone() };
    let or_none = |value: Option<&String>| {
        value
            .filter(|text| !text.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| none.clone())
    };
    let adapter = state
        .data
        .adapters
        .iter()
        .find(|adapter| adapter.id == device.adapter_id)
        .map(super::adapter_name)
        .unwrap_or(device.adapter_id.as_str())
        .to_owned();
    let uuids = if device.uuids.is_empty() {
        none.clone()
    } else {
        device.uuids.join("\n")
    };
    vec![
        (i18n::t(Msg::BluetoothName), or_none(device.name.as_ref())),
        (i18n::t(Msg::BluetoothAlias), or_none(device.alias.as_ref())),
        (i18n::t(Msg::BluetoothAddress), device.address.clone()),
        (i18n::t(Msg::BluetoothType), super::kind_label(device.kind)),
        (i18n::t(Msg::BluetoothAdapter), adapter),
        (i18n::t(Msg::BluetoothConnected), flag(device.connected)),
        (i18n::t(Msg::BluetoothPaired), flag(device.paired)),
        (i18n::t(Msg::BluetoothBonded), flag(device.bonded)),
        (i18n::t(Msg::BluetoothTrusted), flag(device.trusted)),
        (i18n::t(Msg::BluetoothBlocked), flag(device.blocked)),
        (
            i18n::t(Msg::BluetoothLegacyPairing),
            flag(device.legacy_pairing),
        ),
        (
            i18n::t(Msg::BluetoothRssi),
            device
                .rssi
                .map(|rssi| format!("{rssi} dBm"))
                .unwrap_or(none.clone()),
        ),
        (
            i18n::t(Msg::BluetoothBattery),
            device
                .battery
                .map(|level| format!("{level}%"))
                .unwrap_or(none),
        ),
        (i18n::t(Msg::BluetoothUuids), uuids),
    ]
}

fn info_row(key: String, label: String, value: String, colors: &palette::Colors) -> El {
    row()
        .key(key)
        .w_full()
        .gap(8.0)
        .items_start()
        .child(
            text(label)
                .font(LABEL)
                .color(colors.variant)
                .w(86.0)
                .single_line(),
        )
        .child(
            text(value)
                .font(VALUE)
                .color(colors.base)
                .grow(1.0)
                .wrap(),
        )
}

fn remove_confirm(
    state: &State,
    id: &str,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    let device = panel::device(state, id)?;
    let title = i18n::t(Msg::BluetoothRemoveTitle);
    let message = text(i18n::t(Msg::BluetoothRemoveConfirm {
        name: device.display_name().to_owned(),
    }))
    .key("bluetooth-remove-message")
    .font(MESSAGE)
    .color(colors.base)
    .wrap();
    let body = body(state, true, vec![message]);
    let footer = row()
        .w_full()
        .h(FOOTER_H)
        .gap(6.0)
        .justify_end()
        .child(button_tx(
            "bluetooth-remove-cancel",
            i18n::t(Msg::BluetoothCancel),
            false,
            true,
            panel::close_dialog,
            colors,
            t,
        ))
        .child(button_tx(
            "bluetooth-remove-confirm",
            i18n::t(Msg::BluetoothRemove),
            true,
            true,
            panel::confirm_remove,
            colors,
            t,
        ));
    Some(shell(
        state,
        title,
        panel::close_dialog,
        panel::close_dialog,
        body,
        Some(footer),
        colors,
        t,
    ))
}

fn transfer_prompt(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    let transfer = state.data.transfer_prompt.as_ref()?;
    let sender = panel::transfer_sender(state, &transfer.address);
    let title = i18n::t(Msg::BluetoothTransferTitle);
    let mut rows = vec![
        prompt_row(
            "bluetooth-transfer-sender",
            i18n::t(Msg::BluetoothTransferFrom),
            sender,
            colors,
        ),
        prompt_row(
            "bluetooth-transfer-file",
            i18n::t(Msg::BluetoothTransferFile),
            transfer.filename.clone(),
            colors,
        ),
    ];
    if let Some(size) = transfer.size {
        rows.push(prompt_row(
            "bluetooth-transfer-size",
            i18n::t(Msg::BluetoothTransferSize),
            panel::format_size(size),
            colors,
        ));
    }
    let body = body(state, true, rows);
    let footer = row()
        .w_full()
        .h(FOOTER_H)
        .gap(6.0)
        .justify_end()
        .child(button_tx(
            "bluetooth-transfer-reject",
            i18n::t(Msg::BluetoothReject),
            false,
            true,
            panel::reject_transfer,
            colors,
            t,
        ))
        .child(button_tx(
            "bluetooth-transfer-accept",
            i18n::t(Msg::BluetoothAccept),
            true,
            true,
            panel::accept_transfer,
            colors,
            t,
        ));
    Some(shell(
        state,
        title,
        panel::reject_transfer,
        panel::reject_transfer,
        body,
        Some(footer),
        colors,
        t,
    ))
}

fn prompt(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    let prompt = state.data.prompt.as_ref()?;
    let kind = panel::PromptKind::of(&prompt.kind);
    let device_name = panel::device(state, &prompt.device)
        .map(|device| device.display_name().to_owned())
        .unwrap_or_else(|| prompt.device.clone());
    let device_line = text(i18n::t(Msg::BluetoothPromptDevice { name: device_name.clone() }))
        .key("bluetooth-prompt-device")
        .font(LABEL)
        .color(colors.variant)
        .single_line()
        .truncate();

    let title = match kind {
        panel::PromptKind::RequestPinCode => i18n::t(Msg::BluetoothPinTitle),
        panel::PromptKind::DisplayPinCode => i18n::t(Msg::BluetoothPinDisplayTitle),
        panel::PromptKind::RequestPasskey => i18n::t(Msg::BluetoothPasskeyTitle),
        panel::PromptKind::DisplayPasskey => i18n::t(Msg::BluetoothPasskeyDisplayTitle),
        panel::PromptKind::ConfirmPasskey => i18n::t(Msg::BluetoothConfirmTitle),
        panel::PromptKind::AuthorizePairing => i18n::t(Msg::BluetoothAuthorizeTitle),
        panel::PromptKind::AuthorizeService => i18n::t(Msg::BluetoothAuthorizeServiceTitle),
    };

    let mut children = vec![device_line];
    let footer: Option<El>;

    match &prompt.kind {
        AgentPromptKind::RequestPinCode => {
            children.push(field_label(i18n::t(Msg::BluetoothPinLabel), colors));
            children.push(
                text_input(&state.pin, VALUE)
                    .key("bluetooth-pin-input")
                    .single_line()
                    .label(i18n::t(Msg::BluetoothPinLabel))
                    .placeholder(i18n::t(Msg::BluetoothPinLabel), colors.variant.alpha(0.6))
                    .h(26.0)
                    .grow(1.0)
                    .px(8.0)
                    .radius(6.0)
                    .fill(t.control_track)
                    .border(1.0, colors.divider)
                    .color(colors.base)
                    .autofocus()
                    .on_edit(|state: &mut State| &mut state.pin)
                    .on_input_change(|state: &mut State, _: &mut Tx| {
                        panel::filter_pin(state);
                    })
                    .on_submit(|state: &mut State, tx: &mut Tx| {
                        if !state.pin.text.is_empty() {
                            panel::submit_pin(state);
                            panel::focus_panel(state, tx);
                        }
                    }),
            );
            footer = Some(prompt_footer(
                !state.pin.text.is_empty(),
                panel::submit_pin,
                colors,
                t,
            ));
        }
        AgentPromptKind::RequestPasskey => {
            children.push(field_label(i18n::t(Msg::BluetoothPasskeyLabel), colors));
            children.push(
                text_input(&state.passkey, VALUE)
                    .key("bluetooth-passkey-input")
                    .single_line()
                    .label(i18n::t(Msg::BluetoothPasskeyLabel))
                    .placeholder(
                        i18n::t(Msg::BluetoothPasskeyHint),
                        colors.variant.alpha(0.6),
                    )
                    .h(26.0)
                    .grow(1.0)
                    .px(8.0)
                    .radius(6.0)
                    .fill(t.control_track)
                    .border(1.0, colors.divider)
                    .color(colors.base)
                    .autofocus()
                    .on_edit(|state: &mut State| &mut state.passkey)
                    .on_input_change(|state: &mut State, _: &mut Tx| {
                        panel::filter_passkey(state);
                    })
                    .on_submit(|state: &mut State, tx: &mut Tx| {
                        if panel::passkey_value(state).is_some() {
                            panel::submit_passkey(state);
                            panel::focus_panel(state, tx);
                        }
                    }),
            );
            footer = Some(prompt_footer(
                panel::passkey_value(state).is_some(),
                panel::submit_passkey,
                colors,
                t,
            ));
        }
        AgentPromptKind::DisplayPinCode(code) => {
            children.push(code_text("bluetooth-prompt-code", code.clone(), colors));
            footer = Some(ack_footer(colors, t));
        }
        AgentPromptKind::DisplayPasskey { passkey, entered } => {
            children.push(code_text(
                "bluetooth-prompt-code",
                format!("{passkey:06}"),
                colors,
            ));
            children.push(
                text(i18n::t(Msg::BluetoothPasskeyEntered {
                    entered: u32::from(*entered),
                }))
                .key("bluetooth-prompt-entered")
                .font(MESSAGE)
                .color(colors.base)
                .single_line(),
            );
            footer = Some(ack_footer(colors, t));
        }
        AgentPromptKind::ConfirmPasskey(passkey) => {
            children.push(code_text(
                "bluetooth-prompt-code",
                format!("{passkey:06}"),
                colors,
            ));
            children.push(message_text(
                "bluetooth-prompt-message",
                i18n::t(Msg::BluetoothConfirmPasskeyPrompt),
                colors,
            ));
            footer = Some(choice_footer(colors, t));
        }
        AgentPromptKind::AuthorizePairing => {
            children.push(message_text(
                "bluetooth-prompt-message",
                i18n::t(Msg::BluetoothAuthorizePairing {
                    name: device_name.clone(),
                }),
                colors,
            ));
            footer = Some(choice_footer(colors, t));
        }
        AgentPromptKind::AuthorizeService { uuid, name } => {
            children.push(prompt_row(
                "bluetooth-prompt-service",
                i18n::t(Msg::BluetoothServiceName),
                name.clone(),
                colors,
            ));
            children.push(prompt_row(
                "bluetooth-prompt-uuid",
                i18n::t(Msg::BluetoothUuid),
                uuid.clone(),
                colors,
            ));
            footer = Some(choice_footer(colors, t));
        }
    }

    let body = body(state, footer.is_some(), children);
    Some(shell(
        state,
        title,
        panel::cancel_prompt,
        panel::cancel_prompt,
        body,
        footer,
        colors,
        t,
    ))
}

fn field_label(label: String, colors: &palette::Colors) -> El {
    text(label)
        .font(LABEL)
        .color(colors.variant)
        .single_line()
}

fn code_text(key: &'static str, value: String, colors: &palette::Colors) -> El {
    text(value)
        .key(key)
        .font(CODE)
        .color(colors.heading)
        .single_line()
}

fn message_text(key: &'static str, message: String, colors: &palette::Colors) -> El {
    text(message)
        .key(key)
        .font(MESSAGE)
        .color(colors.base)
        .wrap()
}

fn prompt_row(
    key: &'static str,
    label: String,
    value: String,
    colors: &palette::Colors,
) -> El {
    row()
        .key(key)
        .w_full()
        .gap(8.0)
        .items_start()
        .child(
            text(label)
                .font(LABEL)
                .color(colors.variant)
                .w(64.0)
                .single_line(),
        )
        .child(
            text(value)
                .font(VALUE)
                .color(colors.base)
                .grow(1.0)
                .wrap(),
        )
}

fn ack_footer(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(FOOTER_H)
        .justify_end()
        .child(button_tx(
            "bluetooth-prompt-ack",
            i18n::t(Msg::BluetoothAcknowledge),
            true,
            true,
            panel::dismiss_prompt,
            colors,
            t,
        ))
}

fn choice_footer(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .w_full()
        .h(FOOTER_H)
        .gap(6.0)
        .justify_end()
        .child(button_tx(
            "bluetooth-prompt-reject",
            i18n::t(Msg::BluetoothReject),
            false,
            true,
            panel::reject_prompt,
            colors,
            t,
        ))
        .child(button_tx(
            "bluetooth-prompt-accept",
            i18n::t(Msg::BluetoothAccept),
            true,
            true,
            panel::accept_prompt,
            colors,
            t,
        ))
}

fn prompt_footer(
    submit_enabled: bool,
    submit: fn(&mut State),
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    row()
        .w_full()
        .h(FOOTER_H)
        .gap(6.0)
        .justify_end()
        .child(button_tx(
            "bluetooth-prompt-cancel",
            i18n::t(Msg::BluetoothCancel),
            false,
            true,
            panel::reject_prompt,
            colors,
            t,
        ))
        .child(button_tx(
            "bluetooth-prompt-submit",
            i18n::t(Msg::BluetoothPair),
            true,
            submit_enabled,
            submit,
            colors,
            t,
        ))
}

fn button_tx(
    key: &'static str,
    label: String,
    primary: bool,
    enabled: bool,
    action: fn(&mut State),
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let mut button = row()
        .key(key)
        .h(FOOTER_H)
        .px(10.0)
        .items_center()
        .justify_center()
        .radius(6.0)
        .fill(if !enabled {
            colors.variant.alpha(0.08)
        } else if primary {
            colors.accent
        } else {
            colors.variant.alpha(0.14)
        })
        .role("button")
        .label(label.clone())
        .focusable(enabled)
        .child(
            text(label)
                .font(BUTTON)
                .color(if enabled {
                    colors.base
                } else {
                    colors.variant.alpha(0.5)
                })
                .single_line(),
        );
    if enabled {
        button = button
            .hover(t.hover)
            .hit()
            .cursor(Cursor::Pointer)
            .press_on_return()
            .on_press_tx(move |state: &mut State, tx: &mut Tx| {
                action(state);
                panel::focus_panel(state, tx);
            });
    } else {
        button = button.disabled(true);
    }
    button
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::bluetooth::provider::{self, PanelData};
    use crate::modules::bluetooth::service::model::{Adapter, DeviceKind};
    use crate::theme::{palette, settings};

    fn sample() -> (State, Device) {
        let adapter = Adapter {
            id: "/org/bluez/hci0".to_owned(),
            name: "host".to_owned(),
            alias: "My Adapter".to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered: true,
            discovering: false,
            discoverable: false,
            pairable: false,
        };
        let device = Device {
            id: "alpha".to_owned(),
            adapter_id: adapter.id.clone(),
            name: Some("Alpha".to_owned()),
            alias: Some("Alias".to_owned()),
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Headphones,
            connected: true,
            paired: true,
            bonded: true,
            trusted: true,
            blocked: false,
            legacy_pairing: false,
            rssi: Some(-48),
            battery: Some(70),
            uuids: vec!["0000110b-0000-1000-8000-00805f9b34fb".to_owned()],
            connecting: false,
            pairing: false,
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
            devices: vec![device.clone()],
            ..PanelData::default()
        };
        (state, device)
    }

    #[test]
    fn info_rows_include_cached_flags_signal_battery_and_services() {
        let (state, device) = sample();
        let rows = info_rows(&state, &device);
        let map: std::collections::HashMap<_, _> = rows.into_iter().collect();
        assert_eq!(map.get("Name").map(String::as_str), Some("Alpha"));
        assert_eq!(map.get("Alias").map(String::as_str), Some("Alias"));
        assert_eq!(
            map.get("Address").map(String::as_str),
            Some("11:22:33:44:55:66")
        );
        assert_eq!(map.get("Type").map(String::as_str), Some("Headphones"));
        assert_eq!(map.get("Adapter").map(String::as_str), Some("My Adapter"));
        assert_eq!(map.get("RSSI").map(String::as_str), Some("-48 dBm"));
        assert_eq!(map.get("Battery").map(String::as_str), Some("70%"));
        assert_eq!(
            map.get("UUIDs").map(String::as_str),
            Some("0000110b-0000-1000-8000-00805f9b34fb")
        );
        assert_eq!(map.get("Blocked").map(String::as_str), Some("No"));
    }

    #[test]
    fn remove_confirmation_message_names_the_device() {
        let (mut state, _device) = sample();
        state.dialog = Dialog::Remove("alpha".to_owned());
        let view = |state: &State, cx: &mut rune::Cx<State>| {
            crate::modules::bluetooth::panel::view(state, cx)
        };
        let mut rt = rune::Runtime::new(
            state,
            view,
            (crate::modules::bluetooth::panel::PANEL_W, 460.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let text = rt.accessibility_json().to_string();
        assert!(text.contains("Remove device"), "{text}");
        assert!(text.contains("Remove Alias?"), "{text}");
    }

    fn render_dialog(state: State) -> rune::Runtime<State> {
        let view = |state: &State, cx: &mut rune::Cx<State>| {
            crate::modules::bluetooth::panel::view(state, cx)
        };
        let mut rt = rune::Runtime::new(
            state,
            view,
            (crate::modules::bluetooth::panel::PANEL_W, crate::modules::bluetooth::panel::MAX_H),
            rune::Env::new(true, 1.0),
        );
        rt.on_key = Some(crate::modules::bluetooth::panel::on_key);
        rt.frame(0.0);
        rt
    }

    #[test]
    fn long_info_dialog_is_bounded_with_fixed_header_and_scrollable_body() {
        let (mut state, mut device) = sample();
        device.uuids = (0..60)
            .map(|index| format!("0000{index:04x}-0000-1000-8000-00805f9b34fb"))
            .collect();
        state.data.devices = vec![device];
        state.dialog = Dialog::Info("alpha".to_owned());
        let mut rt = render_dialog(state);
        let card = rt.presented("bluetooth-card").expect("card").0;
        assert!(
            card[3] <= crate::modules::bluetooth::panel::MAX_H + 0.5,
            "the dialog card must stay within the panel cap: {}",
            card[3]
        );
        let dialog = rt.presented("bluetooth-dialog").expect("dialog").0;
        assert!(dialog[3] <= crate::modules::bluetooth::panel::MAX_H + 0.5);
        assert!(dialog[0] >= card[0] - 0.5 && dialog[0] + dialog[2] <= card[0] + card[2] + 0.5);
        assert!(rt.presented("bluetooth-dialog-header").is_some());
        let close_before = rt.presented("bluetooth-dialog-close").expect("close").0;
        let header_before = rt.presented("bluetooth-dialog-header").expect("header").0;
        let body = rt.presented("bluetooth-dialog-body").expect("scroll body").0;
        assert!(body[3] < dialog[3], "the body is bounded below the header");
        let last_before = rt.presented("bluetooth-info-row-13").expect("uuid row").0[1];
        let (x, y) = (body[0] + body[2] / 2.0, body[1] + body[3] / 2.0);
        rt.wheel(x, y, -240.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let last_after = rt.presented("bluetooth-info-row-13").expect("uuid row").0[1];
        assert!(
            last_after < last_before,
            "the wheel scrolls the body: {last_before} -> {last_after}"
        );
        assert_eq!(
            rt.presented("bluetooth-dialog-header").expect("header").0,
            header_before,
            "the header stays fixed"
        );
        assert_eq!(
            rt.presented("bluetooth-dialog-close").expect("close").0,
            close_before,
            "the close button stays visible"
        );

        rt.key(rune::KeyEvent {
            key: rune::Key::PageDown,
            mods: rune::Mods::default(),
        });
        rt.frame(1.0 / 60.0);
        let last_paged = rt.presented("bluetooth-info-row-13").expect("uuid row").0[1];
        assert!(
            last_paged < last_after,
            "Page Down scrolls the body: {last_after} -> {last_paged}"
        );
    }

    #[test]
    fn remove_and_pairing_dialogs_use_the_same_bounded_presentation() {
        let (mut state, _device) = sample();
        state.dialog = Dialog::Remove("alpha".to_owned());
        let rt = render_dialog(state);
        let card = rt.presented("bluetooth-card").expect("card").0;
        assert!(card[3] <= crate::modules::bluetooth::panel::MAX_H + 0.5);
        assert!(rt.presented("bluetooth-dialog-header").is_some());
        assert!(rt.presented("bluetooth-dialog-close").is_some());
        assert!(rt.presented("bluetooth-dialog-body").is_some());

        let (mut state, _device) = sample();
        state.data.prompt = Some(crate::modules::bluetooth::service::agent::AgentPrompt {
            id: 1,
            device: "alpha".to_owned(),
            kind: crate::modules::bluetooth::service::agent::AgentPromptKind::AuthorizeService {
                name: "A very long service name that should wrap onto several lines inside the bounded body".to_owned(),
                uuid: "0000110b-0000-1000-8000-00805f9b34fb ".repeat(20),
            },
        });
        let rt = render_dialog(state);
        let card = rt.presented("bluetooth-card").expect("card").0;
        assert!(card[3] <= crate::modules::bluetooth::panel::MAX_H + 0.5);
        assert!(rt.presented("bluetooth-dialog-header").is_some());
        assert!(rt.presented("bluetooth-dialog-body").is_some());
    }

    #[test]
    fn spanish_catalog_localizes_device_kind_in_info_and_rows() {
        crate::i18n::install(crate::i18n::Registry::embedded(), "es".to_owned());
        let (mut state, _device) = sample();
        state.selected = Some("alpha".to_owned());

        let view = |state: &State, cx: &mut rune::Cx<State>| {
            crate::modules::bluetooth::panel::view(state, cx)
        };
        let mut rt = rune::Runtime::new(
            state,
            view,
            (crate::modules::bluetooth::panel::PANEL_W, 460.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let rows = rt.accessibility_json().to_string();
        assert!(rows.contains("Auriculares · 11:22:33:44:55:66"), "{rows}");
        assert!(!rows.contains("Headphones ·"), "{rows}");

        rt.update(|state, _| state.dialog = Dialog::Info("alpha".to_owned()));
        rt.frame(1.0 / 60.0);
        let info = rt.accessibility_json().to_string();
        assert!(info.contains("Tipo"), "{info}");
        assert!(info.contains("Auriculares"), "{info}");
        assert!(!info.contains("Headphones"), "{info}");
        crate::i18n::install(crate::i18n::Registry::embedded(), "en".to_owned());
    }
}
