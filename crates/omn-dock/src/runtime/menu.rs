//! The window menu's overlay, one per display: the card's surface, its outside catcher's
//! namespace and the display's logical size.
//!
//! The menu resizes itself when it opens, so its overlay has no `ContentSizing`: the prewarmed
//! one-row surface is the smallest legal size, and a right press grows it to the card's height
//! before it places and shows. It starts hidden and claims only Escape and a press outside it.

use std::sync::Arc;

use rune::{
    Align, App, Display, ExclusiveZone, KeyPolicy, OverlayHandle, OverlayInput, OverlayOptions,
    OverlaySpec, ScreenEdge, WaylandLayer,
};

use crate::apps::pins::Pins;
use crate::dock::Dock;
use crate::dock::config::Config;
use crate::dock::menu::{self, Menu};
use crate::wm::Wm;

/// This display's menu overlay: the card above ordinary windows, with whole-surface input for the
/// rows, on-demand keys for Escape and a per-display outside catcher. The dock's secondary press
/// resizes, places and shows it; until then it stays hidden and prewarmed.
pub(super) fn overlay(
    app: &mut App<Dock>,
    display: &Display,
    config: &Config,
    wm: Option<&Arc<dyn Wm>>,
    pins: Option<Arc<dyn Pins>>,
) -> OverlayHandle<Menu> {
    let state = Menu::new(wm.cloned(), pins, config.theme, config.glass);
    let spec = OverlaySpec {
        name: "omn-dock-menu",
        size: (menu::MENU_W, menu::height(0)),
        edge: ScreenEdge::Bottom,
        margin: 0.0,
        align: Align::Center,
        inset: 0.0,
        interactive: true,
        view: menu::view,
    }
    .options(OverlayOptions {
        display: super::target(display),
        input: OverlayInput::All,
        keys: KeyPolicy::OnDemand,
        prewarm: true,
        ..Default::default()
    })
    .wayland_layer(WaylandLayer::Overlay)
    .exclusive_zone(ExclusiveZone::Ignore)
    .outside(namespace(display.name.as_deref()), menu::outside_press)
    .on_key(menu::on_key);
    let handle = app.overlay(spec, state);
    let installed = handle.clone();
    handle.update(move |state, _| state.set_handle(installed.clone()));
    handle
}

/// The outside catcher's namespace for this display, so two displays' catchers never share one.
/// The headless virtual display has no name and gets the bare name.
pub(super) fn namespace(name: Option<&str>) -> String {
    match name {
        Some(name) => format!("omn-dock-menu-{name}"),
        None => "omn-dock-menu".to_owned(),
    }
}

/// The display's size in logical points, which is the space `OverlayPlacement::Rect` measures
/// in. `Display::size` is physical pixels on Wayland, so the scale divides it; X11 and the
/// headless display report `scale: 1.0`, and a nonsensical scale falls back to it.
pub(super) fn logical_size(display: &Display) -> (f32, f32) {
    let scale = if display.scale > 0.0 {
        display.scale as f32
    } else {
        1.0
    };
    (display.size.0 as f32 / scale, display.size.1 as f32 / scale)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_namespace_is_unique_per_display() {
        assert_eq!(namespace(Some("one")), "omn-dock-menu-one");
        assert_eq!(namespace(Some("two")), "omn-dock-menu-two");
        assert_eq!(
            namespace(None),
            "omn-dock-menu",
            "the headless display has no name"
        );
    }

    #[test]
    fn the_placement_size_is_logical_not_physical() {
        let display = Display {
            id: None,
            name: None,
            position: (0, 0),
            size: (3840, 2160),
            scale: 2.0,
            primary: true,
        };
        assert_eq!(logical_size(&display), (1920.0, 1080.0));
        assert_eq!(
            logical_size(&Display {
                scale: 1.0,
                ..display.clone()
            }),
            (3840.0, 2160.0)
        );
    }
}
