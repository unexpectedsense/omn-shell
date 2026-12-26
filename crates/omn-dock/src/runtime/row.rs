//! The row hub: pins plus the compositor's windows, published to every dock and menu once.
//!
//! [`layout`] is pure: it turns a configuration, the row's length and the window list into the
//! geometry the surfaces take and whether the dock has anything to draw. [`Hub`] owns the dynamic
//! state — the settings, the resolved pins, the windows, the published row, the geometry, the
//! blur and each display's visibility gates — behind one lock, so the watcher thread and the
//! stream thread can never publish a row built from an older input after a newer one.
//!
//! Nothing here runs on a frame, an input or an animation: a push is a watcher or stream event.
//! It may resolve `.desktop` entries through [`Catalog`], and every overlay call it makes only
//! queues work for the event loop.

use std::sync::{Arc, Mutex, MutexGuard};

use rune::{ExclusiveZone, OverlayHandle, WindowBackdrop};

use crate::apps::{Entry, launch};
use crate::apps::running::{self, Catalog};
use crate::dock::Dock;
use crate::dock::config::Config;
use crate::dock::layout::Geometry;
use crate::dock::menu::Menu;
use crate::wm::Window;

use crate::visibility::{Gate, Link, PollOutcome};

/// What one push decides: the geometry the surfaces take and whether the dock has base content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    geometry: Geometry,
    shown: bool,
}

/// The geometry and base content a configuration, a row length and a window list ask for.
///
/// The pin count sets the width before the watcher's first resolution lands, and the row length
/// can only widen it from there: a running app that closed narrows the surface back. The one-item
/// floor keeps every size legal while the dock is hidden — a hidden dock may have no surface at
/// all — and the push resizes it before the show that makes one.
pub(crate) fn layout(config: &Config, row_len: usize, windows: &[Window]) -> Layout {
    // A lone settings window is shown by the synthetic cog and its dot, not by an app slot; keep
    // the row empty so no phantom app icon sits beside the separator.
    let settings_only = config.pinned.is_empty()
        && row_len == 0
        && windows.iter().any(launch::is_settings_window);
    let items = if settings_only {
        0
    } else {
        config
            .pinned
            .len()
            .max(row_len)
            .max(crate::dock::layout::ITEMS_MIN)
    };
    // An empty hidden surface keeps the one-item floor as a pinned phantom, so the hidden size
    // matches the one-pinned row it grows from; once real content exists the first `pinned`
    // slots are the pins and the rest are dynamic running apps.
    let pinned = if config.pinned.is_empty() && row_len == 0 && !settings_only {
        items
    } else {
        config.pinned.len().min(items)
    };
    Layout {
        geometry: config.geometry().with_items(items).with_pinned(pinned),
        shown: !config.pinned.is_empty() || !windows.is_empty(),
    }
}

/// The handle state last applied to one display.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Applied {
    /// Whether the overlay handle is mapped.
    shown: bool,
    /// The reserved zone, or `None` when nothing is reserved.
    zone: Option<u32>,
}

/// One display's visibility inputs and the state last pushed to its handles.
struct DisplayVis {
    /// The connector name Rune reported for this display, if any.
    name: Option<String>,
    /// Whether this display passes the current `monitors` selection.
    selected: bool,
    /// Whether the dock has base content (a pin or an open window).
    content: bool,
    gate: Gate,
    applied: Option<Applied>,
}

/// Everything a push reads and writes: the inputs, the last published row and the pose it took.
struct Inner {
    /// The settings the newest [`Hub::set_config`] or [`Hub::set_pins`] stored.
    config: Config,
    /// The resolved pins, in `pinnedApps` order: the row's head.
    pinned: Vec<Entry>,
    /// The compositor's windows as of the newest [`Hub::set_windows`].
    windows: Vec<Window>,
    /// The row last published: the pins followed by the unpinned running apps.
    row: Vec<Entry>,
    /// The geometry the docks were last resized to.
    geometry: Geometry,
    /// Whether the dock has base content: a pin or an open window.
    content: bool,
    /// The backdrop the docks were last given.
    blur: bool,
    /// The running row's one-scan-per-app-id cache, dropped when `specialIcon` changes.
    catalog: Catalog,
    /// One visibility gate per display, in the runtime's display order.
    displays: Vec<DisplayVis>,
    /// The last selection warnings printed, so an unnamed display warns once per change.
    selection_warnings: Vec<String>,
}

/// The one owner of the dynamic row.
///
/// Every display's dock and menu is fed from here, so the watcher's pin list and the stream's
/// window list always meet in the same place and the same push decides both. The state is behind
/// one mutex; see [`Hub::push`] for what that buys.
pub(crate) struct Hub {
    docks: Vec<OverlayHandle<Dock>>,
    menus: Vec<OverlayHandle<Menu>>,
    inner: Mutex<Inner>,
}

/// Lock `mutex`, recovering the data if a thread panicked while holding it: a poisoned row can
/// still be rebuilt from the inputs, and losing the dock to a panic elsewhere helps nobody.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Translate a logical zone into Rune's exclusive zone.
fn rune_zone(zone: Option<u32>) -> ExclusiveZone {
    match zone {
        Some(zone) => ExclusiveZone::Reserve(zone),
        None => ExclusiveZone::None,
    }
}

/// Store `config`, first dropping the running cache when the `specialIcon` map moved: a
/// resolution made under the old map would keep drawing the old icon. Both setters that carry a
/// configuration store through here — `set_pins` because the watcher re-resolves the pins when
/// `specialIcon` moves, `set_config` because a reload can change the map on its own — so neither
/// path leaves the cache answering with the previous icon.
fn store_config(inner: &mut Inner, config: &Config) {
    if inner.config.special != config.special {
        inner.catalog.clear();
    }
    inner.config = config.clone();
}

/// Whether any display is effectively visible: selected content, not manually hidden, not
/// auto-hidden.
fn shown_inner(inner: &Inner) -> bool {
    inner
        .displays
        .iter()
        .any(|display| display.gate.visible(display.selected && display.content))
}

impl Hub {
    /// The hub for every display's handles, starting from `config`.
    ///
    /// `names` carries each display's connector name (or `None` for an unnamed display), in the
    /// same order as `docks`. It builds the catalog from the environment but resolves nothing:
    /// the pin count alone sets the first geometry, and the watcher's first `set_pins` fills the
    /// row. The one push here is what applies the start-up visibility — a pinned dock shows, an
    /// empty one starts and stays hidden without a surface — so the surfaces are created without
    /// deciding it themselves.
    pub(crate) fn new(
        docks: Vec<OverlayHandle<Dock>>,
        menus: Vec<OverlayHandle<Menu>>,
        names: Vec<Option<String>>,
        config: Config,
    ) -> Arc<Self> {
        Self::with_catalog(docks, menus, names, config, Catalog::from_env())
    }

    /// [`Self::new`] over a caller's catalog. The tests pass one that searches no directories, so
    /// no push in them scans the machine's `.desktop` files.
    pub(crate) fn with_catalog(
        docks: Vec<OverlayHandle<Dock>>,
        menus: Vec<OverlayHandle<Menu>>,
        names: Vec<Option<String>>,
        config: Config,
        catalog: Catalog,
    ) -> Arc<Self> {
        let geometry = layout(&config, 0, &[]).geometry;
        let blur = config.blur;
        let count = docks.len().max(menus.len()).max(names.len());
        let displays = (0..count)
            .map(|index| DisplayVis {
                name: names.get(index).cloned().flatten(),
                selected: false,
                content: false,
                gate: Gate::default(),
                applied: None,
            })
            .collect();
        let hub = Self {
            docks,
            menus,
            inner: Mutex::new(Inner {
                config,
                pinned: Vec::new(),
                windows: Vec::new(),
                row: Vec::new(),
                geometry,
                content: false,
                blur,
                catalog,
                displays,
                selection_warnings: Vec::new(),
            }),
        };
        {
            let mut inner = lock(&hub.inner);
            hub.push(&mut inner, false);
        }
        Arc::new(hub)
    }

    /// A link the dock state uses for pointer/menu notifications and its poll hook.
    pub(crate) fn link(self: &Arc<Self>) -> Arc<dyn Link> {
        self.clone()
    }

    /// Publish a freshly resolved pin list under `config`: the watcher's first resolve and every
    /// change to `pinnedApps` or `specialIcon`. A new list is a settings application, so the
    /// menus close. Returns whether the published row changed.
    pub(crate) fn set_pins(&self, entries: Vec<Entry>, config: &Config) -> bool {
        let mut inner = lock(&self.inner);
        store_config(&mut inner, config);
        inner.pinned = entries;
        self.push(&mut inner, true)
    }

    /// Publish the compositor's newest window list. The menu follows a focus mark itself and its
    /// own count rule closes it, so this push closes none by hand. Returns whether the published
    /// row changed.
    pub(crate) fn set_windows(&self, windows: Vec<Window>) -> bool {
        let mut inner = lock(&self.inner);
        inner.windows = windows;
        self.push(&mut inner, false)
    }

    /// Publish a reloaded configuration: every key applies, and the menu closes on any reload,
    /// not only when the row moved. Returns whether the published row changed.
    pub(crate) fn set_config(&self, config: &Config) -> bool {
        let mut inner = lock(&self.inner);
        let auto_hide_changed = inner.config.auto_hide != config.auto_hide;
        store_config(&mut inner, config);
        if auto_hide_changed {
            for display in &mut inner.displays {
                display.gate.deadline = None;
            }
        }
        self.push(&mut inner, true)
    }

    /// The process-wide manual hide: every display is marked manually hidden, timers stop, menus
    /// close and every surface unmaps. Auto-hide state is preserved for a later show.
    pub(crate) fn hide(&self) {
        let mut inner = lock(&self.inner);
        for display in &mut inner.displays {
            display.gate.manual_hidden = true;
            display.gate.deadline = None;
            display.gate.pointer_inside = false;
            display.gate.menu_open = false;
        }
        self.republish(&mut inner, true);
    }

    /// The process-wide manual show: clear both manual and auto-hide flags on every display and
    /// restore the selected content displays. If auto-hide is enabled and the pointer is outside,
    /// the next poll starts the delay from that moment.
    pub(crate) fn show(&self) {
        let mut inner = lock(&self.inner);
        for display in &mut inner.displays {
            display.gate.manual_hidden = false;
            display.gate.auto_hidden = false;
            display.gate.deadline = None;
        }
        self.republish(&mut inner, false);
    }

    /// Toggle aggregate visibility: hide every display if any selected content display is
    /// effectively visible, otherwise clear manual and auto-hide on every display. Returns the
    /// effective aggregate shown state after the command.
    pub(crate) fn toggle(&self) -> bool {
        let mut inner = lock(&self.inner);
        if shown_inner(&inner) {
            for display in &mut inner.displays {
                display.gate.manual_hidden = true;
                display.gate.deadline = None;
                display.gate.pointer_inside = false;
                display.gate.menu_open = false;
            }
            self.republish(&mut inner, true);
        } else {
            for display in &mut inner.displays {
                display.gate.manual_hidden = false;
                display.gate.auto_hidden = false;
                display.gate.deadline = None;
            }
            self.republish(&mut inner, false);
        }
        shown_inner(&inner)
    }

    /// Whether at least one selected display with content is effectively visible.
    pub(crate) fn shown(&self) -> bool {
        let inner = lock(&self.inner);
        shown_inner(&inner)
    }

    /// Re-run visibility presentation with the current row, windows and geometry.
    fn republish(&self, inner: &mut Inner, close_menus: bool) {
        let row = Arc::new(inner.row.clone());
        let windows = inner.windows.clone();
        let geometry = inner.geometry;
        let content = inner.content;
        self.sync_visibility(inner, row, windows, geometry, content, close_menus, false);
    }

    /// Build the row from the newest pins and windows, lay it out and hand it to every surface.
    ///
    /// The caller holds the guard across the whole push, which is what serialises the two
    /// publishers: the watcher and the stream each lock once, so the state a push stores is
    /// exactly the state its handles were given and an older row can never land after a newer
    /// one. Holding it across the handle calls is safe because none of them re-enters the hub or
    /// waits on the compositor: `update_if` and the menus' `update` queue a closure for the event
    /// loop, and the resize, zone, backdrop and show/hide calls only set the core's pending state
    /// and wake it.
    ///
    /// Returns whether the row differs from the one last published; that flag and `close_menus`
    /// decide when the menus close.
    fn push(&self, inner: &mut Inner, close_menus: bool) -> bool {
        let mut row = inner.pinned.clone();
        row.extend(running::running(
            &mut inner.catalog,
            &inner.pinned,
            &inner.windows,
            &inner.config.special,
        ));
        let lay = layout(&inner.config, row.len(), &inner.windows);
        let row_changed = row != inner.row;
        let config = inner.config.clone();
        let windows = inner.windows.clone();
        let geometry = lay.geometry;

        // Only a moved geometry resizes: it re-seats the pose, so it is the one key that must
        // reach the surface before the state that draws it. Zones are applied per display by
        // `sync_visibility` according to the selection and visibility state.
        if geometry != inner.geometry {
            let size = (geometry.surface_w(), geometry.window_h());
            for dock in &self.docks {
                dock.resize(size);
            }
        }
        if config.blur != inner.blur {
            let backdrop = if config.blur {
                WindowBackdrop::Blur
            } else {
                WindowBackdrop::None
            };
            for dock in &self.docks {
                dock.set_window_backdrop(backdrop);
            }
        }

        let published = Arc::new(row);
        let content = lay.shown;
        self.sync_visibility(
            inner,
            published.clone(),
            windows,
            geometry,
            content,
            close_menus,
            row_changed,
        );

        if row_changed {
            inner.row = (*published).clone();
        }
        inner.geometry = geometry;
        inner.content = content;
        inner.blur = config.blur;
        row_changed
    }

    /// Apply selection, manual/auto-hide state and the content rule to every display's handles,
    /// menus and dock state in one pass.
    #[allow(clippy::too_many_arguments)]
    fn sync_visibility(
        &self,
        inner: &mut Inner,
        row: Arc<Vec<Entry>>,
        windows: Vec<Window>,
        geometry: Geometry,
        content: bool,
        close_menus: bool,
        row_changed: bool,
    ) {
        let config = inner.config.clone();
        let zone = (geometry.pill_h() + geometry.bottom_gap) as u32;
        let mut warnings = Vec::new();
        let mut close_flags = Vec::with_capacity(inner.displays.len());
        for index in 0..inner.displays.len() {
            let display = &mut inner.displays[index];
            display.selected = config.monitors.matches(display.name.as_deref(), &mut warnings);
            display.content = content;
            let selected_content = display.selected && content;
            display.gate.resync(config.auto_hide.enabled, selected_content);
            let mapped = selected_content && !display.gate.manual_hidden;
            if !mapped {
                display.gate.pointer_inside = false;
                display.gate.menu_open = false;
            }
            let visible = mapped && !display.gate.auto_hidden;
            let desired = Applied {
                shown: mapped,
                zone: if visible { Some(zone) } else { None },
            };
            let previous = display.applied;
            display.applied = Some(desired);
            if let Some(dock) = self.docks.get(index) {
                let show_changed = previous.map(|applied| applied.shown) != Some(desired.shown);
                let zone_changed = previous.map(|applied| applied.zone) != Some(desired.zone);
                if show_changed {
                    if zone_changed {
                        dock.set_exclusive_zone(rune_zone(desired.zone));
                    }
                    if desired.shown {
                        dock.show();
                    } else {
                        dock.hide();
                    }
                } else if zone_changed {
                    dock.set_exclusive_zone(rune_zone(desired.zone));
                }
            }
            close_flags.push(!mapped);
        }
        if warnings != inner.selection_warnings {
            for warning in &warnings {
                eprintln!("omn-dock: {warning}");
            }
            inner.selection_warnings = warnings;
        }

        // The menu follows a focus mark through `on_windows`; every other change — a row that
        // moved, a hidden display, a reload or the caller's own reason — closes it.
        let close_all = row_changed || close_menus || !content;
        let menu_theme = config.theme;
        let menu_glass = config.glass;
        for (index, menu) in self.menus.iter().enumerate() {
            let windows = windows.clone();
            menu.update(move |m, _| {
                m.on_windows(&windows);
                m.set_appearance(menu_theme, menu_glass);
            });
            if close_all || close_flags.get(index).copied().unwrap_or(true) {
                menu.update(|m, _| m.close());
            }
        }

        for (index, dock) in self.docks.iter().enumerate() {
            let Some(display) = inner.displays.get(index) else {
                continue;
            };
            let auto_hidden = display.gate.auto_hidden;
            let poll_needed = config.auto_hide.enabled
                && display.selected
                && display.content
                && !display.gate.manual_hidden
                && !auto_hidden;
            let config = config.clone();
            let row = row.clone();
            let windows = windows.clone();
            // One closure for both setters: `update_if` commits the frame only when the closure
            // returns true, so the dock's keys, row and visibility cannot land in two frames.
            dock.update_if(move |s, tx| {
                let mut changed = s.set_config(&config);
                if s.set_state(row, windows, geometry) {
                    changed = true;
                }
                if s.set_auto_hidden(auto_hidden) {
                    changed = true;
                }
                if poll_needed {
                    tx.request_poll();
                }
                changed
            });
        }
    }
}

impl Link for Hub {
    fn pointer(&self, index: usize, inside: bool) {
        let mut inner = lock(&self.inner);
        if let Some(display) = inner.displays.get_mut(index) {
            if inside {
                display.gate.enter_band();
            } else {
                display.gate.leave_band();
            }
        }
    }

    fn menu(&self, index: usize, open: bool) {
        let mut inner = lock(&self.inner);
        if let Some(display) = inner.displays.get_mut(index) {
            display.gate.menu(open);
        }
    }

    fn reveal(&self, index: usize, inside_band: bool) -> bool {
        let mut inner = lock(&self.inner);
        let config = inner.config.clone();
        let geometry = inner.geometry;
        let Some(display) = inner.displays.get_mut(index) else {
            return false;
        };
        if !config.auto_hide.enabled {
            display.gate.clear_auto();
            return false;
        }
        let selected_content = display.selected && display.content;
        if !display.gate.reveal(selected_content, inside_band) {
            return false;
        }
        let zone = (geometry.pill_h() + geometry.bottom_gap) as u32;
        if let Some(dock) = self.docks.get(index) {
            dock.set_exclusive_zone(ExclusiveZone::Reserve(zone));
        }
        if let Some(applied) = display.applied.as_mut() {
            applied.zone = Some(zone);
        } else {
            display.applied = Some(Applied {
                shown: true,
                zone: Some(zone),
            });
        }
        true
    }

    fn poll_display(&self, index: usize, now: f64) -> PollOutcome {
        let mut inner = lock(&self.inner);
        let config = inner.config.clone();
        let geometry = inner.geometry;
        let Some(display) = inner.displays.get_mut(index) else {
            return PollOutcome::default();
        };
        let selected_content = display.selected && display.content;
        let changed = display.gate.tick(
            now,
            config.auto_hide.enabled,
            config.auto_hide.delay as f64,
            selected_content,
        );
        let auto_hidden = display.gate.auto_hidden;
        let deadline = if auto_hidden {
            None
        } else {
            display.gate.deadline
        };
        if changed {
            let mapped = selected_content && !display.gate.manual_hidden;
            let zone = if mapped && !auto_hidden {
                Some((geometry.pill_h() + geometry.bottom_gap) as u32)
            } else {
                None
            };
            if let Some(dock) = self.docks.get(index) {
                dock.set_exclusive_zone(rune_zone(zone));
            }
            if let Some(applied) = display.applied.as_mut() {
                applied.shown = mapped;
                applied.zone = zone;
            } else {
                display.applied = Some(Applied {
                    shown: mapped,
                    zone,
                });
            }
        }
        PollOutcome {
            changed,
            auto_hidden,
            deadline,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::apps::{self, Pin};
    use crate::dock::config::{AutoHide, Config};

    fn pins(n: usize) -> Vec<Pin> {
        (0..n)
            .map(|index| Pin {
                id: format!("fixture-{index}"),
                cmd: None,
            })
            .collect()
    }

    fn window(id: &str, app_id: &str) -> crate::wm::Window {
        crate::wm::Window {
            id: id.to_owned(),
            app_id: app_id.to_owned(),
            title: format!("Window {id}"),
            focused: false,
            urgent: false,
            output: None,
        }
    }

    #[test]
    fn the_pins_width_is_known_before_their_resolution_lands() {
        let config = Config {
            pinned: pins(5),
            ..Config::default()
        };
        let empty = layout(&config, 0, &[]);
        assert!(empty.shown);
        assert_eq!(empty.geometry.items, 5);
        assert_eq!(empty.geometry, config.geometry());
    }

    #[test]
    fn a_running_app_widens_and_a_closed_one_narrows_the_surface() {
        let config = Config {
            pinned: pins(2),
            tooltip: false,
            ..Config::default()
        };
        let two = layout(&config, 2, &[]);
        assert!(two.shown);
        let three = layout(
            &config,
            3,
            &[window("1", "a"), window("2", "b"), window("3", "c")],
        );
        assert!(three.shown);
        assert!(three.geometry.surface_w() > two.geometry.surface_w());
        let one = layout(&config, 1, &[window("1", "a")]);
        assert!(one.shown);
        assert!(one.geometry.surface_w() < three.geometry.surface_w());
    }


    #[test]
    fn a_lone_settings_window_shows_the_dock_without_a_phantom_app_slot() {
        let lay = layout(&Config::default(), 0, &[window("1", "omn-settings")]);
        assert!(lay.shown, "the settings window is content");
        assert_eq!(lay.geometry.items, 0, "no phantom app slot beside the cog");
        assert_eq!(lay.geometry.pinned, 0);
    }

    #[test]
    fn the_dock_hides_only_with_neither_a_pin_nor_a_window() {
        assert!(!layout(&Config::default(), 0, &[]).shown);
        assert!(layout(&Config::default(), 1, &[window("1", "other")]).shown);
        assert!(
            layout(
                &Config {
                    pinned: pins(1),
                    ..Config::default()
                },
                1,
                &[]
            )
            .shown
        );
    }

    #[test]
    fn a_one_item_row_is_the_same_legal_size_as_the_hidden_surface() {
        let hidden = layout(&Config::default(), 0, &[]);
        assert!(!hidden.shown);
        assert_eq!(hidden.geometry.items, crate::dock::layout::ITEMS_MIN);
        let one = layout(
            &Config {
                pinned: pins(1),
                ..Config::default()
            },
            1,
            &[],
        );
        assert_eq!(one.geometry.surface_w(), hidden.geometry.surface_w());
        let two = layout(
            &Config {
                pinned: pins(2),
                ..Config::default()
            },
            2,
            &[],
        );
        assert!(two.geometry.surface_w() > hidden.geometry.surface_w());
        assert!(two.geometry.pill_h() >= hidden.geometry.pill_h());
    }

    /// A hub over a catalog that searches no directories, so no push in a test reads this
    /// machine's `.desktop` files: every app id is a cached miss and takes the fallback glyph.
    fn hub_with_names(config: &Config, names: Vec<Option<String>>) -> Arc<Hub> {
        let catalog = Catalog::new(
            Vec::new(),
            crate::apps::icons::Roots {
                data_home: None,
                data_dirs: Vec::new(),
                home: None,
                config_home: None,
                gsettings_theme: None,
            },
        );
        Hub::with_catalog(Vec::new(), Vec::new(), names, config.clone(), catalog)
    }

    fn hub_with(config: &Config) -> Arc<Hub> {
        hub_with_names(config, vec![Some("DP-1".to_owned())])
    }

    #[test]
    fn a_new_hub_shows_a_pinned_dock_and_keeps_an_empty_one_hidden() {
        let config = Config {
            pinned: pins(3),
            ..Config::default()
        };
        // `new` reads the environment for its catalog but scans nothing until a window resolves.
        let hub = Hub::with_catalog(Vec::new(), Vec::new(), Vec::new(), config.clone(), Catalog::new(
            Vec::new(),
            crate::apps::icons::Roots {
                data_home: None,
                data_dirs: Vec::new(),
                home: None,
                config_home: None,
                gsettings_theme: None,
            },
        ));
        {
            let inner = lock(&hub.inner);
            assert!(inner.row.is_empty(), "no pin has resolved yet");
            assert!(inner.content, "the pin count is content");
            assert_eq!(inner.geometry, layout(&config, 0, &[]).geometry);
            assert_eq!(inner.geometry.items, 3, "the pin count is the width");
            assert_eq!(inner.blur, config.blur);
        }

        let empty = hub_with_names(&Config::default(), vec![Some("DP-1".to_owned())]);
        let inner = lock(&empty.inner);
        assert!(!inner.content, "no pin and no window");
        assert!(!inner.displays[0].gate.visible(inner.displays[0].selected && inner.content));
        assert_eq!(
            inner.displays[0].applied,
            Some(Applied {
                shown: false,
                zone: None
            })
        );
    }

    #[test]
    fn an_empty_hub_shows_and_hides_again_as_windows_come_and_go() {
        let hub = hub_with(&Config::default());
        assert!(!hub.shown(), "no pin and no window, so hidden");
        assert!(hub.set_windows(vec![window("1", "fixture-elsewhere")]));
        assert!(hub.shown(), "the first window shows it");
        assert!(hub.set_windows(Vec::new()));
        assert!(!hub.shown(), "the last window hides it again");
    }

    #[test]
    fn a_pin_list_publishes_its_entries_and_a_repeat_publishes_nothing() {
        let config = Config {
            pinned: pins(2),
            ..Config::default()
        };
        let hub = hub_with(&config);
        let entries = (*apps::fixtures::apps(2)).clone();
        assert!(
            hub.set_pins(entries.clone(), &config),
            "the row went from empty to two"
        );
        {
            let inner = lock(&hub.inner);
            assert_eq!(inner.row, entries);
            assert!(inner.content);
            assert_eq!(inner.geometry.items, 2);
        }
        assert!(hub.shown());
        assert!(
            !hub.set_pins(entries, &config),
            "the same row and settings publish nothing new"
        );
    }

    #[test]
    fn a_running_window_is_appended_after_the_pins_until_it_closes() {
        let config = Config {
            pinned: pins(1),
            ..Config::default()
        };
        let hub = hub_with(&config);
        let entries = (*apps::fixtures::apps(1)).clone();
        hub.set_pins(entries, &config);
        assert!(hub.set_windows(vec![window("1", "fixture-elsewhere")]));
        {
            let inner = lock(&hub.inner);
            assert_eq!(inner.row.len(), 2);
            assert_eq!(inner.row[1].id, "fixture-elsewhere");
            assert!(!inner.row[1].pinned, "the running app is not a pin");
            assert_eq!(
                inner.geometry.items, 2,
                "the running row widens the surface"
            );
            assert!(inner.content);
        }
        assert!(hub.set_windows(Vec::new()), "the running row went away");
        {
            let inner = lock(&hub.inner);
            assert_eq!(inner.row.len(), 1, "the pin stays");
            assert_eq!(inner.geometry.items, 1, "the surface narrows back");
        }
    }

    #[test]
    fn a_window_that_a_pin_owns_adds_no_row() {
        let config = Config {
            pinned: pins(1),
            ..Config::default()
        };
        let hub = hub_with(&config);
        // The fixture entry's id is `fixture-a`, whatever `pinnedApps` says.
        let entries = (*apps::fixtures::apps(1)).clone();
        hub.set_pins(entries.clone(), &config);
        assert!(
            !hub.set_windows(vec![window("1", "fixture-a")]),
            "the join, not the id list, decides"
        );
        assert_eq!(lock(&hub.inner).row, entries);
    }

    #[test]
    fn a_changed_special_icon_clears_the_running_cache_and_another_key_keeps_it() {
        let config = Config::default();
        let hub = hub_with(&config);
        hub.set_windows(vec![window("1", "fixture-nowhere")]);
        assert_eq!(lock(&hub.inner).catalog.len(), 1, "the miss is cached");
        hub.set_windows(Vec::new());
        assert_eq!(
            lock(&hub.inner).catalog.len(),
            1,
            "an empty window list keeps the cache"
        );

        let mut special = BTreeMap::new();
        special.insert("fixture-nowhere".to_owned(), "fixture-icon".to_owned());
        hub.set_config(&Config {
            special,
            ..Config::default()
        });
        assert_eq!(
            lock(&hub.inner).catalog.len(),
            0,
            "a `specialIcon` edit re-resolves its icons"
        );

        // The control: a reload that leaves the icon map alone keeps the cache.
        let hub = hub_with(&config);
        hub.set_windows(vec![window("1", "fixture-nowhere")]);
        hub.set_windows(Vec::new());
        hub.set_config(&Config {
            dots: false,
            ..Config::default()
        });
        assert_eq!(lock(&hub.inner).catalog.len(), 1);
    }

    // --- visibility, auto-hide and monitor masking -----------------------------------------

    fn pinned_config(auto_hide: AutoHide) -> Config {
        Config {
            pinned: pins(1),
            auto_hide,
            ..Config::default()
        }
    }

    fn hub_with_pins(names: Vec<Option<String>>, config: &Config) -> Arc<Hub> {
        let hub = hub_with_names(config, names);
        let entries = (*apps::fixtures::apps(1)).clone();
        hub.set_pins(entries, config);
        hub
    }

    #[test]
    fn manual_hide_and_show_apply_to_every_display_and_keep_auto_hide_state() {
        let config = pinned_config(AutoHide::default());
        let hub = hub_with_pins(
            vec![Some("DP-1".to_owned()), Some("HDMI-A-1".to_owned())],
            &config,
        );
        assert!(hub.shown());
        hub.hide();
        assert!(!hub.shown());
        {
            let inner = lock(&hub.inner);
            for display in &inner.displays {
                assert!(display.gate.manual_hidden);
                assert_eq!(
                    display.applied,
                    Some(Applied {
                        shown: false,
                        zone: None
                    })
                );
            }
        }
        // `hide` is independent of auto-hide: showing clears both flags and restores the zone.
        let auto = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        hub.set_config(&auto);
        hub.hide();
        hub.show();
        assert!(hub.shown());
        let inner = lock(&hub.inner);
        for display in &inner.displays {
            assert!(!display.gate.manual_hidden);
            assert!(!display.gate.auto_hidden);
            assert!(display.applied.as_ref().unwrap().shown);
            assert!(display.applied.as_ref().unwrap().zone.is_some());
        }
    }

    #[test]
    fn toggle_hides_all_when_any_display_is_visible_and_shows_all_when_none_is() {
        let config = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        let hub = hub_with_pins(
            vec![Some("DP-1".to_owned()), Some("HDMI-A-1".to_owned())],
            &config,
        );
        // Expire both displays except the one whose pointer is inside.
        assert!(!hub.poll_display(0, 0.0).changed);
        assert!(!hub.poll_display(1, 0.0).changed);
        hub.pointer(0, true);
        assert!(!hub.poll_display(0, 1.0).changed, "inside band stays visible");
        assert!(hub.poll_display(1, 1.0).changed);
        assert!(hub.shown(), "display 0 is still visible under the pointer");
        assert!(!hub.toggle(), "any visible hides all");
        assert!(!hub.shown());
        assert!(!hub.poll_display(0, 2.0).changed, "manual hide stops the timer");
        assert!(!hub.poll_display(1, 2.0).changed);
        assert!(hub.toggle(), "none visible shows all");
        assert!(hub.shown());
    }

    #[test]
    fn auto_hide_uses_a_uniform_deadline_and_reveal_restores_the_zone() {
        let config = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        let hub = hub_with_pins(vec![Some("DP-1".to_owned())], &config);
        let first = hub.poll_display(0, 1.0);
        assert!(!first.changed);
        assert_eq!(first.deadline, Some(1.5));
        assert!(!hub.poll_display(0, 1.49).changed);
        let expired = hub.poll_display(0, 1.5);
        assert!(expired.changed);
        assert!(expired.auto_hidden);
        assert!(!hub.shown());
        {
            let inner = lock(&hub.inner);
            assert_eq!(
                inner.displays[0].applied,
                Some(Applied {
                    shown: true,
                    zone: None
                }),
                "the surface stays mapped transparent while auto-hidden"
            );
        }
        assert!(hub.reveal(0, true));
        assert!(hub.shown());
        {
            let inner = lock(&hub.inner);
            assert!(inner.displays[0].applied.unwrap().zone.is_some());
        }
        // The reveal put the pointer inside the band, so no deadline runs until it leaves.
        let inside = hub.poll_display(0, 2.0);
        assert_eq!(inside.deadline, None);
        assert!(!inside.auto_hidden);
    }

    #[test]
    fn pointer_inside_and_menu_open_freeze_the_deadline() {
        let config = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        let hub = hub_with_pins(vec![Some("DP-1".to_owned())], &config);
        hub.pointer(0, true);
        assert_eq!(hub.poll_display(0, 0.0).deadline, None);
        hub.pointer(0, false);
        assert_eq!(hub.poll_display(0, 0.0).deadline, Some(0.5));
        hub.menu(0, true);
        assert_eq!(hub.poll_display(0, 0.49).deadline, None);
        assert!(!hub.poll_display(0, 10.0).auto_hidden);
        hub.menu(0, false);
        let restarted = hub.poll_display(0, 10.0);
        assert_eq!(restarted.deadline, Some(10.5));
        assert!(hub.poll_display(0, 10.5).auto_hidden);
    }

    #[test]
    fn disabling_auto_hide_clears_pending_and_auto_hidden_state_immediately() {
        let config = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        let hub = hub_with_pins(vec![Some("DP-1".to_owned())], &config);
        hub.poll_display(0, 0.0);
        hub.set_config(&pinned_config(AutoHide::default()));
        {
            let inner = lock(&hub.inner);
            assert_eq!(inner.displays[0].gate.deadline, None);
            assert!(!inner.displays[0].gate.auto_hidden);
        }
        let hidden_config = Config {
            pinned: pins(1),
            auto_hide: AutoHide {
                enabled: true,
                delay: 0.0,
            },
            ..Config::default()
        };
        hub.set_config(&hidden_config);
        assert!(hub.poll_display(0, 1.0).auto_hidden);
        assert!(!hub.shown());
        hub.set_config(&Config {
            pinned: pins(1),
            ..Config::default()
        });
        assert!(hub.shown(), "disabling clears auto_hidden and restores the dock");
    }

    #[test]
    fn manual_hide_stops_the_timer_and_reveal_does_nothing_while_hidden() {
        let config = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        let hub = hub_with_pins(vec![Some("DP-1".to_owned())], &config);
        hub.poll_display(0, 0.0);
        hub.hide();
        let outcome = hub.poll_display(0, 1.0);
        assert!(!outcome.changed);
        assert_eq!(outcome.deadline, None);
        assert!(!hub.reveal(0, true));
        assert!(!hub.shown());
        hub.show();
        assert!(hub.poll_display(0, 2.0).deadline.is_some());
    }

    #[test]
    fn monitor_selection_masks_overlays_without_losing_manual_or_auto_state() {
        let config = pinned_config(AutoHide {
            enabled: true,
            delay: 0.5,
        });
        let hub = hub_with_pins(
            vec![Some("DP-1".to_owned()), Some("HDMI-A-1".to_owned())],
            &config,
        );
        let selected = Config {
            monitors: omn_config::Monitors {
                mode: omn_config::Mode::Selected,
                selected: vec!["HDMI-A-1".to_owned()],
            },
            ..config.clone()
        };
        hub.set_config(&selected);
        {
            let inner = lock(&hub.inner);
            assert!(!inner.displays[0].selected);
            assert_eq!(
                inner.displays[0].applied,
                Some(Applied {
                    shown: false,
                    zone: None
                })
            );
            assert!(inner.displays[1].selected);
            assert!(inner.displays[1].applied.unwrap().shown);
        }
        assert!(hub.shown());
        // Expire the selected display, then hide it manually: both flags hold across a reselect.
        hub.poll_display(1, 0.0);
        assert!(hub.poll_display(1, 0.5).auto_hidden);
        hub.hide();
        let all = Config {
            monitors: omn_config::Monitors::default(),
            ..config.clone()
        };
        hub.set_config(&all);
        assert!(!hub.shown(), "manual hide survives the reselection");
        {
            let inner = lock(&hub.inner);
            assert!(inner.displays[0].gate.manual_hidden);
            assert!(inner.displays[1].gate.auto_hidden, "auto state preserved");
        }
        hub.show();
        assert!(hub.shown(), "show clears both on all selected content displays");
    }

    #[test]
    fn an_unselected_display_does_not_count_for_status() {
        let config = Config {
            pinned: pins(1),
            monitors: omn_config::Monitors {
                mode: omn_config::Mode::Selected,
                selected: vec!["DP-1".to_owned()],
            },
            ..Config::default()
        };
        let hub = hub_with_pins(
            vec![Some("DP-1".to_owned()), Some("HDMI-A-1".to_owned())],
            &config,
        );
        assert!(hub.shown());
        let inner = lock(&hub.inner);
        assert_eq!(
            inner.displays[1].applied,
            Some(Applied {
                shown: false,
                zone: None
            })
        );
    }

    #[test]
    fn selected_mode_with_no_connected_name_hides_every_display() {
        let config = Config {
            pinned: pins(1),
            monitors: omn_config::Monitors {
                mode: omn_config::Mode::Selected,
                selected: vec!["DP-9".to_owned()],
            },
            ..Config::default()
        };
        let hub = hub_with_pins(vec![Some("DP-1".to_owned())], &config);
        assert!(!hub.shown());
        let inner = lock(&hub.inner);
        assert_eq!(
            inner.displays[0].applied,
            Some(Applied {
                shown: false,
                zone: None
            })
        );
    }

    #[test]
    fn a_new_window_restarts_the_deadline_after_content_appears() {
        let config = Config {
            auto_hide: AutoHide {
                enabled: true,
                delay: 0.5,
            },
            ..Config::default()
        };
        let hub = hub_with_names(&config, vec![Some("DP-1".to_owned())]);
        assert!(!hub.shown());
        assert_eq!(hub.poll_display(0, 0.0).deadline, None);
        hub.set_windows(vec![window("1", "fixture-elsewhere")]);
        assert!(hub.shown());
        let outcome = hub.poll_display(0, 1.0);
        assert_eq!(outcome.deadline, Some(1.5));
        assert!(hub.poll_display(0, 1.5).auto_hidden);
    }
}
