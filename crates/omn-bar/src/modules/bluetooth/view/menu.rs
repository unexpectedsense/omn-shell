//! The device context menu: an anchored popover opened by right click or Enter.

use rune::tok;
use rune::{Cursor, El, Family, TextStyle, col, row, text};

use crate::i18n;
use crate::modules::bluetooth::panel::{self, State};
use crate::theme::palette;

const ITEM: TextStyle = TextStyle::new(10.5, 450.0).family(Family::Named("Inter"));
const MENU_W: f32 = 170.0;
const MENU_ITEM_H: f32 = 24.0;
const MENU_PAD: f32 = 4.0;
const MENU_GAP: f32 = 1.0;
const MENU_OFFSET: f32 = 4.0;
/// Vertical room the anchored menu occupies below the trigger row.
const MENU_H: f32 = 2.0 * MENU_PAD + 5.0 * MENU_ITEM_H + 4.0 * MENU_GAP;

/// The open menu's card-relative placement and spacer: it expands the card just
/// past the row, or flips above the row when the card is already at its cap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct MenuLayout {
    pub spacer: f32,
    pub left: f32,
    pub top: f32,
}

pub(super) fn menu_layout(state: &State) -> MenuLayout {
    let default = MenuLayout {
        spacer: 0.0,
        left: super::CARD_PAD,
        top: super::TITLE_H + super::CARD_GAP,
    };
    let Some(id) = state.menu.as_ref() else {
        return default;
    };
    let Some(row) = state.device_rects.get(id) else {
        return default;
    };
    let card_top = state.card[1];
    let card_left = state.card[0];
    let border = super::border_width(state);
    let left = (row[0] - card_left - border).max(0.0);
    let row_top = row[1] - card_top - border;
    let row_bottom = row[1] + row[3] - card_top - border;
    let menu_h = if state.menu_height > 0.0 {
        state.menu_height
    } else {
        MENU_H
    };
    // Target card height (border-box) ending at the menu's bottom edge plus the
    // same breathing room the card gives its sides.
    let target_h =
        (row[1] + row[3] - card_top) + MENU_OFFSET + menu_h + super::CARD_PAD;
    // Measure the card's content without the overlay's minimum height clamp: the last device
    // list child plus the card's padding and border is where the card naturally ends.
    let has_toggle = state
        .data
        .devices
        .iter()
        .any(crate::modules::bluetooth::service::model::Device::is_unnamed_discovered);
    let content_bottom = if has_toggle && state.toggle_bottom > 0.0 {
        state.toggle_bottom
    } else if state.list_bottom > 0.0 {
        state.list_bottom
    } else {
        // Before the first content report, fall back to the laid-out card height.
        card_top + state.card[3] - border - super::CARD_PAD
    };
    let natural_h = (content_bottom - card_top) + super::CARD_PAD + border;
    let delta = target_h - natural_h;
    if delta <= super::CARD_GAP {
        return MenuLayout {
            spacer: 0.0,
            left,
            top: row_bottom + MENU_OFFSET,
        };
    }
    let capacity = (state.max_height - natural_h).max(0.0);
    let spacer = (delta - super::CARD_GAP).max(1.0);
    if super::CARD_GAP + spacer > capacity + 0.01 {
        MenuLayout {
            spacer: 0.0,
            left,
            top: (row_top - MENU_OFFSET - menu_h).max(0.0),
        }
    } else {
        MenuLayout {
            spacer,
            left,
            top: row_bottom + MENU_OFFSET,
        }
    }
}

/// Spacer height that makes the card end exactly at the open menu's bottom edge.
pub(super) fn menu_space(state: &State) -> f32 {
    menu_layout(state).spacer
}

/// The anchored device menu for `state.menu`, when one is open.
pub(super) fn view(
    state: &State,
    colors: &palette::Colors,
    t: &tok::Theme,
) -> Option<El> {
    let id = state.menu.as_ref()?;
    let target = panel::device(state, id)?;

    let layout = menu_layout(state);
    let mut menu = col()
        .key("bluetooth-menu")
        .role("menu")
        .label(target.display_name().to_owned())
        .w(MENU_W)
        .padding(MENU_PAD)
        .gap(MENU_GAP)
        .radius(8.0)
        .fill(t.card)
        .border(1.0, colors.divider)
        .focus_group()
        .modal(true, |state: &mut State| panel::close_menu(state))
        .on_layout(|state: &mut State, rect| state.record_menu_height(rect[3]))
        .absolute(layout.left, layout.top);

    for (index, item) in panel::MenuItem::ALL.iter().enumerate() {
        let item = *item;
        let enabled = item.enabled(target);
        let highlighted = state.menu_highlight == index;
        let label = i18n::t(item.label(target));
        let id = id.clone();
        let mut entry = row()
            .key(item.key())
            .w_full()
            .min_h(MENU_ITEM_H)
            .px(6.0)
            .py(3.0)
            .items_center()
            .radius(6.0)
            .role("menuitem")
            .label(label.clone())
            .hover(t.hover)
            .on_focus_change(move |state: &mut State, focused, _| {
                if focused && state.menu.is_some() {
                    state.menu_highlight = index;
                }
            })
            .child(
                text(label)
                    .font(ITEM)
                    .color(if enabled {
                        colors.base
                    } else {
                        colors.variant.alpha(0.45)
                    })
                    .single_line(),
            );
        if highlighted && enabled {
            entry = entry.fill(colors.accent.alpha(0.18));
        }
        if enabled {
            let target = id.clone();
            entry = entry
                .hit()
                .cursor(Cursor::Pointer)
                .focusable(true)
                .press_on_return()
                .on_press(move |state: &mut State| panel::activate_menu(state, &target, item));
        } else {
            entry = entry.disabled(true);
        }
        menu = menu.child(entry);
    }
    Some(menu)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::bluetooth::panel::PANEL_W;
    use crate::modules::bluetooth::provider::{self, PanelData};
    use crate::modules::bluetooth::service::model::{Adapter, Device, DeviceKind};
    use crate::theme::{palette, settings};
    use rune::{Env, Runtime};

    fn find<'a>(node: &'a serde_json::Value, key: &str) -> Option<&'a serde_json::Value> {
        if node.get("key").and_then(|value| value.as_str()) == Some(key) {
            return Some(node);
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|child| find(child, key))
    }

    #[test]
    fn menu_expansion_ignores_the_overlay_min_height_clamp() {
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
        let adapter_id = adapter.id.clone();
        let device = move |id: &str| Device {
            id: id.to_owned(),
            adapter_id: adapter_id.clone(),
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
        };
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            provider::Commands::detached(),
        );
        state.open = true;
        state.menu = Some("alpha".to_owned());
        state.data = PanelData {
            available: true,
            adapters: vec![adapter],
            selected_adapter: Some("/org/bluez/hci0".to_owned()),
            devices: vec![device("alpha"), device("beta")],
            ..PanelData::default()
        };
        // The live overlay clamps the card rect to its minimum height; the content itself is
        // taller than the closed rows because of the list and padding.
        state.card = [0.0, 0.0, PANEL_W, 220.0];
        state.device_rects.insert(
            "alpha".to_owned(),
            [12.0, 107.0, 246.0, 39.75],
        );
        state.list_bottom = 187.5;
        let layout = menu_layout(&state);
        assert!(
            (layout.spacer - 87.25).abs() < 0.05,
            "spacer follows the unclamped content bottom, not the clamped card: {layout:?}"
        );
        assert!((layout.top - 148.75).abs() < 0.05, "{layout:?}");
    }

    #[test]
    fn a_paired_device_disables_pair_and_labels_untrust() {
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
        let device = Device {
            id: "alpha".to_owned(),
            adapter_id: adapter.id.clone(),
            name: Some("Alpha".to_owned()),
            alias: None,
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Headphones,
            connected: true,
            paired: true,
            bonded: false,
            trusted: true,
            blocked: false,
            legacy_pairing: false,
            rssi: None,
            battery: None,
            uuids: Vec::new(),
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
            devices: vec![device],
            ..PanelData::default()
        };
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        let view = |state: &State, cx: &mut rune::Cx<State>| {
            crate::modules::bluetooth::panel::view(state, cx)
        };
        let mut rt = Runtime::new(state, view, (PANEL_W, 460.0), Env::new(true, 1.0));
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let text = tree.to_string();
        assert!(text.contains("Disconnect"), "{text}");
        assert!(text.contains("Untrust"), "{text}");
        let pair = find(&tree, "bluetooth-menu-pair").expect("pair item");
        assert!(
            pair["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "disabled")),
            "Pair is disabled for a paired device: {pair}"
        );
    }
}
