//! The dock's state and drawing.

use std::sync::Arc;
use std::time::Duration;

use rune::{Live, OverlayHandle, Tx};

pub(crate) mod config;
pub(crate) mod icons;
pub(crate) mod layout;
pub(crate) mod menu;
pub(crate) mod previews;
mod settings_icon;
pub(crate) mod theme;
pub(crate) mod view;

mod bubble;

use omn_config::SurfaceEffects;

use self::icons::Icons;
use self::theme::Theme;

#[cfg(test)]
mod motion_tests;
#[cfg(test)]
mod tests;

use crate::apps;
use crate::apps::launch;
use crate::visibility::{DockLink, Link};
use crate::wm;
use layout::{Geometry, Pose};

/// How the curve moves the row. A is the full macOS-like magnification (icons spread and the
/// pill widens); B keeps every icon on its rest slot and only scales it in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Magnify {
    Full,
    InPlace,
}

/// What the full row is anchored to while the pointer is inside.
///
/// [`Center`](Self::Center) is the step-2 behaviour: the pill widens symmetrically around the
/// display's centre and both ends spread. [`Pointer`](Self::Pointer) is the macOS behaviour: the
/// rest point under the pointer keeps its screen position, so the near side grows and the far
/// side contracts when the bell is truncated at an end. The pointer mode has no ambient expansion
/// (`1.0`); only the bell grows, and the rest row is the same in both modes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Anchor {
    /// The row is centred on the surface (the current default).
    #[default]
    Center,
    /// The row is anchored to the pointer's rest position.
    Pointer,
}

impl Anchor {
    /// The ambient growth this anchor uses: AGS's 1.12 when centred, none when pointer-anchored.
    pub(crate) fn ambient(self) -> f32 {
        match self {
            Self::Center => layout::EXPANSION,
            Self::Pointer => 1.0,
        }
    }
}

/// The entry easing: 150 ms `EASE_OUT` (`cubic-bezier(0, 0, .58, 1)`), which reaches 90 % at
/// 111 ms and 99 % at 139 ms. On live 30-app runs at 60 Hz the row crossed 90 % after 6–7 frames
/// (100–117 ms) and 99 % after 7–8 frames (117–150 ms); the nested 344 ms expansion settles
/// later. Measured with a real pointer in `design/2026-12-26-dock-30-apps.md`.
pub(crate) fn anim_in() -> rune::Anim {
    rune::Anim::new(rune::Curve::tween(ENTRY_SECONDS, rune::Easing::EASE_OUT))
}

/// The entry duration, shared by the centred row's tweens and the pointer row's single gain.
pub(crate) const ENTRY_SECONDS: f32 = 0.150;

/// The exit timings, one per dock so a test can pin a different set from the live one.
///
/// Rune's `Rect` binding has a single animation for both directions, so the whole rest waits for
/// `exit_delay`; the row then returns with `out` and the shared expansion with `base_out`. The
/// entry is fixed at 150 ms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Timing {
    /// How long the input band stays armed and the row stays magnified after the pointer leaves.
    pub(crate) exit_delay: f32,
    /// The row's return to rest, to 99 %.
    pub(crate) out: f32,
    /// The shared 1.12 -> 1 base expansion's return to rest, to 99 %.
    pub(crate) base_out: f32,
}

impl Timing {
    /// The default exit: 120 ms of grace, then 150/200 ms to rest. Real-pointer 30-app runs
    /// measured the grace at 117-133 ms, 90 % of the descent 233-250 ms after leaving and full
    /// rest by about 300 ms (`design/2026-12-26-dock-30-apps.md`).
    pub(crate) const DEFAULT: Self = Self {
        exit_delay: 0.120,
        out: 0.150,
        base_out: 0.200,
    };

    pub(crate) fn anim_out(&self) -> rune::Anim {
        rune::Anim::new(rune::Curve::tween(self.out, rune::Easing::EASE_OUT))
    }

    pub(crate) fn anim_base_out(&self) -> rune::Anim {
        rune::Anim::new(rune::Curve::tween(self.base_out, rune::Easing::EASE_OUT))
    }

    pub(crate) fn exit_delay(&self) -> Duration {
        Duration::from_secs_f32(self.exit_delay)
    }
}

impl Default for Timing {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// The pill's drawing style from `dock.jsonc`: the white glass fill instead of the dark panel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Style {
    /// White glass instead of the dark temporary panel.
    pub(crate) glass: bool,
    /// Portable effect settings for the pill.
    pub(crate) effects: SurfaceEffects,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            glass: false,
            effects: SurfaceEffects::dock_defaults(),
        }
    }
}

/// The shared expansion's entry easing: AGS's `BASE_LERP 0.2` reaches 99 % in 344 ms. The exit
/// uses [`Timing::anim_base_out`]; only the growth is this slow.
pub(crate) fn anim_expansion() -> rune::Anim {
    rune::Anim::new(rune::Curve::tween(0.344, rune::Easing::EASE_OUT))
}

/// The input band grows instantly on entry: the pointer can flick upward onto a magnified icon
/// before the next frame, and a region that eased open would let it leave first and flicker.
pub(crate) fn anim_band() -> rune::Anim {
    rune::Anim::INSTANT
}

/// Seconds the internal sweep spends crossing the row, between the two end holds.
pub(crate) const SWEEP_SECONDS: f64 = 4.0;
/// Seconds the sweep rests on each end, so the truncated bell is part of the measurement.
pub(crate) const SWEEP_HOLD: f64 = 0.25;

/// A frozen, real pose: the values the live dock draws after a fixed time, so a headless scene
/// can paint exactly that frame. `scales` already include the shared expansion.
pub(crate) struct Capture {
    pub(crate) scales: Vec<f32>,
    pub(crate) offsets: Vec<[f32; 2]>,
    pub(crate) pill: [f32; 4],
    pub(crate) band: [f32; 4],
    pub(crate) separator: [f32; 4],
    pub(crate) settings_scale: f32,
    pub(crate) settings_offset: [f32; 2],
    pub(crate) message: Option<[f32; 4]>,
}

/// An in-flight pointer-row gain ramp. `start` is the frame clock at which `advance` first saw
/// it; until then the gain sits at `from`, so a move never snaps the row open on the event frame.
#[derive(Clone, Copy, Debug)]
struct Ramp {
    from: f32,
    to: f32,
    start: Option<f64>,
}

/// The dock's whole state. One `Live` per icon's bell, one for the shared expansion, one for the
/// pill and one for the input band, all driven by the pointer's x and the cosine curve.
///
/// The centred row tweens those `Live`s with their own springs. The pointer row instead animates
/// one global gain, [`Self::gain`], and snaps every bound value from the continuous map each
/// frame; that is why a move never starts a per-icon smoothing of its own.
pub(crate) struct Dock {
    /// Set only by the headless scene: paint a fixed opaque backdrop behind the transparent
    /// headroom so the snapshot reads without a wallpaper. The live dock leaves it clear.
    pub(crate) backdrop: bool,
    /// Every length derives from this one geometry.
    pub(crate) geometry: Geometry,
    /// Whether the row spreads and the pill widens, or icons only scale in place.
    pub(crate) mode: Magnify,
    /// What the full row is anchored to while the pointer is inside.
    pub(crate) anchor: Anchor,
    /// The pointer's x in surface points: the curve's only input. `None` rests the dock.
    pub(crate) pointer: Option<f32>,
    /// The pointer row's single animated quantity: 0 draws the rest row, 1 the settled bell.
    pub(crate) gain: f32,
    /// The continuous map's anchor while the gain is above zero. It is the last pointer x and is
    /// kept through the exit so the row contracts around where the pointer left.
    pub(crate) anchor_x: Option<f32>,
    /// The entry or exit ramp in flight, if any.
    ramp: Option<Ramp>,
    /// The exit timings this dock runs with: grace, row return and base return.
    pub(crate) timing: Timing,
    /// The pill's fill and border style.
    pub(crate) style: Style,
    /// The dark or light pill colours.
    pub(crate) theme: Theme,
    /// The separator's message when no unpinned running app is open.
    pub(crate) separator_label: String,
    /// One dot under each entry that has a window.
    pub(crate) dots: bool,
    /// The hover label is on: the geometry reserves its headroom and the view draws the name.
    // Filled from the geometry by `Dock::new` and `rebuild`, not by `set_config`, so the headroom
    // and the drawing cannot disagree.
    pub(crate) tooltip: bool,
    /// The apps in the row, left to right; an empty list draws no icons.
    pub(crate) apps: Arc<Vec<apps::Entry>>,
    /// The compositor backend, when the session has one. `None` in scenes and with no WM.
    pub(crate) wm: Option<Arc<dyn wm::Wm>>,
    /// The running windows the backend last reported. The running dots and the menu read them
    /// through [`Self::join`].
    pub(crate) windows: Vec<wm::Window>,
    /// Each entry's matching window indices, rebuilt with the row so a press never joins. The
    /// entry's slot keys the outer list; the indices point into `windows`.
    pub(crate) join: Vec<Vec<usize>>,
    /// Where a press's launch goes. `None` in scenes and tests without one, so a press only
    /// records its [`Self::last_action`].
    launcher: Option<Arc<dyn launch::Launcher>>,
    /// The decision the last press computed, whether or not the action reached its seam.
    // The tests assert on it; Task 9's menu reads it to shade the open entry.
    #[allow(dead_code)]
    pub(crate) last_action: Option<launch::Action>,
    /// Each app's decoded icon, keyed on the list, the icon size and the display scale.
    pub(crate) icons: Icons,
    /// The overlay's waker, so a decode that lands asks for the frame it appears in. Set by the
    /// runtime once the overlay exists; the scenes decode without one.
    waker: Option<rune::Waker>,
    /// The display scale the icons are decoded at.
    pub(crate) scale: f32,
    /// The display's logical size in points: a popup is placed inside it. Set by [`Self::with_display`];
    /// the menu's placement is its only reader.
    pub(crate) display_w: f32,
    pub(crate) display_h: f32,
    /// This display's window menu: its own overlay, created hidden and shown by a secondary
    /// press. The runtime installs it; the scenes and the tests leave it `None`.
    pub(crate) menu: Option<OverlayHandle<menu::Menu>>,
    /// The card is up: the row keeps the pose the card was placed over and ignores the pointer,
    /// so moving up to the card never collapses the magnification under it. The card's close
    /// resumes it through [`Self::resume`].
    pub(crate) menu_open: bool,
    /// The pointer input the open card held back: `Some(None)` for a leave, `Some(Some(x))` for a
    /// move. Only the last one matters, and the close applies it.
    deferred: Option<Option<f32>>,
    /// A frozen pose from a real exit sequence, painted verbatim by the view. Only the exit
    /// snapshots set it; the live dock and the settled scenes leave it `None`.
    pub(crate) capture: Option<Capture>,
    /// The cosine falloff per icon, before expansion.
    pub(crate) scales: Vec<Live<f32>>,
    /// The shared 1 -> 1.12 growth of every icon, with its own slower easing.
    pub(crate) expansion: Live<f32>,
    pub(crate) offsets: Vec<Live<[f32; 2]>>,
    /// Each entry's own slide in x, with no rise. The icon rides it, and the running dot and the
    /// hover label ride the very same value, so a push moves a marker and its icon through one
    /// value and the paint can never show them apart. Bound as offsets, not rects, so they take
    /// the icon's pixel snapping too.
    pub(crate) slides: Vec<Live<[f32; 2]>>,
    pub(crate) pill: Live<[f32; 4]>,
    pub(crate) band: Live<[f32; 4]>,
    /// The separator slot and its rule's live bounds.
    pub(crate) separator_rect: Live<[f32; 4]>,
    /// The settings icon's live bell scale and drawn offset.
    pub(crate) settings_scale: Live<f32>,
    pub(crate) settings_offset: Live<[f32; 2]>,
    /// The settings icon's slide in x for its running dot.
    pub(crate) settings_slide: Live<[f32; 2]>,
    /// The message slot's live bounds.
    pub(crate) message_rect: Live<[f32; 4]>,
    /// The settled separator slot, for press hit testing.
    pub(crate) separator_slot: [f32; 4],
    /// The settled settings-icon drawn square, for press hit testing.
    pub(crate) settings_slot: [f32; 4],
    /// The settled message slot when no dynamic app runs and the label is non-empty.
    pub(crate) message_slot: Option<[f32; 4]>,
    /// The rise of each icon, for the settled preview and the tests.
    pub(crate) rises: Vec<f32>,
    /// The target slot of each icon, for mapping a press to the icon it lands on.
    pub(crate) slots: Vec<[f32; 2]>,
    /// Whether Ctrl is held: the magnification is frozen at rest while left/right presses keep
    /// working on the rest slots.
    pub(crate) magnify_frozen: bool,
    /// This display's overlay handle, so the dock can take keyboard focus while the pointer is
    /// over its band. Wayland only sends keyboard modifiers to the focused surface, and Ctrl is
    /// read from `Tx::mods()` on pointer and key handlers.
    keys: Option<rune::OverlayHandle<Dock>>,
    /// Whether the dock currently asked for keyboard focus for the pointer's visit to the band.
    pointer_keys: bool,
    /// Whether the dock is auto-hidden: draw nothing except the bottom trigger strip and keep
    /// the surface mapped transparent with no exclusive zone.
    pub(crate) auto_hidden: bool,
    /// The hub link and this display's index, installed by the runtime; tests may install one.
    link: Option<DockLink>,
    /// Whether the internal sweep is driving the curve instead of the pointer.
    pub(crate) sweep: bool,
    sweep_start: Option<f64>,
    sweep_done: bool,
}

impl Dock {
    pub(crate) fn new(geometry: Geometry, mode: Magnify) -> Self {
        let pose = geometry.pose(None, mode);
        Self {
            backdrop: false,
            geometry,
            mode,
            anchor: Anchor::Center,
            pointer: None,
            gain: 0.0,
            anchor_x: None,
            ramp: None,
            timing: Timing::DEFAULT,
            style: Style::default(),
            theme: Theme::Dark,
            separator_label: String::new(),
            dots: true,
            tooltip: geometry.tooltip > 0.0,
            apps: Arc::new(Vec::new()),
            wm: None,
            windows: Vec::new(),
            join: Vec::new(),
            launcher: None,
            last_action: None,
            icons: Icons::default(),
            waker: None,
            scale: 1.0,
            display_w: 0.0,
            display_h: 0.0,
            menu: None,
            menu_open: false,
            deferred: None,
            capture: None,
            scales: pose.bell.iter().map(|s| Live::new(*s)).collect(),
            expansion: Live::new(pose.expansion),
            offsets: pose.offsets.iter().map(|o| Live::new(*o)).collect(),
            slides: pose
                .offsets
                .iter()
                .map(|o| Live::new([o[0], 0.0]))
                .collect(),
            pill: Live::new(pose.pill),
            band: Live::new(pose.band),
            separator_rect: Live::new(pose.separator),
            settings_scale: Live::new(pose.settings_bell),
            settings_offset: Live::new(pose.settings_offset),
            settings_slide: Live::new([pose.settings_offset[0], 0.0]),
            message_rect: Live::new(pose.message.unwrap_or([0.0; 4])),
            separator_slot: pose.separator,
            settings_slot: pose.settings,
            message_slot: pose.message,
            rises: pose.rises,
            slots: pose.slots,
            magnify_frozen: false,
            keys: None,
            pointer_keys: false,
            auto_hidden: false,
            link: None,
            sweep: false,
            sweep_start: None,
            sweep_done: false,
        }
    }

    /// The exit timings this dock runs with, from `dock.jsonc`.
    pub(crate) fn with_timing(mut self, timing: Timing) -> Self {
        self.timing = timing;
        self
    }

    /// The pill style this dock runs with, from `dock.jsonc`.
    pub(crate) fn with_style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }

    /// The row anchor this dock runs with, from `dock.jsonc`.
    pub(crate) fn with_anchor(mut self, anchor: Anchor) -> Self {
        self.anchor = anchor;
        self
    }

    /// The dark or light pill colours from `dock.jsonc`.
    pub(crate) fn with_theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }

    /// The separator message from `dock.jsonc`.
    pub(crate) fn with_separator_label(mut self, label: &str) -> Self {
        self.separator_label = label.to_owned();
        self
    }

    /// The apps the row draws, left to right, from the resolved `pinnedApps`. The join is built
    /// here too, so a dock the tests or a scene configures by hand carries the same cache a push
    /// would give it.
    pub(crate) fn with_apps(mut self, apps: Arc<Vec<apps::Entry>>) -> Self {
        self.apps = apps;
        self.rebuild_join();
        self
    }

    /// The display scale the icons decode at.
    pub(crate) fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// This display's menu overlay, created by the runtime beside the dock's own. Until an
    /// overlay exists the press computes the card and stops; only the state's own tests drive it
    /// without one.
    pub(crate) fn with_menu(mut self, menu: OverlayHandle<menu::Menu>) -> Self {
        self.menu = Some(menu);
        self
    }

    /// The display's logical size in points. The dock overlay is centred on the edge, so a point
    /// in the surface's own coordinates is not yet a point on the display; the menu's placement
    /// needs the display's size to say where it may sit.
    pub(crate) fn with_display(mut self, display: (f32, f32)) -> Self {
        self.display_w = display.0;
        self.display_h = display.1;
        self
    }

    /// The compositor backend this dock asks for the running windows.
    pub(crate) fn with_wm(mut self, wm: Arc<dyn wm::Wm>) -> Self {
        self.wm = Some(wm);
        self
    }

    /// Where a press's launch goes. The runtime installs the thread-backed launcher; the tests
    /// install the recording fake, and a dock without one only records [`Self::last_action`].
    pub(crate) fn with_launcher(mut self, launcher: Arc<dyn launch::Launcher>) -> Self {
        self.launcher = Some(launcher);
        self
    }

    /// Install the hub link for this display's auto-hide and pointer/menu events.
    pub(crate) fn attach_visibility(&mut self, hub: Arc<dyn Link>, index: usize) {
        self.link = Some(DockLink { hub, index });
    }

    /// Install this display's own overlay handle, so hovering the band can ask for the keyboard
    /// and read the modifiers from the compositor.
    pub(crate) fn attach_keys(&mut self, handle: rune::OverlayHandle<Dock>) {
        self.keys = Some(handle);
    }

    /// Ask for the keyboard while the pointer is over the band and give it back on leave. On
    /// Wayland a layer surface only receives `wl_keyboard.modifiers` while it has keyboard focus;
    /// `KeyPolicy::Exclusive` starts unheld, so this takes focus only for the hover and releases
    /// it when the pointer leaves, returning the keys to the window underneath.
    pub(crate) fn sync_pointer_keys(&mut self, inside: bool) {
        if self.pointer_keys == inside {
            return;
        }
        self.pointer_keys = inside;
        if let Some(handle) = &self.keys {
            if inside {
                handle.request_keys();
            } else {
                handle.release_keys();
            }
        }
    }

    /// Set the hub's auto-hide presentation for this display, returning whether it changed.
    pub(crate) fn set_auto_hidden(&mut self, hidden: bool) -> bool {
        if self.auto_hidden == hidden {
            return false;
        }
        self.auto_hidden = hidden;
        if hidden {
            self.pointer_keys = false;
        }
        true
    }

    fn notify_pointer(&self, inside: bool) {
        if let Some(link) = &self.link {
            link.hub.pointer(link.index, inside);
        }
    }

    fn notify_menu(&self, open: bool) {
        if let Some(link) = &self.link {
            link.hub.menu(link.index, open);
        }
    }

    /// Whether `x` is inside the rest pill's horizontal span, so a trigger reveal can tell whether
    /// the pointer lands in the dock band once the pill returns.
    pub(crate) fn pointer_in_band(&self, x: f32) -> bool {
        let pill = self.geometry.pill_rect();
        x >= pill[0] && x <= pill[0] + pill[2]
    }

    /// Reveal from a trigger-strip pointer event. Returns whether the hub revealed the dock.
    pub(crate) fn reveal_from_trigger(&mut self, inside_band: bool) -> bool {
        let Some(link) = &self.link else {
            return false;
        };
        let revealed = link.hub.reveal(link.index, inside_band);
        if revealed {
            self.auto_hidden = false;
        }
        revealed
    }

    /// One push for everything the row hub changes: the row's apps, the running windows and the
    /// geometry. `rebuild` re-creates the pose when the count or a measurement moved, and the join
    /// is rebuilt with the app list, so a caller cannot leave it stale. Returns whether anything
    /// visible changed, so a repeated push asks for no frame.
    pub(crate) fn set_state(
        &mut self,
        row: Arc<Vec<apps::Entry>>,
        windows: Vec<wm::Window>,
        geometry: Geometry,
    ) -> bool {
        let mut changed = false;
        if geometry != self.geometry {
            self.rebuild(geometry);
            changed = true;
        }
        if *row != *self.apps || windows != self.windows {
            self.apps = row;
            self.windows = windows;
            self.rebuild_join();
            changed = true;
        }
        if changed {
            self.load_icons();
        }
        changed
    }

    /// Replace the running windows through [`Self::set_state`], so the join can never go stale.
    /// The tests drive it; the hub writes the row and the windows in one `set_state`.
    #[allow(dead_code)]
    pub(crate) fn set_windows(&mut self, windows: Vec<wm::Window>) -> bool {
        let apps = self.apps.clone();
        let geometry = self.geometry;
        self.set_state(apps, windows, geometry)
    }

    /// Replace the geometry and the pose it derives, keeping everything a push must preserve: the
    /// backend, the row and its join, the decoded icons, the waker, the scale, the display size and
    /// the pointer. The `Live`s are re-created exactly as [`Self::new`] builds them, then settled
    /// at the current pointer, so a geometry change under a still pointer lands at once. Icons are
    /// the caller's job: the icon size may have moved with the geometry.
    pub(crate) fn rebuild(&mut self, geometry: Geometry) {
        self.geometry = geometry;
        self.tooltip = geometry.tooltip > 0.0;
        let pose = geometry.pose(None, self.mode);
        self.scales = pose.bell.iter().map(|s| Live::new(*s)).collect();
        self.expansion = Live::new(pose.expansion);
        self.offsets = pose.offsets.iter().map(|o| Live::new(*o)).collect();
        self.slides = pose
            .offsets
            .iter()
            .map(|o| Live::new([o[0], 0.0]))
            .collect();
        self.pill = Live::new(pose.pill);
        self.band = Live::new(pose.band);
        self.separator_rect = Live::new(pose.separator);
        self.settings_scale = Live::new(pose.settings_bell);
        self.settings_offset = Live::new(pose.settings_offset);
        self.settings_slide = Live::new([pose.settings_offset[0], 0.0]);
        self.message_rect = Live::new(pose.message.unwrap_or([0.0; 4]));
        self.separator_slot = pose.separator;
        self.settings_slot = pose.settings;
        self.message_slot = pose.message;
        self.rises = pose.rises;
        self.slots = pose.slots;
        self.settle(self.pointer);
    }

    /// Rebuild every entry's matching window indices from the row and the window list. The outer
    /// list follows the row, so [`Self::matching`] and [`Self::window_count`] stay aligned with it.
    fn rebuild_join(&mut self) {
        let apps = &self.apps;
        let windows = &self.windows;
        let join: Vec<Vec<usize>> = apps
            .iter()
            .map(|entry| {
                windows
                    .iter()
                    .enumerate()
                    .filter(|(_, window)| entry.matches(window))
                    .map(|(i, _)| i)
                    .collect()
            })
            .collect();
        self.join = join;
    }

    /// The running windows that join `entry`: the ones a press would focus, in window order.
    pub(crate) fn matching(&self, entry: usize) -> Vec<wm::Window> {
        self.join
            .get(entry)
            .into_iter()
            .flatten()
            .filter_map(|j| self.windows.get(*j).cloned())
            .collect()
    }

    /// How many windows join `entry`: the running dot's test.
    pub(crate) fn window_count(&self, entry: usize) -> usize {
        self.join.get(entry).map_or(0, Vec::len)
    }

    /// Whether at least one settings window is open, for the cog's running dot.
    pub(crate) fn settings_open(&self) -> bool {
        self.windows.iter().any(launch::is_settings_window)
    }

    /// Give the dock its overlay's waker and decode the current list. The runtime calls this once
    /// the overlay exists, and a decode that lands repaints through the same waker.
    pub(crate) fn setup(&mut self, waker: rune::Waker) {
        self.waker = Some(waker);
        self.load_icons();
    }

    /// Request the icons at the current size and scale. Without a waker (the scenes and the
    /// tests) this is a no-op; they call [`Self::load_icons_blocking`].
    pub(crate) fn load_icons(&mut self) {
        let Some(waker) = self.waker.clone() else {
            return;
        };
        self.icons
            .load(waker, self.scale, self.geometry.peak(), &self.apps);
    }

    /// Decode the current list before the frame, for a headless scene or a test.
    pub(crate) fn load_icons_blocking(&mut self) {
        self.icons
            .load_blocking(self.scale, self.geometry.peak(), &self.apps);
    }

    /// Apply the keys that live in the dock's state, returning whether any of them changed. The
    /// geometry and the row are not touched: the row hub's push carries those. `tooltip` is not
    /// here because it mirrors the geometry, so the rebuild that carries the headroom writes it.
    pub(crate) fn set_config(&mut self, config: &config::Config) -> bool {
        let style = Style {
            glass: config.glass,
            effects: config.effects,
        };
        let mut changed = self.timing != config.timing
            || self.style != style
            || self.theme != config.theme
            || self.dots != config.dots
            || self.separator_label != config.separator.label;
        self.timing = config.timing;
        self.style = style;
        self.theme = config.theme;
        self.dots = config.dots;
        self.separator_label = config.separator.label.clone();
        // `mode` is live: the curve's shape changes under a still pointer, so the pose is rebuilt
        // at the current geometry and pointer rather than left on the old mode.
        if self.mode != config.mode {
            self.mode = config.mode;
            let geometry = self.geometry;
            self.rebuild(geometry);
            changed = true;
        }
        changed
    }

    /// Aim every bound value at the settled pose for `pointer`; `snap` lands immediately
    /// (previews and tests), otherwise the centred row tweens and the pointer row starts its
    /// single gain ramp (the live pointer).
    pub(crate) fn aim(&mut self, pointer: Option<f32>, snap: bool) {
        self.pointer = pointer;
        if self.magnify_frozen {
            self.rest_pose_snap();
            return;
        }
        if self.anchor == Anchor::Pointer {
            // The internal sweep is a cost measurement, not a gesture: it pins the settled row.
            let snap = snap || self.sweep;
            match pointer {
                Some(x) => {
                    self.anchor_x = Some(x);
                    if snap {
                        self.gain = 1.0;
                        self.ramp = None;
                    } else if self.gain < 1.0 {
                        self.begin(1.0);
                    }
                }
                None => {
                    if snap || self.gain == 0.0 {
                        self.gain = 0.0;
                        self.ramp = None;
                        self.anchor_x = None;
                    } else {
                        // Keep the last anchor: the row contracts around where the pointer left.
                        self.begin(0.0);
                    }
                }
            }
            self.apply_pointer();
            return;
        }

        let pose = self.geometry.pose_with(pointer, self.mode, self.anchor);
        self.apply_pose(pose, snap);
    }

    /// Write a pose into the bound `Live`s: `snap` lands each value at once, otherwise the
    /// centred row's springs smooth them. The pointer row always snaps; its gain is the motion.
    fn apply_pose(&mut self, pose: Pose, snap: bool) {
        for (live, value) in self.scales.iter().zip(&pose.bell) {
            write(live, *value, snap);
        }
        write(&self.expansion, pose.expansion, snap);
        for (live, value) in self.offsets.iter().zip(&pose.offsets) {
            write(live, *value, snap);
        }
        write(&self.pill, pose.pill, snap);
        write(&self.band, pose.band, snap);
        write(&self.separator_rect, pose.separator, snap);
        write(&self.settings_scale, pose.settings_bell, snap);
        write(&self.settings_offset, pose.settings_offset, snap);
        write(&self.settings_slide, [pose.settings_offset[0], 0.0], snap);
        write(
            &self.message_rect,
            pose.message.unwrap_or([0.0; 4]),
            snap,
        );
        self.separator_slot = pose.separator;
        self.settings_slot = pose.settings;
        self.message_slot = pose.message;
        // A marker rides its icon's slide in x: the same value, the same push, the same pixel
        // snap. The rise belongs to the icon alone.
        for (live, offset) in self.slides.iter().zip(&pose.offsets) {
            write(live, [offset[0], 0.0], snap);
        }
        self.rises = pose.rises;
        self.slots = pose.slots;
    }

    /// Start a ramp toward `to` from the current gain, unless one is already heading there. A
    /// reversal (re-entering during the exit) starts a fresh ramp from wherever the gain is.
    fn begin(&mut self, to: f32) {
        if self.ramp.map(|ramp| ramp.to) == Some(to) || self.gain == to {
            return;
        }
        self.ramp = Some(Ramp {
            from: self.gain,
            to,
            start: None,
        });
    }

    /// Recompute every bound value from the current gain and map anchor, landing them at once.
    fn apply_pointer(&mut self) {
        let pose = match self.anchor_x {
            Some(x) => self
                .geometry
                .pose_gain(Some(x), self.mode, Anchor::Pointer, self.gain),
            None => self.geometry.pose(None, self.mode),
        };
        self.apply_pose(pose, true);
    }

    /// Advance the pointer row's ramp to `now` (the frame clock, in seconds) and apply the result.
    /// Returns whether a ramp was in flight; `false` means the row is at rest and needs no wake.
    fn advance(&mut self, now: f64) -> bool {
        let Some(mut ramp) = self.ramp else {
            return false;
        };
        let start = *ramp.start.get_or_insert(now);
        self.ramp = Some(ramp);
        let seconds = if ramp.to > ramp.from {
            ENTRY_SECONDS
        } else {
            self.timing.out
        };
        let t = (((now - start) / seconds as f64).clamp(0.0, 1.0)) as f32;
        let eased = rune::Easing::EASE_OUT.eval(t);
        self.gain = ramp.from + (ramp.to - ramp.from) * eased;
        let landed = t >= 1.0;
        if landed {
            self.gain = ramp.to;
            self.ramp = None;
            if self.gain == 0.0 {
                self.anchor_x = None;
            }
        }
        self.apply_pointer();
        true
    }

    /// Land the settled rest pose at once, keeping `pointer` recorded for presses and the hover
    /// label.
    fn rest_pose_snap(&mut self) {
        if self.anchor == Anchor::Pointer {
            self.gain = 0.0;
            self.ramp = None;
            self.anchor_x = None;
            self.apply_pointer();
        } else {
            let pose = self.geometry.pose(None, self.mode);
            self.apply_pose(pose, true);
        }
    }

    /// Freeze or unfreeze magnification with Ctrl. Freezing lands the rest pose immediately;
    /// unfreezing retargets the pointer's normal curve without changing clicks or the menu.
    pub(crate) fn set_ctrl_frozen(&mut self, frozen: bool) {
        if self.magnify_frozen == frozen {
            return;
        }
        if self.menu_open {
            self.magnify_frozen = frozen;
            return;
        }
        self.magnify_frozen = frozen;
        if frozen {
            self.rest_pose_snap();
        } else if let Some(x) = self.pointer {
            self.aim(Some(x), false);
        } else {
            self.rest_pose_snap();
        }
    }

    /// The pointer moved over the band with the current Ctrl state: retarget the curve and freeze
    /// at rest while Ctrl is held. The pointer position is always recorded for presses. The bell
    /// is evaluated continuously even over the synthetic separator, settings and message slots.
    pub(crate) fn move_pointer_with(&mut self, x: f32, ctrl: bool) {
        // An open card freezes the reaction to the mouse: the row keeps the pose the card was
        // placed over while the pointer travels up to it. The close applies the last input.
        if self.menu_open {
            self.magnify_frozen = ctrl;
            self.deferred = Some(Some(x));
            return;
        }
        if self.magnify_frozen != ctrl {
            self.magnify_frozen = ctrl;
        }
        if self.magnify_frozen {
            self.pointer = Some(x);
            self.rest_pose_snap();
            return;
        }
        self.aim(Some(x), false);
    }

    /// The pointer moved over the band without an explicit modifier report.
    pub(crate) fn move_pointer(&mut self, x: f32) {
        self.move_pointer_with(x, self.magnify_frozen);
    }

    /// The pointer left the band: the row eases back to rest, unless an open card holds it.
    pub(crate) fn rest(&mut self) {
        if self.menu_open {
            self.deferred = Some(None);
            return;
        }
        self.aim(None, false);
    }

    /// The card closed: resume the reaction to the pointer from whatever it last did while the
    /// card was up. A held move re-aims the row there, a held leave rests it, and with no input
    /// held back the row keeps the pose the card froze (Escape with the pointer still on the
    /// icon). Returns whether the close changes what the view draws: the label the card hid comes
    /// back, and a close that leaves nothing to draw asks for no frame.
    pub(crate) fn resume(&mut self) -> bool {
        if !self.menu_open {
            return false;
        }
        self.menu_open = false;
        self.notify_menu(false);
        match self.deferred.take() {
            Some(None) => {
                self.aim(None, false);
                self.notify_pointer(false);
                true
            }
            Some(Some(x)) => {
                self.aim(Some(x), false);
                self.notify_pointer(true);
                true
            }
            // The card hid the label where it stood; closing shows it again.
            None => {
                if self.magnify_frozen {
                    self.rest_pose_snap();
                    true
                } else {
                    self.tooltip
                }
            }
        }
    }

    /// The menu's close, as its overlay queues it: [`Self::resume`] plus the pointer row's and
    /// auto-hide's poll wake, because the held input lands on the gain ramp and a close with the
    /// pointer outside restarts the auto-hide delay.
    pub(crate) fn menu_closed(&mut self, tx: &mut rune::Tx) -> bool {
        let resumed = self.resume();
        if (resumed && self.anchor == Anchor::Pointer) || self.link.is_some() {
            tx.request_poll();
        }
        resumed
    }

    /// The settled state for a pointer, for previews and tests.
    pub(crate) fn settle(&mut self, pointer: Option<f32>) {
        self.aim(pointer, true);
    }

    /// The total scale icon `i` draws at: its bell times the shared expansion. The view composes
    /// the two bindings separately so each can keep its own easing; this is the tests' reading.
    #[cfg(test)]
    pub(crate) fn total_scale(&self, i: usize) -> f32 {
        self.scales[i].get() * self.expansion.get()
    }

    /// The rest centre of icon `i`, where a preview places the pointer.
    pub(crate) fn item_center(&self, i: usize) -> f32 {
        self.geometry.item_center(i)
    }

    /// An item's centre in the dock surface's own points as a point on the display. The dock
    /// overlay is centred on the edge, so the surface's left edge sits half the difference in;
    /// without this the card would centre on the surface's middle rather than the icon's on every
    /// display wider than the dock.
    pub(crate) fn display_centre(&self, item_centre: f32) -> f32 {
        item_centre + (self.display_w - self.geometry.surface_w()) / 2.0
    }

    /// The icon whose settled slot contains `x`, if any. In full mode the icons have spread, so
    /// the slot is wider and further along; in place mode it is the rest slot (the drawn rects
    /// overlap and the rest slot decides the press).
    pub(crate) fn slot_at(&self, x: f32) -> Option<usize> {
        // Paint order decides overlaps: the view draws the icons left to right, so the later
        // one is on top and takes the press where two drawn rects overlap (in-place mode).
        self.slots
            .iter()
            .rposition(|[center, width]| x >= center - width / 2.0 && x < center + width / 2.0)
    }

    /// The press on the band: decide what the icon under the pointer asks for and hand it to the
    /// compositor or the launcher. Nothing here waits: `wm.focus` and `Launcher::submit` both
    /// queue their work. A press on the pill's padding, outside every slot, does nothing.
    pub(crate) fn activate(&mut self) {
        let Some(i) = self.pointer.and_then(|x| self.slot_at(x)) else {
            return;
        };
        let Some(entry) = self.apps.get(i).cloned() else {
            return;
        };
        let action = launch::action(&entry, &self.matching(i));
        match &action {
            launch::Action::Focus(id) => {
                if let Some(wm) = &self.wm
                    && !wm.focus(id)
                {
                    eprintln!("omn-dock: could not focus window `{id}`");
                }
            }
            launch::Action::Run { argv, fallback } => {
                let job = launch::Job::Run {
                    argv: argv.clone(),
                    fallback: fallback.clone(),
                };
                if let Some(launcher) = &self.launcher
                    && !launcher.submit(job)
                {
                    eprintln!("omn-dock: could not queue `{fallback}`");
                }
            }
            launch::Action::Shell(command) => {
                if let Some(launcher) = &self.launcher
                    && !launcher.submit(launch::Job::Shell(command.clone()))
                {
                    eprintln!("omn-dock: could not queue `{command}`");
                }
            }
            launch::Action::Nothing => {}
        }
        self.last_action = Some(action);
    }

    /// The separator rule's hit padding, for tests of the now-inert rule.
    #[cfg(test)]
    pub(crate) fn separator_hit_rect(&self) -> [f32; 4] {
        let r = self.geometry.rest_separator_rect();
        [r[0] - self.geometry.gap, r[1], r[2] + self.geometry.gap, r[3]]
    }

    /// The settings icon's rest slot with its half-gap hit margin.
    #[cfg(test)]
    pub(crate) fn settings_hit_rect(&self) -> [f32; 4] {
        let r = self.geometry.rest_settings_rect();
        let margin = self.geometry.gap / 2.0;
        [r[0] - margin, r[1], r[2] + 2.0 * margin, r[3]]
    }

    /// The message slot's hit box when the message is shown.
    #[cfg(test)]
    pub(crate) fn message_hit_rect(&self) -> Option<[f32; 4]> {
        self.geometry.rest_message_rect()
    }

    /// Whether `x` lies in the settings icon's currently drawn slot, with a half-gap hit margin.
    pub(crate) fn on_settings(&self, x: f32) -> bool {
        let r = self.settings_slot;
        let margin = self.geometry.gap / 2.0;
        x >= r[0] - margin && x < r[0] + r[2] + margin
    }

    /// Whether `x` lies in the message text's currently drawn slot, with a half-gap hit margin.
    pub(crate) fn on_message(&self, x: f32) -> bool {
        let Some(r) = self.message_slot else {
            return false;
        };
        let margin = self.geometry.gap / 2.0;
        x >= r[0] - margin && x < r[0] + r[2] + margin
    }

    /// Route one primary press at the current pointer. The settings icon opens settings; the
    /// separator rule is inert; the message only opens settings with Ctrl (plain message is
    /// reserved for About OMN); app slots keep their existing activation.
    pub(crate) fn press(&mut self, ctrl: bool) {
        // Freeze before choosing the target when Ctrl is down, so a Ctrl-press on a still
        // magnified row lands on the rest slot. When Ctrl was just released, the row still shows
        // its rest pose: route the press on that pose first, then let the curve resume.
        if ctrl {
            self.set_ctrl_frozen(true);
        }
        let pointer = self.pointer;
        if let Some(x) = pointer {
            if self.on_settings(x) {
                self.launch_settings();
            } else if self.on_message(x) {
                if ctrl {
                    self.launch_settings();
                }
            } else {
                self.activate();
            }
        }
        if !ctrl {
            self.set_ctrl_frozen(false);
        }
    }

    /// Focus the open settings window when the compositor reports one, else queue
    /// `omn-settings-app` through the launcher; a failed queue only logs.
    pub(crate) fn launch_settings(&mut self) {
        if let Some(window) = self
            .windows
            .iter()
            .find(|window| launch::is_settings_window(window))
        {
            let id = window.id.clone();
            if self.wm.as_ref().is_some_and(|wm| wm.focus(&id)) {
                self.last_action = Some(launch::Action::Focus(id));
                return;
            }
        }
        let action = launch::settings_action();
        if let launch::Action::Shell(command) = &action
            && let Some(launcher) = &self.launcher
            && !launcher.submit(launch::Job::Shell(command.clone()))
        {
            eprintln!("omn-dock: could not queue `{command}`");
        }
        self.last_action = Some(action);
    }

    /// The icon's drawn span and top for the menu, at the settled pose a press at `x` measures:
    /// `(left, width, top)`, the first two in display points from the display's left edge and the
    /// top measured from its bottom edge. The press measures the settled pose, not the frame
    /// mid-animation, so the card's edges agree with the icon once the row comes to rest.
    ///
    /// The square scales from its bottom centre, so its top rises by `icon * (1 - total)` and the
    /// slot's own lift is its rise.
    fn menu_anchor(&self, slot: usize, x: f32) -> (f32, f32, f32) {
        let pose = if self.magnify_frozen {
            self.geometry.pose(None, self.mode)
        } else {
            self.geometry.pose_with(Some(x), self.mode, self.anchor)
        };
        let [centre, width] = pose.slots[slot];
        let rest = self.geometry.item_rects()[slot][1];
        let icon = self.geometry.icon;
        let top =
            self.geometry.window_h() - (rest + icon - icon * pose.total[slot] - pose.rises[slot]);
        (self.display_centre(centre - width / 2.0), width, top)
    }

    /// The secondary press on the band: open this display's menu over the icon under the pointer.
    ///
    /// Every step reads cached state — the slot, the entry, the windows the join already holds,
    /// the settled pose, the icon's rest rect — and the only calls that leave this function are
    /// the handle's, each of which queues its work. The card lands on the icon's drawn left edge
    /// with its tail on the icon's centre, and the row freezes until the card closes. A press on
    /// the pill's padding opens nothing.
    pub(crate) fn open_menu(&mut self) {
        let Some(x) = self.pointer else {
            return;
        };
        let Some(slot) = self.slot_at(x) else {
            return;
        };
        let Some(entry) = self.apps.get(slot).cloned() else {
            return;
        };
        let windows = self.matching(slot);
        let (item_left, item_width, top) = self.menu_anchor(slot, x);
        let card = menu::height(windows.len());
        let (place, arrow) = menu::placement(
            item_left,
            item_width,
            top,
            card,
            (self.display_w, self.display_h),
        );
        let Some(handle) = self.menu.clone() else {
            return;
        };
        // The card is about to cover the label's place and the pointer is about to leave the
        // row: freeze both until the card closes.
        self.menu_open = true;
        self.deferred = None;
        self.notify_menu(true);
        handle.update(move |m, _| m.open(entry, windows, arrow));
        // Resize before placing and showing, so the surface is already the card's height when it
        // maps; all of them land in one event-loop turn.
        handle.resize((menu::MENU_W, card));
        handle.set_placement(Some(place));
        handle.set_outside(menu::hole(place));
        handle.show();
        handle.request_keys();
    }
}

fn write<T: rune::live::LiveValue>(live: &Live<T>, value: T, snap: bool) {
    if snap {
        live.snap(value);
    } else {
        live.set(value);
    }
}

impl Default for Dock {
    fn default() -> Self {
        Self::new(Geometry::default(), Magnify::Full)
    }
}

/// The state a headless scene starts from: the built-in defaults. Every scene resets the dock it
/// needs, so a capture never depends on the user's `dock.jsonc`.
pub(crate) fn init() -> Dock {
    Dock::default()
}

/// The sweep's x at time `t`, or `None` once the pass is over and the dock should rest. The pass
/// holds on the first item, crosses to the last over [`SWEEP_SECONDS`] and holds there, so both
/// truncated bells are measured.
pub(crate) fn sweep_x(t: f64, first: f32, last: f32) -> Option<f32> {
    if !t.is_finite() || t < 0.0 {
        return Some(first);
    }
    if t < SWEEP_HOLD {
        Some(first)
    } else if t < SWEEP_HOLD + SWEEP_SECONDS {
        Some(first + (last - first) * ((t - SWEEP_HOLD) / SWEEP_SECONDS) as f32)
    } else if t < 2.0 * SWEEP_HOLD + SWEEP_SECONDS {
        Some(last)
    } else {
        None
    }
}

/// Keys the dock hears while it holds the pointer's keyboard focus. Only Ctrl matters: its
/// press and release freeze and restore the row even while the pointer stays still. Returning
/// true takes the modifier key; every other key falls through untouched.
pub(crate) fn on_key(s: &mut Dock, ev: &rune::KeyEvent, tx: &mut rune::Tx) -> bool {
    use rune::{Key, Modifier};
    let Key::Modifier { modifier, .. } = ev.key else {
        return false;
    };
    if !matches!(modifier, Modifier::ControlLeft | Modifier::ControlRight) {
        return false;
    }
    let was_frozen = s.magnify_frozen;
    s.set_ctrl_frozen(ev.mods.ctrl);
    if was_frozen != s.magnify_frozen && s.anchor == Anchor::Pointer {
        tx.request_poll();
    }
    true
}

/// The internal sweep: no real mouse, one left-to-right pass at 60 Hz with a hold on each end,
/// then rest. It is the cost measurement's driver and is off unless `dock.jsonc`'s `sweep` key
/// is true.
///
/// The poll also drives the hub's auto-hide deadline for this display: an idle poll with no
/// sweep, no ramp and no pending deadline returns `false` without asking for a wake. When a
/// deadline is running, the poll sleeps until it; when the deadline expires the dock's auto-hide
/// presentation flips and the frame that runs redraws the trigger strip.
pub(crate) fn poll(s: &mut Dock, now: f64, tx: &mut Tx) -> bool {
    let mut changed = false;
    // The modifier state also arrives when the dock gains keyboard focus while Ctrl is already
    // held, before any pointer motion. A hovered dock reads it here so the freeze still lands
    // on the first frame.
    if s.pointer_keys && !s.sweep {
        let was_frozen = s.magnify_frozen;
        s.set_ctrl_frozen(tx.mods().ctrl);
        if was_frozen != s.magnify_frozen {
            changed = true;
        }
    }
    if s.sweep && !s.sweep_done {
        let start = *s.sweep_start.get_or_insert(now);
        let first = s.item_center(0);
        let last = s.item_center(s.geometry.items - 1);
        match sweep_x(now - start, first, last) {
            Some(x) => {
                s.move_pointer(x);
                tx.wake_after(Duration::from_secs_f64(1.0 / 60.0));
                changed = true;
            }
            None => {
                s.rest();
                s.sweep_done = true;
                changed = true;
            }
        }
    } else if s.anchor == Anchor::Pointer && s.advance(now) {
        if s.ramp.is_some() {
            tx.wake_after(Duration::from_secs_f64(1.0 / 60.0));
        }
        changed = true;
    }
    if let Some(link) = s.link.clone() {
        let outcome = link.hub.poll_display(link.index, now);
        if outcome.changed {
            s.auto_hidden = outcome.auto_hidden;
            changed = true;
        }
        if let Some(deadline) = outcome.deadline
            && deadline > now
        {
            tx.wake_after(Duration::from_secs_f64(deadline - now));
        }
    }
    changed
}
