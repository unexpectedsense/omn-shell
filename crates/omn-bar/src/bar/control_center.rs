//! The control centre popup: its state, lifecycle and view.
//!
//! One per display. The bar hands it the button's rect and shows the card below it; the card is
//! an overlay of its own so the Wi-Fi panel and this one never share state.

use std::sync::Arc;

use rune::{
    Cx, Cursor, El, Family, Key, KeyEvent, OutsideArea, OverlayHandle, OverlayPlacement,
    PointerButton, TextStyle, Tx, WindowBackdrop, col, el, row, text, tok,
};

use crate::i18n::{self, Msg};
use crate::theme::palette;
use crate::theme::settings;
use crate::ui::toggle;
use crate::ui::panel;

use super::settings_icon;
use super::widgets;

/// The card's width and its height bounds, and the gap under the bar button.
pub const PANEL_W: f32 = 220.0;
pub const MIN_H: f32 = 110.0;
pub const MAX_H: f32 = 320.0;
pub const PANEL_GAP: f32 = 6.0;

/// The header's settings button hit area and glyph size.
const SETTINGS_BUTTON: f32 = 24.0;
/// The shared settings window's binary; it focuses an existing window over its own socket.
const SETTINGS_COMMAND: &str = "omn-settings-app";

type Launcher = Arc<dyn Fn(Vec<String>) + Send + Sync>;

/// The card's title: Inter at its blackest cut, like the Wi-Fi card's heading.
const TITLE: TextStyle = TextStyle::new(13.0, 900.0).family(Family::Named("Inter"));
/// The section label: light and a step under body size, so it separates rather than competes.
const SECTION: TextStyle = TextStyle::new(10.5, 300.0).family(Family::Named("Inter"));
/// The row label beside a switch: the bar's body face, a step under the section label.
const LABEL: TextStyle = TextStyle::new(11.0, 400.0).family(Family::Named("Inter"));

/// The card's own state, one per display.
pub struct State {
    pub palette: palette::Palette,
    pub open: bool,
    pub handle: Option<OverlayHandle<State>>,
    pub trigger: [f32; 4],
    /// Bar rects that must keep receiving clicks while the card is open, such as the Wi-Fi
    /// module; the bar decides what each one does.
    pub pass_through: Vec<[f32; 4]>,
    pub origin: (f32, f32),
    pub card: [f32; 4],
    pub max_height: f32,
    /// The shared popup border weight the card's switch drives.
    pub borders: settings::Borders,
    /// The saved language, shared with the rest of the bar.
    pub language: settings::Language,
    /// Whether the language list is dropped down.
    pub language_open: bool,
    /// Where the header's settings button sends its command; tests inject a recorder.
    launch: Launcher,
}

impl State {
    /// A closed card for one display; the overlay handle arrives when it is created.
    pub fn for_display(
        palette: palette::Palette,
        borders: settings::Borders,
        language: settings::Language,
    ) -> State {
        State {
            palette,
            open: false,
            handle: None,
            trigger: [0.0; 4],
            pass_through: Vec::new(),
            origin: (0.0, 0.0),
            // Start at the cap: until the card reports its own height, an over-covering hole is
            // safer than one that lets a press inside the card act outside it.
            card: [0.0, 0.0, PANEL_W, MAX_H],
            max_height: MAX_H,
            borders,
            language,
            language_open: false,
            launch: Arc::new(|command| widgets::launch(command)),
        }
    }

    /// Installs the overlay handle once `App::overlay` has created it.
    pub fn set_handle(&mut self, handle: OverlayHandle<State>) {
        self.handle = Some(handle);
    }

    /// Opens under the trigger, or closes if already open; returns whether it is now open.
    pub fn toggle(&mut self, display_width: f32) -> bool {
        if self.open {
            shut(self);
            return false;
        }
        self.open = true;
        // A card remembered from another layout must not poke past what this display allows.
        self.card[3] = self.card[3].clamp(MIN_H, self.max_height.max(MIN_H));
        let placed = placement(self.trigger, display_width);
        if let OverlayPlacement::Rect { x, y, .. } = placed {
            self.origin = (x, y);
        }
        if let Some(handle) = &self.handle {
            handle.set_placement(Some(placed));
            handle.show();
            handle.request_keys();
            handle.set_outside(Some(self.panel_hole()));
        }
        true
    }

    /// Keeps the outside catcher's card hole in step with the laid-out card.
    pub fn card_layout(&mut self, rect: [f32; 4]) {
        if !self.open {
            return;
        }
        self.card = rect;
        if let Some(handle) = &self.handle {
            handle.set_outside(Some(self.panel_hole()));
        }
    }

    /// The click-through holes: the bar button, any rects the card must not swallow, and the
    /// card as it was last laid out.
    fn panel_hole(&self) -> OutsideArea {
        let mut pass_through = Vec::with_capacity(self.pass_through.len() + 1);
        pass_through.push(self.trigger);
        pass_through.extend_from_slice(&self.pass_through);
        panel::outside_area(self.origin, self.card, &pass_through)
    }
}

/// Where the card opens: against the display's right edge, six points in.
pub fn placement(trigger: [f32; 4], display_width: f32) -> OverlayPlacement {
    let x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP);
    let y = trigger[1] + trigger[3] + PANEL_GAP;
    OverlayPlacement::Rect {
        x,
        y,
        width: PANEL_W,
        height: MIN_H,
    }
}

/// The shared close path; `false` means there was no overlay to hide.
fn shut(state: &mut State) -> bool {
    if !state.open {
        return true;
    }
    state.open = false;
    state.language_open = false;
    match &state.handle {
        Some(handle) => {
            handle.release_keys();
            handle.set_outside(None);
            handle.hide();
            true
        }
        None => false,
    }
}

/// Closes once, or the preview window when there is no overlay.
pub fn close(state: &mut State, tx: &mut Tx) {
    if !shut(state) {
        tx.close_window();
    }
}

/// Escape closes the card.
pub fn escape(state: &mut State) -> bool {
    shut(state);
    true
}

/// The card's keys: Escape closes.
pub fn on_key(state: &mut State, event: &KeyEvent, _tx: &mut Tx) -> bool {
    match event.key {
        Key::Escape => {
            escape(state);
            true
        }
        _ => false,
    }
}

/// A press outside the card and the button dismisses the card.
pub fn outside_press(state: &mut State, button: PointerButton, tx: &mut Tx) {
    if button == PointerButton::Primary {
        close(state, tx);
    }
}

/// The shared popup border weight, saved when it flips.
pub fn flip_switch(state: &mut State) {
    state.borders.flip();
}

/// Toggles the shared light/dark theme, saving it and repainting every surface.
pub fn flip_theme_switch(state: &mut State) {
    state.borders.set_light(!state.borders.light());
}

/// Toggles the shared frosted glass treatment, saving it and repainting every surface.
pub fn flip_glass_switch(state: &mut State) {
    state.borders.set_glass(!state.borders.glass());
}

/// Launches the settings window off the UI thread and closes the card.
fn open_settings(state: &mut State) {
    (state.launch)(vec![SETTINGS_COMMAND.to_owned()]);
    shut(state);
}

/// The header's compact settings button: just the cog, with no tile or hover wash.
fn settings_button(colors: &palette::Colors) -> El {
    let label = i18n::t(Msg::ControlSettings);
    row()
        .key("control-settings")
        .size(SETTINGS_BUTTON, SETTINGS_BUTTON)
        .items_center()
        .justify_center()
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(label.clone())
        .help(label)
        .on_press(open_settings)
        .child(settings_icon::view(SETTINGS_BUTTON, colors.base))
}

/// The selector's rows: `Automatic` first, then one per catalog.
fn language_rows() -> Vec<(String, String)> {
    let mut rows = vec![(
        settings::DEFAULT_LANGUAGE.to_owned(),
        i18n::t(Msg::ControlLanguageAuto),
    )];
    rows.extend(i18n::choices().into_iter().map(|choice| {
        (
            choice.code,
            format!("{} ({})", choice.name, choice.abbr),
        )
    }));
    rows
}

/// What the closed selector shows: `Automatic`, or the saved catalog's name and abbreviation.
fn current_label(state: &State) -> String {
    let setting = state.language.setting();
    if setting != settings::DEFAULT_LANGUAGE
        && let Some(choice) = i18n::choices().into_iter().find(|choice| choice.code == setting)
    {
        return format!("{} ({})", choice.name, choice.abbr);
    }
    i18n::t(Msg::ControlLanguageAuto)
}

/// Opens or closes the language list.
fn toggle_language_menu(state: &mut State) {
    state.language_open = !state.language_open;
}

/// Saves a language choice and closes the list; the active catalog follows in `select_language`.
fn choose_language(state: &mut State, code: &str) {
    state.language.set(code);
    state.language_open = false;
}

/// Applies a language choice at once: the saved setting, the active catalog and a repaint of
/// every surface (through [`i18n::on_change`]).
pub fn select_language(state: &mut State, code: &str) {
    choose_language(state, code);
    i18n::select(code);
}

/// The Language section: a section label, the value as a button, and the list while it is open.
fn language_section(state: &State, colors: &palette::Colors, t: &tok::Theme) -> El {
    let current = current_label(state);
    let mut trigger = row()
        .w_full()
        .h(28.0)
        .items_center()
        .gap(4.0)
        .px(6.0)
        .radius(4.0)
        .border(1.0, colors.divider)
        .hit()
        .cursor(Cursor::Pointer)
        .role("button")
        .label(format!("{}: {current}", i18n::t(Msg::ControlLanguage)))
        .on_press(|state: &mut State| toggle_language_menu(state))
        .child(
            text(current)
                .font(LABEL)
                .color(colors.base)
                .grow(1.0)
                .truncate(),
        );
    trigger = trigger.hover(t.hover);
    let mut section = col()
        .w_full()
        .gap(4.0)
        .child(
            text(i18n::t(Msg::ControlLanguage))
                .font(SECTION)
                .color(colors.variant)
                .px(6.0)
                .pt(4.0)
                .pb(2.0),
        )
        .child(trigger);
    if state.language_open {
        for (code, label) in language_rows() {
            let active = state.language.setting() == code;
            let pressed = code.clone();
            let shown = label.clone();
            let mut row_el = row()
                .w_full()
                .h(26.0)
                .items_center()
                .px(6.0)
                .radius(4.0)
                .hit()
                .cursor(Cursor::Pointer)
                .role("radio")
                .checked(active)
                .label(label)
                .on_press(move |state: &mut State| select_language(state, &pressed))
                .child(
                    text(shown)
                        .font(LABEL)
                        .color(if active { colors.base } else { colors.variant })
                        .grow(1.0)
                        .truncate(),
                );
            if active {
                row_el = row_el.fill(t.control_off);
            }
            section = section.child(row_el);
        }
    }
    section
}

/// One label + switch row in the Look & feel section.
fn look_switch(
    label: String,
    on: bool,
    colors: &palette::Colors,
    switches: &toggle::ToggleColors,
    action: fn(&mut State),
) -> El {
    row()
        .w_full()
        .h(28.0)
        .items_center()
        .justify_between()
        .px(6.0)
        .child(text(label.clone()).font(LABEL).color(colors.base))
        .child(
            toggle::view(on, switches)
                .hit()
                .cursor(Cursor::Pointer)
                .role("switch")
                .label(label)
                .checked(on)
                .on_press(action),
        )
}

/// The card: a title, its Look & feel switches and the language selector.
pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    let dark = state.borders.dark();
    let effects = state.borders.popups_effects();
    let colors = state.palette.colors(dark);
    let supported = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let backend = crate::theme::effects::resolve(effects.mode, supported);
    let tint = crate::theme::effects::tint(&state.palette, dark, effects, backend);
    let switches = toggle::toggle_colors(dark, colors.accent);
    let t = tok::theme(dark);
    let card = col()
        .w(PANEL_W)
        .padding(12.0)
        .gap(6.0)
        .on_layout(|state: &mut State, rect| state.card_layout(rect))
        .fill(tint)
        .radius(6.0)
        .border(
            crate::theme::effects::border_width(effects, state.borders.width()),
            colors.divider,
        )
        .child(
            row()
                .h(28.0)
                .items_center()
                .child(
                    text(i18n::t(Msg::ControlTitle))
                        .font(TITLE)
                        .color(colors.heading)
                        .grow(1.0),
                )
                .child(settings_button(&colors)),
        )
        .child(el().w_full().h(1.0).fill(colors.divider))
        .child(
            col()
                .w_full()
                .gap(4.0)
                .child(
                    text(i18n::t(Msg::ControlLookAndFeel))
                        .font(SECTION)
                        .color(colors.variant)
                        .px(6.0)
                        .pt(4.0)
                        .pb(2.0),
                )
                .child(look_switch(
                    i18n::t(Msg::ControlThickBorders),
                    state.borders.thick(),
                    &colors,
                    &switches,
                    flip_switch,
                ))
                .child(look_switch(
                    i18n::t(Msg::ControlLightTheme),
                    state.borders.light(),
                    &colors,
                    &switches,
                    flip_theme_switch,
                ))
                .child(look_switch(
                    i18n::t(Msg::ControlGlass),
                    state.borders.glass(),
                    &colors,
                    &switches,
                    flip_glass_switch,
                )),
        )
        .child(language_section(state, &colors, &t));
    crate::theme::effects::apply_card(card, effects, dark, supported, 6.0)
}

#[cfg(test)]
mod tests {
    use rune::{Color, Mods, OverlayPlacement, PointerButton, Tx};

    use super::*;

    fn state() -> State {
        let mut state = State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            settings::Language::detached(settings::DEFAULT_LANGUAGE),
        );
        state.max_height = 300.0;
        state
    }

    #[test]
    fn the_card_sits_six_points_inside_the_right_edge() {
        let placed = placement([900.0, 0.0, 30.0, 33.0], 1280.0);
        assert_eq!(
            placed,
            OverlayPlacement::Rect {
                x: 1054.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
    }

    #[test]
    fn a_narrow_display_keeps_the_card_six_points_in() {
        let placed = placement([0.0, 0.0, 10.0, 33.0], 200.0);
        assert_eq!(
            placed,
            OverlayPlacement::Rect {
                x: 6.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
    }

    #[test]
    fn pressing_the_icon_twice_closes_the_card() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        assert!(state.toggle(1280.0));
        assert_eq!(state.origin, (1054.0, 39.0));
        assert!(!state.toggle(1280.0));
        assert!(!state.open);
    }

    #[test]
    fn the_border_preference_keeps_its_state_across_reopen() {
        let mut state = state();
        flip_switch(&mut state);
        state.toggle(1280.0);
        state.toggle(1280.0);
        assert!(!state.borders.thick());
        state.toggle(1280.0);
        assert!(
            !state.borders.thick(),
            "the popup remembers the switch, not resets it"
        );
    }

    #[test]
    fn a_remembered_taller_card_is_clamped_to_the_display_cap() {
        let mut state = state();
        state.card[3] = 900.0;
        state.toggle(1280.0);
        assert_eq!(state.card[3], 300.0);
    }

    #[test]
    fn the_hole_follows_the_laid_out_card_only_while_open() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        state.card_layout([0.0, 0.0, PANEL_W, 140.0]);
        assert_eq!(
            state.card[3], MAX_H,
            "a closed card ignores layout and keeps the cap"
        );
        state.toggle(1280.0);
        state.card_layout([2.0, 3.0, PANEL_W, 140.0]);
        assert_eq!(state.card, [2.0, 3.0, PANEL_W, 140.0]);
        assert_eq!(
            state.panel_hole().holes[1],
            [state.origin.0 + 2.0, state.origin.1 + 3.0, PANEL_W, 140.0]
        );
    }

    #[test]
    fn the_first_open_hole_starts_at_the_display_cap() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        assert!(state.toggle(1280.0));
        assert_eq!(state.card[3], 300.0);
        assert_eq!(
            state.panel_hole().holes[1],
            [1054.0, 39.0, PANEL_W, 300.0]
        );
    }

    #[test]
    fn the_switch_flips_the_shared_border() {
        let mut state = state();
        assert_eq!(state.borders.width(), settings::THICK_WIDTH);
        flip_switch(&mut state);
        assert!(!state.borders.thick());
        assert_eq!(state.borders.width(), settings::THIN_WIDTH);
        flip_switch(&mut state);
        assert!(state.borders.thick());
    }

    #[test]
    fn closing_without_an_overlay_falls_back_to_the_window() {
        let mut state = state();
        state.open = true;
        let mut tx = Tx::default();
        close(&mut state, &mut tx);
        assert!(!state.open, "the preview window gets the close request");
    }

    #[test]
    fn the_hole_keeps_a_pass_through_icon_clickable() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 30.0, 33.0];
        state.pass_through = vec![[1250.0, 0.0, 26.0, 24.0]];
        state.toggle(1280.0);
        state.card_layout([0.0, 0.0, PANEL_W, 116.0]);
        assert_eq!(
            state.panel_hole().holes,
            vec![
                [900.0, 0.0, 30.0, 33.0],
                [1250.0, 0.0, 26.0, 24.0],
                [1054.0, 39.0, PANEL_W, 116.0]
            ]
        );
    }

    #[test]
    fn escape_and_a_primary_press_close_but_other_buttons_do_not() {
        let mut state = state();
        state.toggle(1280.0);
        assert!(escape(&mut state));
        assert!(!state.open);

        state.toggle(1280.0);
        let mut tx = Tx::default();
        outside_press(&mut state, PointerButton::Secondary, &mut tx);
        assert!(state.open, "a secondary press leaves the card alone");
        outside_press(&mut state, PointerButton::Primary, &mut tx);
        assert!(!state.open);
    }

    #[test]
    fn the_language_trigger_names_the_saved_catalog() {
        let state = state();
        assert_eq!(current_label(&state), "Automatic");
        state.language.set("es");
        assert_eq!(current_label(&state), "Español (ES)");
        state.language.set("gone");
        assert_eq!(
            current_label(&state),
            "Automatic",
            "a catalog that disappeared reads as automatic"
        );
    }

    #[test]
    fn the_language_menu_lists_automatic_then_each_catalog() {
        let rows = language_rows();
        assert_eq!(rows[0], ("auto".to_owned(), "Automatic".to_owned()));
        assert!(
            rows.iter()
                .any(|(code, label)| code == "en" && label == "English (EN)")
        );
        assert!(
            rows.iter()
                .any(|(code, label)| code == "es" && label == "Español (ES)")
        );
    }

    #[test]
    fn choosing_a_language_saves_it_and_closes_the_menu() {
        let mut state = state();
        state.language_open = true;
        choose_language(&mut state, "es");
        assert_eq!(state.language.setting(), "es");
        assert!(!state.language_open);
        choose_language(&mut state, settings::DEFAULT_LANGUAGE);
        assert_eq!(state.language.setting(), settings::DEFAULT_LANGUAGE);
    }

    #[test]
    fn the_menu_starts_closed_and_toggles() {
        let mut state = state();
        assert!(!state.language_open);
        toggle_language_menu(&mut state);
        assert!(state.language_open);
        toggle_language_menu(&mut state);
        assert!(!state.language_open);
    }

    #[test]
    fn a_card_without_an_overlay_still_saves_the_choice() {
        let mut state = state();
        state.language = settings::Language::detached(settings::DEFAULT_LANGUAGE);
        choose_language(&mut state, "en");
        assert_eq!(state.language.setting(), "en");
    }

    fn accessibility_names(node: &serde_json::Value, names: &mut Vec<String>) {
        if let Some(name) = node.get("name").and_then(serde_json::Value::as_str) {
            names.push(name.to_owned());
        }
        if let Some(children) = node.get("children").and_then(serde_json::Value::as_array) {
            for child in children {
                accessibility_names(child, names);
            }
        }
    }

    #[test]
    fn the_open_menu_lists_automatic_and_every_catalog() {
        let mut state = state();
        state.language_open = true;
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 300.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let mut names = Vec::new();
        accessibility_names(&tree, &mut names);
        for name in ["Automatic", "English (EN)", "Español (ES)"] {
            assert!(names.iter().any(|name_| name_ == name), "{names:?}");
        }
    }

    #[test]
    fn closing_the_card_folds_the_language_menu_away() {
        let mut state = state();
        state.toggle(1280.0);
        toggle_language_menu(&mut state);
        assert!(state.language_open);
        escape(&mut state);
        assert!(!state.open);
        assert!(!state.language_open, "a reopen starts from the closed menu");
    }

    #[test]
    fn escape_is_the_only_key_the_card_claims() {
        let mut state = state();
        state.toggle(1280.0);
        let mut tx = Tx::default();
        let event = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        assert!(on_key(&mut state, &event, &mut tx));
        assert!(!state.open);
        let tab = KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        };
        assert!(!on_key(&mut state, &tab, &mut tx));
    }
    #[test]
    fn theme_and_glass_switches_flip_the_shared_handle() {
        let mut state = state();
        assert!(state.borders.dark() && state.borders.glass());
        flip_theme_switch(&mut state);
        assert!(state.borders.light() && !state.borders.dark());
        flip_glass_switch(&mut state);
        assert!(!state.borders.glass());
        flip_theme_switch(&mut state);
        flip_glass_switch(&mut state);
        assert!(state.borders.dark() && state.borders.glass());
    }

    #[test]
    fn the_card_lists_light_theme_and_glass_switches() {
        let state = state();
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 300.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let tree = rt.accessibility_json();
        let mut names = Vec::new();
        accessibility_names(&tree, &mut names);
        for name in ["Light theme", "Glass", "Thick borders"] {
            assert!(names.iter().any(|name_| name_ == name), "{name} in {names:?}");
        }
    }

    #[test]
    fn the_settings_button_paints_only_the_cog_without_a_tile() {
        let state = state();
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 300.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let find = |rt: &rune::Runtime<State>| {
            rt.elements()
                .into_iter()
                .find(|element| element.key.as_deref() == Some("control-settings"))
                .expect("the settings button renders")
        };
        let button = find(&rt);
        assert_eq!(button.fill, Color::TRANSPARENT, "the button has no tile fill");
        assert_eq!(button.radius, 0.0, "the button has no rounded tile");
        let rect = button.rect;
        let x = rect[0] + rect[2] / 2.0;
        let y = rect[1] + rect[3] / 2.0;
        rt.pointer_move(x, y);
        rt.frame(1.0 / 60.0);
        let hovered = find(&rt);
        assert_eq!(
            hovered.fill,
            Color::TRANSPARENT,
            "hovering draws no background"
        );
        assert_eq!(hovered.hover, 0.0, "the button has no hover wash");
    }

    #[test]
    fn the_header_has_a_compact_settings_button_with_an_accessible_name() {
        let state = state();
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 300.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let button = rt
            .elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some("control-settings"))
            .expect("the settings button renders");
        assert_eq!(button.role, "button");
        assert_eq!(button.label.as_deref(), Some("Settings"));
        assert_eq!(button.help.as_deref(), Some("Settings"));
        assert_eq!((button.rect[2], button.rect[3]), (SETTINGS_BUTTON, SETTINGS_BUTTON));
        assert!(
            (button.rect[0] + button.rect[2] - (PANEL_W - 12.0)).abs() < 0.5,
            "the button sits at the header's right edge: {:?}",
            button.rect
        );
        assert!(
            button.rect[1] >= 12.0 && button.rect[1] + button.rect[3] <= 12.0 + 28.0,
            "the button stays inside the 28 pt header row: {:?}",
            button.rect
        );
    }

    #[test]
    fn pressing_the_settings_button_launches_the_app_and_closes_the_card() {
        let mut state = state();
        state.open = true;
        let commands = Arc::new(std::sync::Mutex::new(Vec::<Vec<String>>::new()));
        let seen = Arc::clone(&commands);
        state.launch = Arc::new(move |command| {
            seen.lock()
                .expect("the fake launcher's command list")
                .push(command);
        });
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, 300.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let rect = rt
            .presented("control-settings")
            .expect("the settings button is hit-testable")
            .0;
        let x = rect[0] + rect[2] / 2.0;
        let y = rect[1] + rect[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.open, "the card closes after launching settings");
        assert_eq!(
            commands
                .lock()
                .expect("the fake launcher's command list")
                .as_slice(),
            &[vec!["omn-settings-app".to_owned()]]
        );
    }
}
