//! The Bluetooth card's glass view: the title and close button, the clickable
//! adapter selector and status pills, the error banner, the device list and the
//! menu/dialog overlays.

use rune::tok::{self, type_};
use rune::{
    Cursor, Cx, El, Family, Spring, TextStyle, Tx, WindowBackdrop, col, el, row, text,
};

use crate::i18n::{self, Msg};
use crate::modules::bluetooth::icons::{self, Glyph};
use crate::modules::bluetooth::panel::{self, PANEL_W, State};
use crate::modules::bluetooth::service::model::{Adapter, DeviceKind};
use crate::theme::palette;

mod devices;
mod dialogs;
mod header;
mod menu;
mod transfers;

/// The card's inner padding and gap between sections, matching the Wi-Fi card.
pub(super) const CARD_PAD: f32 = 12.0;
pub(super) const CARD_GAP: f32 = 6.0;
/// The title row's height, matching the Wi-Fi card's.
pub(super) const TITLE_H: f32 = 28.0;
pub(super) const DIVIDER_H: f32 = 1.0;

/// The resolved popup border width this card draws with.
pub(super) fn border_width(state: &State) -> f32 {
    let effects = state.borders.popups_effects();
    crate::theme::effects::border_width(effects, state.borders.width())
}

const HEADING: TextStyle = TextStyle::new(13.0, 900.0).family(Family::Named("Inter"));

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = state.borders.dark();
    let effects = state.borders.popups_effects();
    let t = tok::theme(dark);
    let colors = state.palette.colors(dark);
    let supported = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let backend = crate::theme::effects::resolve(effects.mode, supported);
    let tint = crate::theme::effects::tint(&state.palette, dark, effects, backend);
    let mut card = col()
        .key("bluetooth-card")
        .w(PANEL_W)
        .max_h(state.max_height)
        .motion(Spring::NONE)
        .padding(CARD_PAD)
        .gap(CARD_GAP)
        .on_layout(|state: &mut State, rect| state.card_layout(rect))
        .fill(tint)
        .radius(6.0)
        .border(border_width(state), colors.divider);
    card = crate::theme::effects::apply_card(card, effects, dark, supported, 6.0);

    // A dialog is a bounded detail page inside the same glass card, not a scrim
    // over it: the card keeps its theme and the body scrolls inside the cap.
    if let Some(dialog) = dialogs::view(state, &colors, &t) {
        return card.child(dialog);
    }

    card = card.child(title_row(&colors, &t));

    if let Some(banner) = header::error_banner(state, &colors, &t) {
        card = card.child(banner);
    }

    if !state.data.available {
        card = card.child(notice(&i18n::t(Msg::BluetoothUnavailable), &colors));
    } else if let Some(adapter) = panel::selected_adapter(state) {
        card = card.child(header::section(state, adapter, &colors, &t));
        if !adapter.powered {
            card = card.child(notice(&i18n::t(Msg::BluetoothOff), &colors));
        } else {
            card = card
                .child(el().w_full().h(DIVIDER_H).fill(colors.divider))
                .child(devices::view(state, &colors, &t));
        }
    } else {
        card = card.child(notice(&i18n::t(Msg::BluetoothNoAdapter), &colors));
    }

    if let Some(popover) = header::adapter_popover(state, &colors, &t) {
        card = card.child(popover);
    }
    if let Some(menu) = menu::view(state, &colors, &t) {
        card = card.child(menu);
    }
    card
}

/// The localized short label for one device category.
pub(super) fn kind_label(kind: DeviceKind) -> String {
    i18n::t(match kind {
        DeviceKind::Computer => Msg::BluetoothKindComputer,
        DeviceKind::Phone => Msg::BluetoothKindPhone,
        DeviceKind::Modem => Msg::BluetoothKindModem,
        DeviceKind::Network => Msg::BluetoothKindNetwork,
        DeviceKind::Headset => Msg::BluetoothKindHeadset,
        DeviceKind::Speakers => Msg::BluetoothKindSpeakers,
        DeviceKind::Headphones => Msg::BluetoothKindHeadphones,
        DeviceKind::Audio => Msg::BluetoothKindAudio,
        DeviceKind::Video => Msg::BluetoothKindVideo,
        DeviceKind::GamingInput => Msg::BluetoothKindGamingInput,
        DeviceKind::Remote => Msg::BluetoothKindRemote,
        DeviceKind::Keyboard => Msg::BluetoothKindKeyboard,
        DeviceKind::Mouse => Msg::BluetoothKindMouse,
        DeviceKind::Tablet => Msg::BluetoothKindTablet,
        DeviceKind::Printer => Msg::BluetoothKindPrinter,
        DeviceKind::Scanner => Msg::BluetoothKindScanner,
        DeviceKind::Camera => Msg::BluetoothKindCamera,
        DeviceKind::Monitor => Msg::BluetoothKindMonitor,
        DeviceKind::Wearable => Msg::BluetoothKindWearable,
        DeviceKind::Toy => Msg::BluetoothKindToy,
        DeviceKind::Unknown => Msg::BluetoothKindUnknown,
    })
}

/// The adapter's display name: alias, else name, else id.
pub(super) fn adapter_name(adapter: &Adapter) -> &str {
    if !adapter.alias.trim().is_empty() {
        &adapter.alias
    } else if !adapter.name.trim().is_empty() {
        &adapter.name
    } else {
        &adapter.id
    }
}

fn title_row(colors: &palette::Colors, t: &tok::Theme) -> El {
    row()
        .h(TITLE_H)
        .items_center()
        .gap(8.0)
        .child(icons::view(Glyph::Bluetooth, 14.0, colors.base))
        .child(
            text(i18n::t(Msg::BluetoothTitle))
                .font(HEADING)
                .color(colors.heading)
                .grow(1.0)
                .single_line(),
        )
        .child(
            row()
                .key("bluetooth-close")
                .size(22.0, 22.0)
                .items_center()
                .justify_center()
                .radius(6.0)
                .hover(t.hover)
                .hit()
                .cursor(Cursor::Pointer)
                .role("button")
                .label(i18n::t(Msg::BluetoothClose))
                .focusable(true)
                .press_on_return()
                .on_press_tx(|state: &mut State, tx: &mut Tx| panel::close(state, tx))
                .child(icons::view(
                    Glyph::Close,
                    icons::SMALL_SLOT,
                    colors.variant,
                )),
        )
}

fn notice(message: &str, colors: &palette::Colors) -> El {
    text(message.to_owned())
        .key("bluetooth-notice")
        .font(type_::LABEL)
        .color(colors.variant)
        .padding(8.0)
        .single_line()
        .truncate()
}
