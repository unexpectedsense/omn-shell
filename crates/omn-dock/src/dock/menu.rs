//! The window menu: one row per window of the app under the pointer, its pin action and `Close`.
//!
//! The menu is its own overlay per display, so the dock surface never resizes and the outside
//! catcher belongs to Rune. The runtime owns that spec, the hub that feeds it and the wiring;
//! this file owns the state, the pure placement maths, the catcher's hole and the view.
//!
//! The card is a snapshot, like AGS's: a focus change updates a mark in place, and every other
//! change — a window opened or closed, a dynamic entry leaving the row, a row change, a reload, a
//! hide, Escape, an outside press or any action — closes it. It never reads a file and never
//! resizes while open. On a press it hands one id to the backend, which queues the call, or one
//! `Pin` to the board, whose toggle reads and atomically rewrites `dock.jsonc` inline.
//!
//! The state owns the card, not the display: the runtime owns the overlay surface, so the
//! placement and the display's size arrive with the press that opens it.

use std::sync::Arc;

use rune::{
    Cursor, Cx, El, Family, Key, KeyEvent, OutsideArea, OverlayHandle, OverlayPlacement,
    PointerButton, TextStyle, Tx, canvas, col, el, row, text,
};

use super::Dock;
use super::bubble::Bubble;
use super::theme::{self, Theme};
use crate::apps::{Entry, Pin, pins::Pins};
use crate::wm::{Window, Wm};

/// The card's width in surface points. AGS asks its GTK card for 200 px, a border-box request
/// that includes its border and padding, and the owner measured the AGS bubble's body at
/// 180..=190 px, so this card stays at the top of that range.
pub(crate) const MENU_W: f32 = 190.0;
/// The card's inner padding: AGS's `8px 12px`, opened up to 10 x 16 for this card.
pub(crate) const MENU_PAD_X: f32 = 16.0;
pub(crate) const MENU_PAD_Y: f32 = 10.0;
/// The title and rows' own horizontal padding: AGS's 4 px, opened to 6 pt.
pub(crate) const MENU_INSET_X: f32 = 6.0;
/// The title's 16.875 pt line (13.5 pt at weight 900, just under AGS's `14px`/`900`) with its
/// vertical padding — 7 pt above and 6 pt below, a point tighter to the first divider — and the
/// gap below its hairline.
pub(crate) const MENU_TITLE_PAD_TOP: f32 = 7.0;
pub(crate) const MENU_TITLE_PAD_BOTTOM: f32 = 6.0;
pub(crate) const MENU_TITLE_H: f32 = 16.875 + MENU_TITLE_PAD_TOP + MENU_TITLE_PAD_BOTTOM;
pub(crate) const MENU_TITLE_GAP: f32 = 5.0;
/// One window or action row, tight enough that the list does not spread out.
pub(crate) const MENU_ROW_H: f32 = 20.0;
/// The air between the windows and the actions: 5 pt above the hairline and 5 pt below it.
pub(crate) const MENU_ACTION_GAP: f32 = 5.0;
pub(crate) const MENU_ACTION_PAD: f32 = 5.0;
/// The hairlines under the title and between the windows and the actions.
pub(crate) const MENU_SEPARATOR_H: f32 = 1.0;
/// The tail under the card: the last strip of the overlay's surface, drawn as the arrow.
pub(crate) const MENU_TAIL_H: f32 = 10.0;
/// The air between the card and the display's edge.
pub(crate) const MENU_GAP: f32 = 6.0;
/// The air between the tail's tip and the icon's drawn top. The icon under the pointer draws at
/// its magnified peak, so this is measured from the tall square, not from the rest slot; the
/// owner read 6 as sitting on the icon and asked for more air above it. AGS puts the tip about
/// 1.3 px over the item (`widget/popup-menu.tsx:142-143` and `lib/popup-layout.ts`, read in
/// source), which is tighter than this dock wants.
pub(crate) const MENU_TIP_GAP: f32 = 10.0;
/// Half the tail's base, and the corner radius of the card.
pub(crate) const ARROW_HALF: f32 = 7.0;
pub(crate) const MENU_RADIUS: f32 = 5.0;
/// The row label, the title and the empty row's label, in points.
pub(crate) const MENU_TEXT: f32 = 11.0;
pub(crate) const MENU_TITLE: f32 = 13.5;
pub(crate) const MENU_EMPTY_TEXT: f32 = 10.0;

/// The card's title: Inter black, just under the AGS card's 14 px / 900 title.
const TITLE: TextStyle = TextStyle::new(MENU_TITLE, 900.0).family(Family::Named("Inter"));
/// A window or action row at body weight.
const ROW: TextStyle = TextStyle::new(MENU_TEXT, 400.0).family(Family::Named("Inter"));
/// The focused row: the same size, bolded, so the mark never moves the row.
const ROW_FOCUSED: TextStyle = TextStyle::new(MENU_TEXT, 700.0).family(Family::Named("Inter"));
/// The `No windows` row: one step smaller than the rows, like AGS's 10 px empty label.
const EMPTY: TextStyle = TextStyle::new(MENU_EMPTY_TEXT, 400.0).family(Family::Named("Inter"));

/// What a row asks for. It is `Copy`, so every row's press closure captures its own value.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    /// The window at this index of the snapshot taken at open.
    Window(usize),
    /// The `No windows` row: nothing to do.
    Empty,
    /// `Pin It`/`Unpin It`, through the [`Pins`] board the menu was built with.
    Pin,
    /// Close every window in the snapshot.
    Close,
}

/// One drawn row below the title: its words, what a press does and whether it is focused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Line {
    pub(crate) label: String,
    pub(crate) row: Row,
    pub(crate) focused: bool,
}

/// One display's menu: the card it drew, the snapshot it drew it from and the handle it shows
/// through. `None` windows with the menu open means `No windows`.
pub(crate) struct Menu {
    open: bool,
    entry: Option<Entry>,
    windows: Vec<Window>,
    /// Where the tail points, inside the card. The placement computes it with the card's x.
    arrow_x: f32,
    handle: Option<OverlayHandle<Menu>>,
    /// The dock this card belongs to: the overlay it freezes while open and resumes when it
    /// closes. The runtime links the two once both surfaces exist; a menu without one (the
    /// state's own tests) only opens and closes itself.
    dock: Option<OverlayHandle<Dock>>,
    wm: Option<Arc<dyn Wm>>,
    pins: Option<Arc<dyn Pins>>,
    theme: Theme,
    /// Whether the card's surface uses the theme's translucent glass tint.
    glass: bool,
}

impl Menu {
    /// A closed, empty menu for one display; the overlay handle arrives when it is created.
    pub(crate) fn new(
        wm: Option<Arc<dyn Wm>>,
        pins: Option<Arc<dyn Pins>>,
        theme: Theme,
        glass: bool,
    ) -> Self {
        Self {
            open: false,
            entry: None,
            windows: Vec::new(),
            arrow_x: 0.0,
            handle: None,
            dock: None,
            wm,
            pins,
            theme,
            glass,
        }
    }

    /// Follow a reloaded configuration's theme and glass mode. Returns whether either changed.
    pub(crate) fn set_appearance(&mut self, theme: Theme, glass: bool) -> bool {
        let changed = self.theme != theme || self.glass != glass;
        self.theme = theme;
        self.glass = glass;
        changed
    }

    /// The card's bubble fill and hairline for the current theme and glass mode.
    fn surface_colors(&self) -> (rune::Color, rune::Color) {
        (
            theme::pill(self.glass, self.theme),
            theme::border(self.glass, self.theme),
        )
    }

    /// Installs the overlay handle once the runtime has created the surface, as the bar's panels
    /// do. Without one (the tests) the state still opens and closes.
    pub(crate) fn set_handle(&mut self, handle: OverlayHandle<Menu>) {
        self.handle = Some(handle);
    }

    /// Installs the dock this card freezes: the runtime creates the menu first and hands its own
    /// handle to it as the dock's overlay is built, so the two link in both directions.
    pub(crate) fn set_dock(&mut self, dock: OverlayHandle<Dock>) {
        self.dock = Some(dock);
    }

    /// Whether the card is showing.
    #[allow(dead_code)] // the state's tests read it; the view draws the open card itself
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    /// Snapshot `entry`'s windows and open the card with its tail at `arrow_x`. The list is
    /// filtered here as well, so a caller's superset is harmless and `press` can index it.
    pub(crate) fn open(&mut self, entry: Entry, windows: Vec<Window>, arrow_x: f32) {
        self.windows = windows
            .into_iter()
            .filter(|window| entry.matches(window))
            .collect();
        self.entry = Some(entry);
        self.arrow_x = arrow_x;
        self.open = true;
    }

    /// Follow the compositor's new window set while open: a focus change moves the mark, and
    /// anything else — a window opened or closed, a dynamic entry that left the row — closes.
    /// The card never resizes, so a matching count is the only reason to stay open.
    pub(crate) fn on_windows(&mut self, windows: &[Window]) {
        if !self.open {
            return;
        }
        let Some(entry) = &self.entry else {
            return;
        };
        let fresh: Vec<Window> = windows
            .iter()
            .filter(|window| entry.matches(window))
            .cloned()
            .collect();
        if fresh.len() != self.windows.len() || (fresh.is_empty() && !entry.pinned) {
            self.close();
            return;
        }
        // The card's own on-demand keyboard grab makes the compositor report no window focused;
        // that is not a user focus change. The snapshot's mark stays, re-applied by id, and a
        // push that names another window still moves it.
        let marked = self
            .windows
            .iter()
            .find(|window| window.focused)
            .map(|window| window.id.clone());
        self.windows = fresh;
        if self.windows.iter().any(|window| window.focused) {
            return;
        }
        // A focused window outside this entry is another app's focus, not the card's grab: the
        // snapshot's mark is stale then and must not come back.
        if windows.iter().any(|window| window.focused) {
            return;
        }
        if let Some(id) = marked
            && let Some(window) = self.windows.iter_mut().find(|window| window.id == id)
        {
            window.focused = true;
        }
    }

    /// Hide the card: give the keys back, drop the catcher's hole and hide the surface. It stays
    /// warm rather than closing its window, because closing drops the host and the stored handle
    /// could never show the card again. A closed card is a no-op, so the hub can close every menu
    /// on every push without waking a dock that was already free.
    pub(crate) fn close(&mut self) {
        if !self.open {
            return;
        }
        self.open = false;
        if let Some(handle) = &self.handle {
            handle.release_keys();
            handle.set_outside(None);
            handle.hide();
        }
        // The row resumes on every close — a row press, Escape, an outside press or the hub's
        // own — through the one dock that froze it.
        if let Some(dock) = &self.dock {
            dock.update_if(|d, tx| d.menu_closed(tx));
        }
    }

    /// The rows below the title: one per window, or `No windows`; then the pin action and, only
    /// when there are windows to close, `Close`. The title is not one of them.
    pub(crate) fn lines(&self) -> Vec<Line> {
        let Some(entry) = &self.entry else {
            return Vec::new();
        };
        let mut lines = Vec::with_capacity(self.windows.len() + 2);
        if self.windows.is_empty() {
            lines.push(Line {
                label: "No windows".to_owned(),
                row: Row::Empty,
                focused: false,
            });
        } else {
            for (i, window) in self.windows.iter().enumerate() {
                lines.push(Line {
                    label: if window.title.is_empty() {
                        entry.name.clone()
                    } else {
                        window.title.clone()
                    },
                    row: Row::Window(i),
                    focused: window.focused,
                });
            }
        }
        lines.push(Line {
            label: if entry.pinned { "Unpin It" } else { "Pin It" }.to_owned(),
            row: Row::Pin,
            focused: false,
        });
        if !self.windows.is_empty() {
            lines.push(Line {
                label: "Close".to_owned(),
                row: Row::Close,
                focused: false,
            });
        }
        lines
    }

    /// Do what `row` asks, then close. A window row that outlived its snapshot focuses nothing
    /// and still closes; the backend call queues its work, and the board's toggle does its one
    /// read and atomic rewrite inline.
    pub(crate) fn press(&mut self, row: Row) {
        match row {
            Row::Window(i) => {
                if let Some(window) = self.windows.get(i)
                    && let Some(wm) = &self.wm
                    && !wm.focus(&window.id)
                {
                    eprintln!("omn-dock: could not focus window `{}`", window.id);
                }
            }
            Row::Empty => {}
            Row::Pin => {
                if let (Some(pins), Some(entry)) = (&self.pins, &self.entry) {
                    let pin = Pin {
                        id: entry.pin_id.clone(),
                        cmd: entry.pin_cmd.clone(),
                    };
                    if let Err(error) = pins.toggle(&pin) {
                        eprintln!("omn-dock: could not toggle `{}`: {error}", pin.id);
                    }
                }
            }
            Row::Close => {
                if let Some(wm) = &self.wm {
                    for window in &self.windows {
                        if !wm.close(&window.id) {
                            eprintln!("omn-dock: could not close window `{}`", window.id);
                        }
                    }
                }
            }
        }
        self.close();
    }
}

/// Where the card opens and where its tail points: the icon is the span `item_left` and
/// `item_width` (its drawn left edge and width, in display points from the left edge), `item_top`
/// its drawn top measured from the display's bottom edge, and `display` the logical size in
/// points. Returned in `OverlayPlacement::Rect`'s top-left space.
///
/// The card's left edge sits on the icon's left edge, as AGS's `popupAlign` does; when that would
/// run past the right edge, the card flips and its right edge sits on the icon's right edge
/// instead. Either way it stays `MENU_GAP` inside the display's horizontal edges and its tail
/// points at the icon's centre. Vertically, `item_top` is the drawn top of the icon at its
/// magnified peak, and the tail's tip sits `MENU_TIP_GAP` above it, so the card clears the zoomed
/// square instead of hugging a rest-height one. The tail is also kept `ARROW_HALF + MENU_PAD_X`
/// inside the card, which only bites on a display narrower than the card: an icon as wide as its
/// slot can never get under `MENU_W - ARROW_HALF - MENU_PAD_X` from the far edge.
pub(crate) fn placement(
    item_left: f32,
    item_width: f32,
    item_top: f32,
    card_height: f32,
    display: (f32, f32),
) -> (OverlayPlacement, f32) {
    let item_centre = item_left + item_width / 2.0;
    let item_right = item_left + item_width;
    // A display narrower than the card keeps the clamp legal: the card then sits at the gap.
    let max_x = (display.0 - MENU_W - MENU_GAP).max(MENU_GAP);
    let left = item_left.max(MENU_GAP);
    let x = if left + MENU_W <= display.0 - MENU_GAP {
        left
    } else {
        item_right - MENU_W
    }
    .clamp(MENU_GAP, max_x);
    let y = (display.1 - item_top - MENU_TIP_GAP - card_height).max(MENU_GAP);
    let arrow = (item_centre - x).clamp(ARROW_HALF + MENU_PAD_X, MENU_W - ARROW_HALF - MENU_PAD_X);
    (
        OverlayPlacement::Rect {
            x,
            y,
            width: MENU_W,
            height: card_height,
        },
        arrow,
    )
}

/// The catcher's one hole: the whole card, tail included, so the card stays clickable and
/// everything else on the display closes it. Only a rect has a hole.
pub(crate) fn hole(place: OverlayPlacement) -> Option<OutsideArea> {
    match place {
        OverlayPlacement::Rect {
            x,
            y,
            width,
            height,
        } => Some(OutsideArea {
            holes: vec![[x, y, width, height]],
        }),
        _ => None,
    }
}

/// The overlay's whole surface: the card and the tail under it. The rows are built from the
/// snapshot every frame, so a focus mark lands without reopening anything.
pub(crate) fn view(s: &Menu, _cx: &mut Cx<Menu>) -> El {
    let n = s.windows.len();
    // The surface is the card plus the tail's strip under it; the bubble's ring folds the point
    // into the card's own outline, so the strip is geometry, not a second figure.
    let card_h = height(n) - MENU_TAIL_H;
    let arrow = s.arrow_x;
    let title = s
        .entry
        .as_ref()
        .map_or_else(String::new, |entry| entry.name.to_uppercase());

    // The bubble is one shape: the fill and the stroke share the same closed ring, so the card
    // and its point have no seam, no line across the tail's base and no mismatched outline.
    let bubble = Bubble {
        width: MENU_W,
        card_h,
        radius: MENU_RADIUS,
        arrow,
        half_base: ARROW_HALF,
        tail_h: MENU_TAIL_H,
    };
    let (fill, border) = s.surface_colors();
    let bubble = canvas(bubble.shape(fill, border))
        .key("menu-bubble")
        .absolute(0.0, 0.0)
        .w(MENU_W)
        .h(height(n));

    // The content sits over the bubble and stops at the card's edge: the tail's strip is not part
    // of its padding, so no row is pushed into the point.
    let mut content = col()
        .key("menu-card")
        .w(MENU_W)
        .h(card_h)
        .px(MENU_PAD_X)
        .py(MENU_PAD_Y)
        .child(
            row()
                .w_full()
                .h(MENU_TITLE_H)
                .items_center()
                .pt(MENU_TITLE_PAD_TOP)
                .pb(MENU_TITLE_PAD_BOTTOM)
                .px(MENU_INSET_X)
                .child(
                    text(title)
                        .key("menu-title")
                        .font(TITLE)
                        .color(theme::text(s.theme))
                        .grow(1.0)
                        .truncate(),
                ),
        )
        .child(card_separator("menu-title-sep", s.theme))
        .child(card_gap(MENU_TITLE_GAP));

    // The windows (or `No windows`) sit above the separator; the pin action and `Close` below it.
    // The empty row uses the same `MENU_ACTION_GAP` as a window row: AGS's `.dock-popup-empty`
    // `margin-bottom: 6px` gives it more air below than above, which the owner read as lopsided.
    let lines = s.lines();
    let split = lines
        .iter()
        .position(|line| line.row == Row::Pin)
        .unwrap_or(lines.len());
    let (above, actions) = lines.split_at(split);
    for line in above {
        content = content.child(card_row(s, line));
    }
    content = content
        .child(card_gap(MENU_ACTION_GAP))
        .child(card_separator("menu-sep", s.theme))
        .child(card_gap(MENU_ACTION_PAD));
    for line in actions {
        content = content.child(card_row(s, line));
    }

    col().w(MENU_W).h(height(n)).child(bubble).child(content)
}

/// The hairline that groups the card's sections.
fn card_separator(key: &'static str, theme: Theme) -> El {
    el().key(key)
        .w_full()
        .h(MENU_SEPARATOR_H)
        .fill(theme::divider(theme))
}

/// The vertical air AGS's margins and paddings leave between the card's sections.
fn card_gap(height: f32) -> El {
    el().w_full().h(height)
}

/// One row: a control the accessibility tree names, running its own action on the press. The
/// focused window is bold and accent-tinted; every actionable row paints the theme's hover wash
/// across its full width (the same width as the dividers) under the pointer, while `No windows`
/// stays unlit.
fn card_row(s: &Menu, line: &Line) -> El {
    let (style, color) = match line.row {
        Row::Empty => (EMPTY, theme::muted(s.theme)),
        _ if line.focused => (ROW_FOCUSED, theme::accent()),
        _ => (ROW, theme::text(s.theme)),
    };
    let key = match line.row {
        Row::Window(i) => format!("menu-row-{i}"),
        Row::Empty => "menu-empty".to_owned(),
        Row::Pin => "menu-pin".to_owned(),
        Row::Close => "menu-close".to_owned(),
    };
    let action = line.row;
    let words = line.label.clone();
    let row = row()
        .key(key)
        .w_full()
        .h(MENU_ROW_H)
        .items_center()
        .px(MENU_INSET_X)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(words.clone())
        .on_press(move |menu: &mut Menu| menu.press(action));
    let row = if line.row == Row::Empty {
        row
    } else {
        row.hover(theme::hover(s.theme))
    };
    row.child(text(words).font(style).color(color).grow(1.0).truncate())
}

/// The overlay's surface height: the card plus the tail under it — the AGS paddings and gaps, the
/// title and its separator, one `No windows` row or one row per window, the actions' separator,
/// the pin action and — only with windows — `Close`.
pub(crate) fn height(windows: usize) -> f32 {
    2.0 * MENU_PAD_Y
        + MENU_TITLE_H
        + MENU_SEPARATOR_H
        + MENU_TITLE_GAP
        + windows.max(1) as f32 * MENU_ROW_H
        + MENU_ACTION_GAP
        + MENU_SEPARATOR_H
        + MENU_ACTION_PAD
        + MENU_ROW_H
        + if windows > 0 { MENU_ROW_H } else { 0.0 }
        + MENU_TAIL_H
}

/// Escape closes the card; every other key is the overlay host's.
pub(crate) fn on_key(menu: &mut Menu, event: &KeyEvent, _tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            menu.close();
            true
        }
        _ => false,
    }
}

/// A press outside the card closes it. Secondary closes as well, so a second right press on the
/// icon — which is not a hole in the catcher — dismisses the card instead of reopening it.
pub(crate) fn outside_press(menu: &mut Menu, button: PointerButton, _tx: &mut Tx) {
    if matches!(button, PointerButton::Primary | PointerButton::Secondary) {
        menu.close();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use rune::{Env, Mods, Runtime};

    use super::*;
    use crate::apps;
    use crate::wm::Fake;

    fn window(id: &str, focused: bool) -> Window {
        Window {
            id: id.to_owned(),
            app_id: "fixture-a".to_owned(),
            title: format!("Window {id}"),
            focused,
            urgent: false,
            output: None,
        }
    }

    /// Two lengths within a sub-pixel of each other, which is all the flattened curves need.
    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 0.01
    }

    /// A pinned fixture entry: `apps::fixtures::apps(1)`'s only element, `pinned: true`.
    fn pinned() -> Entry {
        apps::fixtures::apps(1)[0].clone()
    }

    /// A running app that is not pinned: the same id the `window` helper carries, so the join
    /// holds; its action row reads `Pin It`. The fixture's `pin_id` is already `fixture-a`.
    fn dynamic() -> Entry {
        Entry {
            pinned: false,
            pin_cmd: Some("fixture-a".to_owned()),
            ..apps::fixtures::apps(1)[0].clone()
        }
    }

    #[derive(Clone, Default)]
    struct FakePins {
        toggled: Arc<Mutex<Vec<Pin>>>,
    }

    impl Pins for FakePins {
        fn toggle(&self, pin: &Pin) -> std::io::Result<bool> {
            self.toggled.lock().unwrap().push(pin.clone());
            Ok(true)
        }
    }

    fn opened(entry: Entry, windows: Vec<Window>, pins: Option<FakePins>, fake: Arc<Fake>) -> Menu {
        let mut menu = Menu::new(
            Some(fake),
            pins.map(|p| Arc::new(p) as Arc<dyn Pins>),
            Theme::Dark,
            false,
        );
        menu.open(entry, windows, MENU_W / 2.0);
        menu
    }

    fn open_menu_with(windows: Vec<Window>) -> (Menu, Arc<Fake>) {
        let fake = Arc::new(Fake::new(windows.clone()));
        let menu = opened(pinned(), windows, None, fake.clone());
        (menu, fake)
    }

    /// An open menu sized to the card it will draw, for the render tests.
    fn opened_render(entry: Entry, windows: Vec<Window>) -> (Menu, (f32, f32)) {
        let size = (MENU_W, height(windows.len()));
        let fake = Arc::new(Fake::new(windows.clone()));
        (opened(entry, windows, None, fake), size)
    }

    /// The whole tree a menu draws in one frame.
    fn tree_of(menu: Menu, size: (f32, f32)) -> serde_json::Value {
        let mut rt = Runtime::new(menu, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        rt.accessibility_json()
    }

    /// The first node in the accessibility tree a reader would hear as `name`.
    fn named<'a>(node: &'a serde_json::Value, name: &str) -> Option<&'a serde_json::Value> {
        if node.get("name").and_then(serde_json::Value::as_str) == Some(name) {
            return Some(node);
        }
        node.get("children")
            .and_then(serde_json::Value::as_array)
            .and_then(|children| children.iter().find_map(|child| named(child, name)))
    }

    #[test]
    fn the_card_sits_on_the_icons_left_edge_and_the_tail_points_at_its_centre() {
        // A 48 pt icon at x 300: the card takes its left edge, not its centre, and the tail
        // lands on the icon's centre (300 + 24) inside the card (AGS `popupAlign`).
        let (place, arrow) = placement(300.0, 48.0, 100.0, height(2), (800.0, 600.0));
        let OverlayPlacement::Rect { x, y, width, .. } = place else {
            panic!()
        };
        assert_eq!(width, MENU_W);
        assert_eq!(x, 300.0);
        assert_eq!(arrow, 24.0);
        assert_eq!(y, 600.0 - 100.0 - MENU_TIP_GAP - height(2));
    }

    #[test]
    fn the_tail_tip_clears_the_magnified_icon() {
        // `item_top` is the drawn top of the tallest icon, not a rest-height slot: at 24 pt the
        // square grows to 24 * 2.2 * 1.12 = 59.1 and its top rises to 72.2 above the display's
        // bottom edge. The card's surface ends at the tail's tip, `MENU_TIP_GAP` over it.
        let card = height(3);
        let (place, _) = placement(300.0, 59.136, 72.232, card, (1920.0, 1080.0));
        let OverlayPlacement::Rect { y, height: h, .. } = place else {
            panic!()
        };
        assert_eq!(h, card);
        assert_eq!(y + h, 1080.0 - 72.232 - MENU_TIP_GAP);
    }

    #[test]
    fn the_bubble_is_one_ring_with_the_tail_folded_into_it() {
        // One path painted with one fill and one stroke: no second widget, no line across the
        // tail's base. The ring stays half a point inside the surface, rounds its corners and
        // turns down into the tip under the icon.
        let arrow = 100.0;
        let card_h = height(2) - MENU_TAIL_H;
        let surface_h = height(2);
        let bubble = Bubble {
            width: MENU_W,
            card_h,
            radius: MENU_RADIUS,
            arrow,
            half_base: ARROW_HALF,
            tail_h: MENU_TAIL_H,
        };
        let shape = bubble.shape(
            theme::pill(false, Theme::Dark),
            theme::border(false, Theme::Dark),
        );
        assert_eq!(shape.ops.len(), 2, "one fill and one stroke");
        let [
            rune::shape::Op::FillCompound { contours, .. },
            rune::shape::Op::Stroke {
                points: ring,
                closed,
                ..
            },
        ] = &shape.ops[..]
        else {
            panic!("the bubble is one fill and one stroke")
        };
        assert_eq!(contours.len(), 1, "a single contour, no separate tail");
        assert_eq!(&contours[0], ring, "both paint the very same contour");
        assert!(closed, "the ring closes back into itself");

        let span = |f: fn(&[f32; 2]) -> f32| {
            ring.iter()
                .map(f)
                .fold([f32::INFINITY, f32::NEG_INFINITY], |[lo, hi], v| {
                    [lo.min(v), hi.max(v)]
                })
        };
        let [min_x, max_x] = span(|p| p[0]);
        let [min_y, max_y] = span(|p| p[1]);
        assert!(
            close(min_x, 0.5) && close(max_x, MENU_W - 0.5),
            "half a point in"
        );
        assert!(close(min_y, 0.5), "the top edge is inset too");
        assert!(
            close(max_y, surface_h - 0.5),
            "the tip's point ends at the surface's bottom edge"
        );
        assert!(
            !ring.iter().any(|p| close(p[0], 0.5) && close(p[1], 0.5)),
            "the corners are rounded, not square"
        );
        let bottom = card_h - 0.5;
        assert!(
            ring.iter()
                .any(|p| close(p[0], arrow) && close(p[1], bottom + MENU_TAIL_H)),
            "the ring turns down into the tip under the icon"
        );
        assert!(
            !ring.iter().any(|p| close(p[1], bottom)
                && p[0] > arrow - ARROW_HALF + 0.01
                && p[0] < arrow + ARROW_HALF - 0.01),
            "no point crosses the tail's base, so no line can close it off"
        );
    }

    #[test]
    fn a_card_that_would_overflow_flips_to_the_icons_right_edge() {
        // Icon [700, 748]: its left edge would run the card past 800 - 6, so its right edge does.
        let (place, arrow) = placement(700.0, 48.0, 100.0, height(1), (800.0, 600.0));
        let OverlayPlacement::Rect { x, .. } = place else {
            panic!()
        };
        assert_eq!(x, 748.0 - MENU_W);
        assert_eq!(
            arrow,
            724.0 - x,
            "the tail still points at the icon's centre"
        );
        assert!(
            arrow + ARROW_HALF <= MENU_W - MENU_PAD_X,
            "and its base stays inside the card"
        );
    }

    #[test]
    fn the_card_and_its_tail_stay_inside_both_display_edges() {
        // A 2 pt icon at the very left: the card cannot go past the gap, so the tail gives way
        // and keeps its base off the corner instead of pointing at the icon.
        let (left, arrow) = placement(1.0, 2.0, 100.0, height(1), (800.0, 600.0));
        let OverlayPlacement::Rect { x, .. } = left else {
            panic!()
        };
        assert_eq!(x, MENU_GAP);
        assert_eq!(arrow, ARROW_HALF + MENU_PAD_X);

        // A wide icon at the right edge flips the card and still leaves the tail inside.
        let (right, arrow) = placement(690.0, 96.0, 100.0, height(1), (800.0, 600.0));
        let OverlayPlacement::Rect { x, .. } = right else {
            panic!()
        };
        assert_eq!(x, 786.0 - MENU_W);
        assert_eq!(arrow, 738.0 - x);
        assert!(arrow + ARROW_HALF <= MENU_W - MENU_PAD_X);
    }

    #[test]
    fn the_height_counts_one_empty_row_or_one_row_per_window_plus_the_actions() {
        assert_eq!(
            height(0),
            2.0 * MENU_PAD_Y
                + MENU_TITLE_H
                + MENU_SEPARATOR_H
                + MENU_TITLE_GAP
                + MENU_ROW_H
                + MENU_ACTION_GAP
                + MENU_SEPARATOR_H
                + MENU_ACTION_PAD
                + MENU_ROW_H
                + MENU_TAIL_H
        );
        assert_eq!(
            height(1) - height(0),
            MENU_ROW_H,
            "one window row plus `Close` replaces the empty row"
        );
        assert_eq!(
            height(3) - height(1),
            2.0 * MENU_ROW_H,
            "two more windows, the same two actions"
        );
    }

    #[test]
    fn the_hole_is_the_whole_card_or_nothing() {
        let (place, _) = placement(300.0, 48.0, 100.0, height(2), (800.0, 600.0));
        let OverlayPlacement::Rect {
            x,
            y,
            width,
            height: card_height,
        } = place
        else {
            panic!()
        };
        assert_eq!(
            hole(place),
            Some(OutsideArea {
                holes: vec![[x, y, width, card_height]]
            }),
            "the card and its tail stay clickable"
        );
        assert_eq!(hole(OverlayPlacement::FullScreen), None);
    }

    #[test]
    fn a_window_row_focuses_and_closes_and_close_closes_every_window() {
        let (mut menu, fake) = open_menu_with(vec![window("1", true), window("2", false)]);
        menu.press(Row::Window(0));
        assert_eq!(fake.focused(), vec!["1"]);
        assert!(!menu.is_open());

        let (mut menu, fake) = open_menu_with(vec![window("1", false), window("2", false)]);
        menu.press(Row::Close);
        assert_eq!(fake.closed(), vec!["1", "2"]);
        assert!(!menu.is_open());
    }

    #[test]
    fn a_pin_row_writes_the_pin_id_and_its_cmd_and_closes() {
        let fake = FakePins::default();
        let mut menu = opened(
            pinned(),
            vec![window("1", false)],
            Some(fake.clone()),
            Arc::new(Fake::new(Vec::new())),
        );
        menu.press(Row::Pin);
        assert_eq!(
            fake.toggled.lock().unwrap().clone(),
            vec![Pin {
                id: "fixture-a".to_owned(),
                cmd: None
            }]
        );
        assert!(!menu.is_open());
    }

    #[test]
    fn a_stale_window_row_does_not_panic_and_still_closes() {
        let (mut menu, fake) = open_menu_with(vec![window("1", false)]);
        // A row press that outlives its snapshot: the id it named is no longer there.
        menu.press(Row::Window(4));
        assert!(fake.focused().is_empty(), "nothing to focus");
        assert!(!menu.is_open(), "the card closes either way");
    }

    #[test]
    fn a_count_change_or_a_vanished_running_app_closes_but_a_focus_change_marks() {
        let (mut menu, _) = open_menu_with(vec![window("1", true), window("2", false)]);
        menu.on_windows(&[window("1", false), window("2", true)]);
        assert!(menu.is_open());
        assert!(!menu.lines()[0].focused);
        assert!(menu.lines()[1].focused);

        menu.on_windows(&[window("1", true)]);
        assert!(!menu.is_open());

        // A dynamic entry that leaves the row closes even when the count happens to match.
        let mut dynamic_menu = opened(
            dynamic(),
            vec![window("1", false)],
            None,
            Arc::new(Fake::new(Vec::new())),
        );
        dynamic_menu.on_windows(&[]);
        assert!(!dynamic_menu.is_open());
    }

    #[test]
    fn the_cards_own_key_grab_does_not_clear_the_mark() {
        // Opening the card gives it on-demand keys, so the compositor reports no window focused;
        // that is the card's grab, not a user focus change.
        let (mut menu, _) = open_menu_with(vec![window("1", true), window("2", false)]);
        menu.on_windows(&[window("1", false), window("2", false)]);
        assert!(menu.is_open());
        assert!(
            menu.lines()[0].focused,
            "the mark the snapshot took survives the grab"
        );
        assert!(!menu.lines()[1].focused);

        menu.on_windows(&[window("1", false), window("2", true)]);
        assert!(menu.is_open());
        assert!(!menu.lines()[0].focused);
        assert!(
            menu.lines()[1].focused,
            "a user focus change still moves the mark"
        );
    }

    #[test]
    fn another_apps_focus_clears_the_mark_and_keeps_the_card() {
        let (mut menu, _) = open_menu_with(vec![window("1", true)]);
        let mut elsewhere = window("9", true);
        elsewhere.app_id = "fixture-b".to_owned();
        menu.on_windows(&[window("1", false), elsewhere]);
        assert!(menu.is_open(), "the count for this entry did not change");
        assert!(
            !menu.lines()[0].focused,
            "a focused window outside the entry clears the snapshot's mark"
        );
    }

    #[test]
    fn escape_and_an_outside_press_close_the_menu_and_no_other_key_does() {
        let mut tx = Tx::default();
        let (mut menu, _) = open_menu_with(vec![window("1", true)]);
        let escape = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(on_key(&mut menu, &escape, &mut tx));
        assert!(!menu.is_open());

        let (mut menu, _) = open_menu_with(vec![window("1", true)]);
        outside_press(&mut menu, PointerButton::Secondary, &mut tx);
        assert!(!menu.is_open(), "a second right press closes the card");

        let (mut menu, _) = open_menu_with(vec![window("1", true)]);
        let tab = KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        };
        assert!(!on_key(&mut menu, &tab, &mut tx));
        assert!(menu.is_open(), "the card claims only Escape");
    }

    #[test]
    fn the_bubble_draws_the_whole_surface_and_the_content_stops_at_the_card() {
        let (menu, size) = opened_render(pinned(), vec![window("1", true)]);
        let mut rt = Runtime::new(menu, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        let bubble = rt.presented("menu-bubble").expect("the bubble renders").0;
        assert_eq!(
            bubble,
            [0.0, 0.0, MENU_W, height(1)],
            "one shape draws the card and its point"
        );
        let card = rt.presented("menu-card").expect("the content renders").0;
        assert_eq!(
            card,
            [0.0, 0.0, MENU_W, height(1) - MENU_TAIL_H],
            "the rows keep the bubble's padding and never enter the tail's strip"
        );
        // The padding, the title and its separator and the one window row push the pin action
        // under the second separator.
        let pin = rt.presented("menu-pin").expect("the pin row renders").0;
        assert_eq!(
            pin,
            [
                MENU_PAD_X,
                MENU_PAD_Y
                    + MENU_TITLE_H
                    + MENU_SEPARATOR_H
                    + MENU_TITLE_GAP
                    + MENU_ROW_H
                    + MENU_ACTION_GAP
                    + MENU_SEPARATOR_H
                    + MENU_ACTION_PAD,
                MENU_W - 2.0 * MENU_PAD_X,
                MENU_ROW_H
            ],
            "the rows fill the card's padded width, in order from the title down"
        );
        let title_sep = rt
            .presented("menu-title-sep")
            .expect("the title separator renders")
            .0;
        assert_eq!(
            title_sep,
            [
                MENU_PAD_X,
                MENU_PAD_Y + MENU_TITLE_H,
                MENU_W - 2.0 * MENU_PAD_X,
                MENU_SEPARATOR_H
            ],
            "the title separator spans the content under the title"
        );
    }

    #[test]
    fn hovering_a_menu_row_washes_it_across_the_divider_width() {
        let (menu, size) = opened_render(pinned(), vec![window("1", true), window("2", false)]);
        let mut rt = Runtime::new(menu, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        let divider = rt
            .presented("menu-title-sep")
            .expect("the title divider renders")
            .0;
        let row = rt
            .presented("menu-row-0")
            .expect("the first window row renders")
            .0;
        assert_eq!(
            row[0], divider[0],
            "the row starts on the divider's left edge"
        );
        assert_eq!(row[2], divider[2], "the row spans the divider's width");

        rt.pointer_move(row[0] + row[2] / 2.0, row[1] + row[3] / 2.0);
        rt.frame(1.0 / 60.0);
        let lit = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("menu-row-0"))
            .expect("the hovered row renders");
        assert!(lit.hover > 0.0, "the row under the pointer lights up");
        assert_eq!(lit.rect[0], divider[0]);
        assert_eq!(
            lit.rect[2], divider[2],
            "the hover wash matches the dividers' width"
        );
        let other = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("menu-row-1"))
            .expect("the second window row renders");
        assert_eq!(other.hover, 0.0, "the other row stays unlit");
    }

    #[test]
    fn the_empty_row_sits_between_the_dividers_like_a_window_row() {
        let (menu, size) = opened_render(dynamic(), vec![]);
        let mut rt = Runtime::new(menu, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        let title_sep = rt.presented("menu-title-sep").expect("title divider").0;
        let empty = rt.presented("menu-empty").expect("empty row").0;
        let action_sep = rt.presented("menu-sep").expect("action divider").0;
        let above = empty[1] - (title_sep[1] + title_sep[3]);
        let below = action_sep[1] - (empty[1] + empty[3]);
        assert!(close(above, MENU_TITLE_GAP), "the title gap opens the list");
        assert!(
            close(below, above),
            "the empty row has the same air above and below ({above} vs {below})"
        );
    }

    #[test]
    fn the_card_has_roomy_internal_paddings_on_both_axes() {
        // AGS's inner paddings (card 8x12, title/rows 4 inside, title 6 above and below with a
        // 4 pt gap, actions 4 and 4) opened horizontally and trimmed vertically; the rows
        // themselves are tighter.
        assert_eq!((MENU_PAD_X, MENU_PAD_Y), (16.0, 10.0));
        assert_eq!(MENU_INSET_X, 6.0);
        assert_eq!(MENU_TITLE_GAP, 5.0);
        assert_eq!((MENU_ACTION_GAP, MENU_ACTION_PAD), (5.0, 5.0));
        assert_eq!(MENU_ROW_H, 20.0);
        assert_eq!((MENU_TITLE_PAD_TOP, MENU_TITLE_PAD_BOTTOM), (7.0, 6.0));
        assert_eq!(
            MENU_TITLE_H,
            16.875 + MENU_TITLE_PAD_TOP + MENU_TITLE_PAD_BOTTOM
        );
        assert_eq!(MENU_TITLE, 13.5);
        assert_eq!(TITLE.size, 13.5);
        assert_eq!(TITLE.weight, 900.0);
    }

    #[test]
    fn the_menu_draws_its_title_rows_and_actions() {
        let (menu, size) = opened_render(pinned(), vec![window("1", true), window("2", false)]);
        let tree = tree_of(menu, size);
        for name in ["FIXTURE A", "Window 1", "Window 2", "Unpin It", "Close"] {
            assert!(named(&tree, name).is_some(), "missing {name}");
        }
        assert!(
            named(&tree, "Fixture A").is_none(),
            "the title is upper-cased like the AGS card"
        );
    }

    #[test]
    fn a_dynamic_entry_without_windows_draws_pin_it_and_no_close() {
        let (menu, size) = opened_render(dynamic(), vec![]);
        let tree = tree_of(menu, size);
        assert!(named(&tree, "Pin It").is_some());
        assert!(named(&tree, "No windows").is_some());
        assert!(named(&tree, "Close").is_none());
    }

    #[test]
    fn the_menu_surface_follows_theme_and_glass_and_set_appearance_updates_it() {
        let solid = Menu::new(None, None, Theme::Dark, false);
        assert_eq!(
            solid.surface_colors(),
            (theme::pill(false, Theme::Dark), theme::border(false, Theme::Dark))
        );
        let mut menu = Menu::new(None, None, Theme::Light, true);
        assert_eq!(
            menu.surface_colors(),
            (theme::pill(true, Theme::Light), theme::border(true, Theme::Light))
        );
        assert!(menu.set_appearance(Theme::Dark, true));
        assert_eq!(
            menu.surface_colors(),
            (theme::pill(true, Theme::Dark), theme::border(true, Theme::Dark))
        );
        assert!(!menu.set_appearance(Theme::Dark, true));
        assert!(menu.set_appearance(Theme::Light, false));
        assert_eq!(
            menu.surface_colors(),
            (theme::pill(false, Theme::Light), theme::border(false, Theme::Light))
        );
    }

    #[test]
    fn the_empty_row_is_smaller_and_muted() {
        let (menu, size) = opened_render(dynamic(), vec![]);
        let mut rt = Runtime::new(menu, view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        let empty = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some("No windows"))
            .expect("the empty row draws its label");
        let style = empty.text_style.expect("the label has a resolved style");
        assert_eq!(style.size, 10.0);
        assert_eq!(style.weight, 400.0);
        assert_eq!(empty.text_color, Some(theme::muted(Theme::Dark)));
    }
}
