//! The row hub: pins plus the compositor's windows, published to every dock and menu once.
//!
//! [`layout`] is pure: it turns a configuration, the row's length and the window list into the
//! geometry the surfaces take and whether the dock has anything to draw. [`Hub`] owns the dynamic
//! state — the settings, the resolved pins, the windows, the published row, the geometry and the
//! blur — behind one lock, so the watcher thread and the stream thread can never publish a row
//! built from an older input after a newer one.
//!
//! Nothing here runs on a frame, an input or an animation: a push is a watcher or stream event.
//! It may resolve `.desktop` entries through [`Catalog`], and every overlay call it makes only
//! queues work for the event loop.

use std::sync::{Arc, Mutex, MutexGuard};

use rune::{ExclusiveZone, OverlayHandle, WindowBackdrop};

use crate::apps::Entry;
use crate::apps::running::{self, Catalog};
use crate::dock::Dock;
use crate::dock::config::Config;
use crate::dock::layout::Geometry;
use crate::dock::menu::Menu;
use crate::wm::Window;

/// What one push decides: the geometry the surfaces take and whether the dock is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    geometry: Geometry,
    shown: bool,
}

/// The geometry and visibility a configuration, a row length and a window list ask for.
///
/// The pin count sets the width before the watcher's first resolution lands, and the row length
/// can only widen it from there: a running app that closed narrows the surface back. The one-item
/// floor keeps every size legal while the dock is hidden — a hidden dock may have no surface at
/// all — and the push resizes it before the show that makes one.
pub(crate) fn layout(config: &Config, row_len: usize, windows: &[Window]) -> Layout {
    let items = config
        .pinned
        .len()
        .max(row_len)
        .max(crate::dock::layout::ITEMS_MIN);
    Layout {
        geometry: config.geometry().with_items(items),
        shown: !config.pinned.is_empty() || !windows.is_empty(),
    }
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
    /// Whether the docks were last shown, or `None` before the first push. The first push applies
    /// show or hide exactly once, so a dock that starts hidden is never left to a prewarmed
    /// surface. Whether that surface exists at all is the spec's `prewarm` (see
    /// `runtime::overlay`): one that starts empty is not prewarmed.
    shown: Option<bool>,
    /// The backdrop the docks were last given.
    blur: bool,
    /// The running row's one-scan-per-app-id cache, dropped when `specialIcon` changes.
    catalog: Catalog,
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

impl Hub {
    /// The hub for every display's handles, starting from `config`.
    ///
    /// It builds the catalog from the environment but resolves nothing: the pin count alone sets
    /// the first geometry, and the watcher's first `set_pins` fills the row. The one push here is
    /// what applies the start-up visibility — a pinned dock shows, an empty one starts and stays
    /// hidden without a surface — so the surfaces are created without deciding it themselves.
    pub(crate) fn new(
        docks: Vec<OverlayHandle<Dock>>,
        menus: Vec<OverlayHandle<Menu>>,
        config: Config,
    ) -> Arc<Self> {
        Self::with_catalog(docks, menus, config, Catalog::from_env())
    }

    /// [`Self::new`] over a caller's catalog. The tests pass one that searches no directories, so
    /// no push in them scans the machine's `.desktop` files.
    fn with_catalog(
        docks: Vec<OverlayHandle<Dock>>,
        menus: Vec<OverlayHandle<Menu>>,
        config: Config,
        catalog: Catalog,
    ) -> Arc<Self> {
        let geometry = layout(&config, 0, &[]).geometry;
        let blur = config.blur;
        let hub = Self {
            docks,
            menus,
            inner: Mutex::new(Inner {
                config,
                pinned: Vec::new(),
                windows: Vec::new(),
                row: Vec::new(),
                geometry,
                // Unknown until the first push, so that push always applies the visibility
                // instead of trusting a surface that was never shown.
                shown: None,
                blur,
                catalog,
            }),
        };
        {
            let mut inner = lock(&hub.inner);
            hub.push(&mut inner, false);
        }
        Arc::new(hub)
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
        store_config(&mut inner, config);
        self.push(&mut inner, true)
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
        // reach the surface before the state that draws it.
        if geometry != inner.geometry {
            let size = (geometry.surface_w(), geometry.window_h());
            let zone = (geometry.pill_h() + geometry.bottom_gap) as u32;
            for dock in &self.docks {
                dock.resize(size);
                dock.set_exclusive_zone(ExclusiveZone::Reserve(zone));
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
        for dock in &self.docks {
            let config = config.clone();
            let row = published.clone();
            let windows = windows.clone();
            // One closure for both setters: `update_if` commits the frame only when the closure
            // returns true, so the dock's keys and its row cannot land in two different frames.
            dock.update_if(move |s, _| {
                let config_changed = s.set_config(&config);
                let state_changed = s.set_state(row, windows, geometry);
                config_changed || state_changed
            });
        }
        if Some(lay.shown) != inner.shown {
            if lay.shown {
                for dock in &self.docks {
                    dock.show();
                }
            } else {
                for dock in &self.docks {
                    dock.hide();
                }
            }
        }

        // The menu follows a focus mark through `on_windows`; every other change — a row that
        // moved, a hidden dock, or the caller's own reason — closes it.
        for menu in &self.menus {
            let windows = windows.clone();
            menu.update(move |m, _| m.on_windows(&windows));
        }
        if row_changed || !lay.shown || close_menus {
            for menu in &self.menus {
                menu.update(|m, _| m.close());
            }
        }

        if row_changed {
            inner.row = (*published).clone();
        }
        inner.geometry = geometry;
        inner.shown = Some(lay.shown);
        inner.blur = config.blur;
        row_changed
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use super::*;
    use crate::apps::{self, Pin};
    use crate::dock::config::Config;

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
    fn hub_with(config: &Config) -> Arc<Hub> {
        let catalog = Catalog::new(
            Vec::new(),
            crate::apps::icons::Roots {
                data_home: None,
                data_dirs: Vec::new(),
                home: None,
                config_home: None,
            },
        );
        Hub::with_catalog(Vec::new(), Vec::new(), config.clone(), catalog)
    }

    #[test]
    fn a_new_hub_shows_a_pinned_dock_and_keeps_an_empty_one_hidden() {
        let config = Config {
            pinned: pins(3),
            ..Config::default()
        };
        // `new` reads the environment for its catalog but scans nothing until a window resolves.
        let hub = Hub::new(Vec::new(), Vec::new(), config.clone());
        {
            let inner = lock(&hub.inner);
            assert!(inner.row.is_empty(), "no pin has resolved yet");
            assert_eq!(
                inner.shown,
                Some(true),
                "the first push shows a pinned dock"
            );
            assert_eq!(inner.geometry, layout(&config, 0, &[]).geometry);
            assert_eq!(inner.geometry.items, 3, "the pin count is the width");
            assert_eq!(inner.blur, config.blur);
        }

        let empty = Hub::new(Vec::new(), Vec::new(), Config::default());
        assert_eq!(
            lock(&empty.inner).shown,
            Some(false),
            "and hides an empty one"
        );
    }

    #[test]
    fn an_empty_hub_shows_and_hides_again_as_windows_come_and_go() {
        let hub = hub_with(&Config::default());
        assert_eq!(
            lock(&hub.inner).shown,
            Some(false),
            "no pin and no window, so hidden"
        );
        assert!(hub.set_windows(vec![window("1", "fixture-elsewhere")]));
        assert_eq!(
            lock(&hub.inner).shown,
            Some(true),
            "the first window shows it"
        );
        assert!(hub.set_windows(Vec::new()));
        assert_eq!(
            lock(&hub.inner).shown,
            Some(false),
            "the last window hides it again"
        );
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
            assert_eq!(inner.shown, Some(true));
            assert_eq!(inner.geometry.items, 2);
        }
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
            assert_eq!(inner.shown, Some(true));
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
}
