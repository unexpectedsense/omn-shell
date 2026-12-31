//! The Bluetooth card's header controls: the adapter selector popover, the four
//! status pills and the dismissible error banner.

use rune::tok;
use rune::{
    Color, Cursor, El, Family, HasPopup, TextStyle, col, row, text,
};

use crate::i18n::{self, Msg};
use crate::modules::bluetooth::icons::{self, Glyph};
use crate::modules::bluetooth::panel::{self, State};
use crate::modules::bluetooth::service::model::Adapter;
use crate::theme::palette;

const SECTION: TextStyle = TextStyle::new(10.5, 300.0).family(Family::Named("Inter"));
const STATUS: TextStyle = TextStyle::new(10.0, 500.0).family(Family::Named("Inter"));
const BANNER: TextStyle = TextStyle::new(10.0, 400.0).family(Family::Named("Inter"));
const OPTION: TextStyle = TextStyle::new(10.5, 400.0).family(Family::Named("Inter"));

/// The header's fixed vertical geometry, shared with the list's height budget.
pub(super) const SELECTOR_H: f32 = 24.0;
pub(super) const PILL_H: f32 = 20.0;
pub(super) const SECTION_GAP: f32 = 4.0;
pub(super) const PILL_GAP: f32 = 3.0;
pub(super) const SECTION_H: f32 = SELECTOR_H + SECTION_GAP + PILL_H;
/// The error banner's height: the 18 pt close target inside 5 pt vertical padding.
pub(super) const ERROR_BANNER_H: f32 = 28.0;

/// The error banner at the top of the card; pressing its close sends DismissError.
pub(super) fn error_banner(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    let message = state.data.error.as_deref()?;
    Some(
        row()
            .key("bluetooth-error")
            .w_full()
            .h(ERROR_BANNER_H)
            .gap(6.0)
            .items_center()
            .px(8.0)
            .py(5.0)
            .radius(6.0)
            .fill(colors.variant.alpha(0.14))
            .role("alert")
            .child(
                text(message.to_owned())
                    .font(BANNER)
                    .color(colors.base)
                    .grow(1.0)
                    .single_line()
                    .truncate(),
            )
            .child(
                row()
                    .key("bluetooth-error-dismiss")
                    .size(18.0, 18.0)
                    .items_center()
                    .justify_center()
                    .radius(5.0)
                    .hover(t.hover)
                    .hit()
                    .cursor(Cursor::Pointer)
                    .role("button")
                    .label(i18n::t(Msg::BluetoothDismiss))
                    .focusable(true)
                    .press_on_return()
                    .on_press(|state: &mut State| panel::dismiss_error(state))
                    .child(icons::view(
                        Glyph::Close,
                        icons::SMALL_SLOT,
                        colors.variant,
                    )),
            ),
    )
}

/// The adapter selector row plus the four clickable status pills.
pub(super) fn section(
    state: &State,
    adapter: &Adapter,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let name = super::adapter_name(adapter).to_owned();
    let selector = row()
        .key("bluetooth-adapter")
        .w_full()
        .h(SELECTOR_H)
        .px(4.0)
        .gap(4.0)
        .items_center()
        .radius(6.0)
        .hover(t.hover)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{}: {name}", i18n::t(Msg::BluetoothAdapter)))
        .expanded(state.adapter_open)
        .has_popup(HasPopup::Listbox)
        .controls("bluetooth-adapters")
        .focusable(true)
        .press_on_return()
        .on_press(|state: &mut State| panel::toggle_adapter_popover(state))
        .child(
            text(name)
                .font(SECTION)
                .color(colors.variant)
                .grow(1.0)
                .single_line()
                .truncate(),
        )
        .child(icons::view(
            Glyph::ChevronDown,
            icons::SMALL_SLOT,
            colors.variant,
        ));

    let powered = adapter.powered;
    let pills = row()
        .w_full()
        .gap(PILL_GAP)
        .flex_wrap()
        .child(pill(
            "bluetooth-pill-powered",
            i18n::t(Msg::BluetoothPowered),
            adapter.powered,
            true,
            panel::toggle_powered,
            colors,
            t,
        ))
        .child(pill(
            "bluetooth-pill-scanning",
            i18n::t(Msg::BluetoothScanning),
            adapter.discovering,
            powered,
            panel::toggle_scanning,
            colors,
            t,
        ))
        .child(pill(
            "bluetooth-pill-discoverable",
            i18n::t(Msg::BluetoothDiscoverable),
            adapter.discoverable,
            powered,
            panel::toggle_discoverable,
            colors,
            t,
        ))
        .child(pill(
            "bluetooth-pill-pairable",
            i18n::t(Msg::BluetoothPairable),
            adapter.pairable,
            powered,
            panel::toggle_pairable,
            colors,
            t,
        ));

    col()
        .w_full()
        .gap(SECTION_GAP)
        .child(selector)
        .child(pills)
}

#[allow(clippy::too_many_arguments)]
fn pill(
    key: &'static str,
    label: String,
    on: bool,
    enabled: bool,
    action: fn(&mut State),
    colors: &palette::Colors,
    t: &tok::Theme,
) -> El {
    let fill = if on {
        colors.accent.alpha(0.18)
    } else {
        colors.variant.alpha(0.10)
    };
    let ink = if !enabled {
        colors.variant.alpha(0.45)
    } else if on {
        colors.accent
    } else {
        colors.variant.alpha(0.75)
    };
    let mut element = row()
        .key(key)
        .h(PILL_H)
        .px(5.0)
        .items_center()
        .radius(10.0)
        .fill(fill)
        .role("button")
        .label(label.clone())
        .checked(on)
        .focusable(true)
        .press_on_return()
        .child(text(label).font(STATUS).color(ink).single_line());
    if enabled {
        element = element
            .hover(t.hover)
            .hit()
            .cursor(Cursor::Pointer)
            .on_press(move |state: &mut State| action(state));
    } else {
        element = element.disabled(true);
    }
    element
}

/// The adapter list popover, anchored under the selector while it is open.
pub(super) fn adapter_popover(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    if !state.adapter_open {
        return None;
    }
    let mut list = col()
        .key("bluetooth-adapters")
        .role("listbox")
        .label(i18n::t(Msg::BluetoothAdapter))
        .w(210.0)
        .padding(4.0)
        .gap(1.0)
        .radius(8.0)
        .fill(t.card)
        .border(1.0, colors.divider)
        .modal(true, |state: &mut State| state.adapter_open = false)
        .anchored("bluetooth-adapter", rune::Side::Bottom, rune::Align::Start, 4.0)
        .anchored_in("bluetooth-card");
    for (index, adapter) in state.data.adapters.iter().enumerate() {
        let chosen = state.data.selected_adapter.as_deref() == Some(adapter.id.as_str());
        let id = adapter.id.clone();
        let name = super::adapter_name(adapter).to_owned();
        let mut option = row()
            .key(format!("bluetooth-adapter-option-{index}"))
            .w_full()
            .min_h(24.0)
            .px(6.0)
            .py(3.0)
            .gap(6.0)
            .items_center()
            .radius(6.0)
            .hover(t.hover)
            .hit()
            .cursor(Cursor::Pointer)
            .role("option")
            .label(name.clone())
            .checked(chosen)
            .focusable(true)
            .press_on_return()
            .on_press(move |state: &mut State| panel::select_adapter(state, &id))
            .child(icons::view(
                Glyph::Check,
                icons::SMALL_SLOT,
                if chosen {
                    colors.accent
                } else {
                    Color::TRANSPARENT
                },
            ))
            .child(
                text(name)
                    .font(OPTION)
                    .color(if chosen { colors.base } else { colors.variant })
                    .grow(1.0)
                    .single_line()
                    .truncate(),
            );
        if chosen {
            option = option.autofocus();
        }
        list = list.child(option);
    }
    Some(list)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::bluetooth::panel::PANEL_W;
    use crate::modules::bluetooth::provider::{self, PanelData};
    use crate::theme::{palette, settings};
    use rune::{Env, Runtime};

    fn adapter(id: &str, alias: &str) -> Adapter {
        Adapter {
            id: id.to_owned(),
            name: "host".to_owned(),
            alias: alias.to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered: true,
            discovering: false,
            discoverable: false,
            pairable: false,
        }
    }

    fn view(state: &State, _cx: &mut rune::Cx<State>) -> El {
        crate::modules::bluetooth::panel::view(state, _cx)
    }

    #[test]
    fn adapter_popover_marks_the_selected_adapter() {
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            provider::Commands::detached(),
        );
        state.data = PanelData {
            available: true,
            adapters: vec![adapter("/org/bluez/hci0", "First"), adapter("/org/bluez/hci1", "Second")],
            selected_adapter: Some("/org/bluez/hci1".to_owned()),
            ..PanelData::default()
        };
        state.adapter_open = true;
        let mut rt = Runtime::new(
            state,
            view,
            (PANEL_W, 460.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let text = tree.to_string();
        assert!(text.contains("First"), "{text}");
        assert!(text.contains("Second"), "{text}");
        let find = |key: &str| -> Option<&serde_json::Value> {
            fn walk<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
                if node.get("key").and_then(|v| v.as_str()) == Some(key) {
                    return Some(node);
                }
                node.get("children")?
                    .as_array()?
                    .iter()
                    .find_map(|child| walk(child, key))
            }
            walk(&tree, key)
        };
        let second = find("bluetooth-adapter-option-1").expect("second option");
        assert!(
            second["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "selected")),
            "the selected adapter is selected: {second}"
        );
        let first = find("bluetooth-adapter-option-0").expect("first option");
        assert!(
            !first["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "selected")),
            "the other adapter is not selected: {first}"
        );
    }

    #[test]
    fn spanish_pill_row_stays_in_one_row_within_section_height() {
        crate::i18n::install(crate::i18n::Registry::embedded(), "es".to_owned());
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            provider::Commands::detached(),
        );
        state.data = PanelData {
            available: true,
            adapters: vec![adapter("/org/bluez/hci0", "Mi Adaptador")],
            selected_adapter: Some("/org/bluez/hci0".to_owned()),
            ..PanelData::default()
        };
        let mut rt = Runtime::new(
            state,
            view,
            (PANEL_W, 460.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json().to_string();
        for needle in ["Encendido", "Buscando", "Visible", "Emparejable"] {
            assert!(tree.contains(needle), "missing {needle:?} in {tree}");
        }
        let card = rt.presented("bluetooth-card").expect("card").0;
        let selector = rt.presented("bluetooth-adapter").expect("selector").0;
        let top = selector[1] + SELECTOR_H + SECTION_GAP;
        let mut previous_top: Option<f32> = None;
        for key in [
            "bluetooth-pill-powered",
            "bluetooth-pill-scanning",
            "bluetooth-pill-discoverable",
            "bluetooth-pill-pairable",
        ] {
            let rect = rt
                .presented(key)
                .unwrap_or_else(|| panic!("{key} missing"))
                .0;
            if let Some(other_top) = previous_top {
                assert!(
                    (rect[1] - other_top).abs() < 0.5,
                    "{key} wrapped onto another row: {rect:?} vs top {other_top}"
                );
            } else {
                previous_top = Some(rect[1]);
                assert!(
                    (rect[1] - top).abs() < 0.5,
                    "{key} starts below the section flow: {} vs {top}",
                    rect[1]
                );
            }
            assert!(
                rect[0] >= card[0] - 0.5 && rect[0] + rect[2] <= card[0] + card[2] + 0.5,
                "{key} overflows the card width: {rect:?} in {card:?}"
            );
            assert!(
                rect[1] + rect[3] <= selector[1] + SECTION_H + 0.5,
                "{key} overflows SECTION_H: {rect:?}, section top {}",
                selector[1]
            );
        }
        crate::i18n::install(crate::i18n::Registry::embedded(), "en".to_owned());
    }
}
