//! The settings window's drawing: the glass card, the sidebar and the Bar/Dock pages.

use omn_config::Mode;
use rune::{
    Align, Color, Cursor, Cx, El, Family, HasPopup, Key, KeyEvent, Mods, ScrollSpec, Side, Spring,
    SystemMaterial, TextStyle, Tx, WindowBackdrop, col, el, row, text,
};

use crate::app::{App, LangChoice, MonitorRow, Page, SIDEBAR_W};
use crate::icons::{self, SidebarIcon};
use crate::theme::{self, Colors};

const TITLE: TextStyle = TextStyle::new(16.0, 700.0).family(Family::Named("Inter"));
const PAGE_TITLE: TextStyle = TextStyle::new(21.0, 700.0).family(Family::Named("Inter"));
const SECTION: TextStyle = TextStyle::new(11.0, 600.0).family(Family::Named("Inter"));
const LABEL: TextStyle = TextStyle::new(12.0, 500.0).family(Family::Named("Inter"));
/// Inactive sidebar rows: about 20% smaller than the selected row's `LABEL` size.
const NAV_IDLE: TextStyle = TextStyle::new(9.6, 500.0).family(Family::Named("Inter"));
const VALUE: TextStyle = TextStyle::new(11.5, 400.0).family(Family::Named("Inter"));
const SMALL: TextStyle = TextStyle::new(10.5, 400.0).family(Family::Named("Inter"));
const HINT: TextStyle = TextStyle::new(11.0, 400.0).family(Family::Named("Inter"));
/// The dock switch rows' label, compact and smaller than the section rows.
const SWITCH_LABEL: TextStyle = TextStyle::new(10.0, 500.0).family(Family::Named("Inter"));
/// The tiny on/off word inside a switch pill.
const SWITCH_WORD: TextStyle = TextStyle::new(8.5, 600.0).family(Family::Named("Inter"));
/// The Lens placeholder: large and light, so the variable Inter face supplies the thin weight.
const COMING_SOON: TextStyle =
    TextStyle::new(36.0, 100.0).family(Family::Named("Inter Variable, Inter"));

/// Room around the card for its shadow, in points. The shadow spends its whole falloff inside
/// this margin so it never meets the window edge.
const SHADOW_PAD: f32 = 24.0;
/// The card's drop shadow: a short downward offset and a tight blur (half the old reach), so
/// the halo reads as a defined edge instead of a wide, banded haze.
const SHADOW_OFFSET_Y: f32 = 3.0;
const SHADOW_BLUR: f32 = 14.0;
/// The open language listbox matches the combobox trigger's width.
const LANGUAGE_MENU_W: f32 =
    crate::app::WIDTH - 2.0 * SHADOW_PAD - SIDEBAR_W - 2.0 * 18.0;
/// Dropdown row height, spacing and padding.
const LANGUAGE_ROW_H: f32 = 28.0;
const LANGUAGE_ROW_GAP: f32 = 2.0;
const LANGUAGE_LIST_PAD: f32 = 4.0;
/// The open listbox's maximum height: six rows and a hint of the next.
const LANGUAGE_LIST_MAX_H: f32 = 180.0;

pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = !s.light_theme;
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let c = theme::colors(dark, blur, &s.palette);

    let mut card = row()
        .key("settings-card")
        .w_full()
        .h_full()
        .radius(theme::OUTER_RADIUS)
        .shadow(SHADOW_OFFSET_Y, SHADOW_BLUR, c.shadow);
    if blur {
        card = card.system_material(SystemMaterial::Glass);
    }

    let sidebar = col()
        .key("settings-sidebar")
        .w(SIDEBAR_W)
        .h_full()
        .px(4.0)
        .py(14.0)
        .gap(2.0)
        .corners([theme::OUTER_RADIUS, 0.0, 0.0, theme::OUTER_RADIUS])
        .fill(c.sidebar_fill)
        .gradient(c.sidebar_sheen, Color::TRANSPARENT)
        .child(
            row()
                .key("settings-brand")
                .h(38.0)
                .px(6.0)
                .items_center()
                .child(text("Settings").font(TITLE).color(c.heading)),
        )
        .child(nav_row(s, &c, Page::Bar, "Bar", "nav-bar"))
        .child(nav_row(s, &c, Page::Dock, "Dock", "nav-dock"))
        .child(nav_row(s, &c, Page::Lens, "Lens", "nav-lens"))
        .child(el().grow(1.0));

    let mut content = col()
        .key("settings-content")
        .grow(1.0)
        .h_full()
        .px(18.0)
        .py(14.0)
        .gap(10.0)
        .corners([0.0, theme::OUTER_RADIUS, theme::OUTER_RADIUS, 0.0])
        .fill(c.outer_fill)
        .child(header(s, &c));
    match s.page {
        Page::Dock => content = content.child(dock_page(s, &c)),
        Page::Bar => content = content.child(bar_page(s, &c)),
        Page::Lens => content = content.child(lens_page(&c)),
    }
    if let Some(error) = &s.error {
        content = content.child(error_banner(error, &c));
    }

    let outline = el()
        .key("settings-outline")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .radius(theme::OUTER_RADIUS)
        .border(1.0, c.outer_border);

    card = card.child(sidebar).child(content).child(outline);
    let base = col()
        .key("settings-base")
        .w_full()
        .h_full()
        .padding(SHADOW_PAD)
        .child(card);

    let mut overlays = Vec::new();
    if s.language_open {
        overlays.push(language_scrim());
        overlays.push(language_listbox(s, &c));
    }
    el()
        .key("settings-root")
        .w_full()
        .h_full()
        .child(base)
        .children(overlays)
}

fn header(s: &App, c: &Colors) -> El {
    let title = match s.page {
        Page::Bar => "Bar",
        Page::Dock => "Dock",
        Page::Lens => "Lens",
    };
    let close = row()
        .key("settings-close")
        .w(28.0)
        .h(28.0)
        .radius(theme::CONTROL_RADIUS)
        .items_center()
        .justify_center()
        .hit()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .role("button")
        .label("Close")
        .no_window_drag()
        .on_press_tx(|_: &mut App, tx| tx.close_window())
        .child(icons::close(c.text.alpha(0.60)));
    row()
        .key("settings-header")
        .w_full()
        .h(38.0)
        .items_center()
        .justify_between()
        .window_drag()
        .child(text(title).font(PAGE_TITLE).color(c.heading))
        .child(close)
}

fn nav_row(s: &App, c: &Colors, page: Page, label: &str, key: &str) -> El {
    let active = s.page == page;
    let color = if active { c.heading } else { c.text };
    let icon = match page {
        Page::Bar => SidebarIcon::Bar,
        Page::Dock => SidebarIcon::Dock,
        Page::Lens => SidebarIcon::Lens,
    };
    let mut item = row()
        .key(key)
        .w_full()
        .py(4.0)
        .px(10.0)
        .gap(8.0)
        .items_center()
        .radius(theme::NAV_RADIUS)
        .hit()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(1.5, 1.0, c.accent)
        .role("radio")
        .label(label)
        .checked(active)
        .on_press(move |state: &mut App| state.set_page(page));
    if active {
        item = item.fill(c.row_selected);
    } else {
        item = item.hover(c.row_hover);
    }
    item.child(icons::view(icon, color)).child(
        text(label)
            .font(if active { LABEL } else { NAV_IDLE })
            .color(color.alpha(0.85)),
    )
}

fn section_label(label: &str, c: &Colors) -> El {
    text(label)
        .font(SECTION)
        .color(c.muted)
        .px(2.0)
        .pt(2.0)
}

fn tile(child: El, c: &Colors) -> El {
    col()
        .w_full()
        .radius(theme::TILE_RADIUS)
        .fill(c.tile_fill)
        .border(1.0, c.tile_border)
        .padding(6.0)
        .child(child)
}

fn dock_page(s: &App, c: &Colors) -> El {
    let mode_tile = tile(
        col()
            .w_full()
            .gap(2.0)
            .child(choice_row(
                "monitors-all",
                "All monitors",
                s.monitors.mode == Mode::All,
                c,
                |state| state.choose_monitor_mode(Mode::All),
            ))
            .child(choice_row(
                "monitors-selected",
                "Selected monitors",
                s.monitors.mode == Mode::Selected,
                c,
                |state| state.choose_monitor_mode(Mode::Selected),
            )),
        c,
    );

    let mut page = col()
        .key("dock-page")
        .w_full()
        .grow(1.0)
        .gap(8.0)
        .child(section_label("Monitors", c))
        .child(mode_tile);

    if s.displays.is_empty() {
        page = page.child(empty_line("No displays detected", c));
    }

    if s.monitors.mode == Mode::Selected {
        let rows = s.monitor_rows();
        if !rows.is_empty() {
            let mut list = col().w_full().gap(2.0);
            for (index, row_info) in rows.iter().enumerate() {
                list = list.child(monitor_row(index, row_info, c));
            }
            page = page.child(tile(list, c));
        }
        if rows.iter().any(|row| row.unnamed) {
            page = page.child(empty_line(
                "Unnamed displays cannot be selected by name.",
                c,
            ));
        }
        if s.nothing_selected() {
            page = page.child(empty_line(
                "No monitor is selected; the bar and dock will be hidden on every monitor.",
                c,
            ));
        } else if s.none_connected() {
            page = page.child(empty_line(
                "None of the selected monitors is connected.",
                c,
            ));
        }
    }
    let words = s.switch_words();
    page = page
        .child(section_label("Appearance", c))
        .child(
            col()
                .w_full()
                .gap(0.0)
                .child(switch_row(
                    "light-theme-switch",
                    "Light theme",
                    s.light_theme,
                    words,
                    c,
                    |state| state.toggle_light_theme(),
                ))
                .child(switch_row(
                    "glass-switch",
                    "Glass",
                    s.glass,
                    words,
                    c,
                    |state| state.toggle_glass(),
                ))
                .child(switch_row(
                    "dots-switch",
                    "Show dots",
                    s.dots,
                    words,
                    c,
                    |state| state.toggle_dots(),
                ))
                .child(switch_row(
                    "tooltip-switch",
                    "Show tooltip",
                    s.tooltip,
                    words,
                    c,
                    |state| state.toggle_tooltip(),
                )),
        );
    page
}

fn switch_row(
    key: &str,
    label: &str,
    on: bool,
    words: (&str, &str),
    c: &Colors,
    action: fn(&mut App),
) -> El {
    col()
        .w_full()
        .gap(0.0)
        .child(
            row()
                .w_full()
                .h(24.0)
                .items_center()
                .justify_between()
                .child(text(label).font(SWITCH_LABEL).color(c.text))
                .child(switch(key, label, on, words, c, action)),
        )
        .child(el().w_full().h(1.0).fill(c.divider))
}

fn choice_row(
    key: &str,
    label: &str,
    checked: bool,
    c: &Colors,
    action: fn(&mut App),
) -> El {
    let mut item = row()
        .key(key)
        .w_full()
        .h(30.0)
        .px(10.0)
        .items_center()
        .gap(8.0)
        .radius(theme::NAV_RADIUS)
        .hit()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(1.5, 1.0, c.accent)
        .role("radio")
        .label(label)
        .checked(checked)
        .on_press(action);
    if checked {
        item = item.fill(c.row_selected);
    } else {
        item = item.hover(c.row_hover);
    }
    let dot = icons::radio(
        checked,
        if checked { c.check_mark } else { c.track_border },
    );
    item.child(dot).child(
        text(label)
            .font(if checked { LABEL } else { NAV_IDLE })
            .color(if checked { c.heading } else { c.text }),
    )
}

fn monitor_row(index: usize, info: &MonitorRow, c: &Colors) -> El {
    let label = info.label.clone();
    let mut item = row()
        .key(format!("monitor-row-{index}"))
        .w_full()
        .h(30.0)
        .px(10.0)
        .items_center()
        .justify_between()
        .radius(theme::NAV_RADIUS)
        .role("checkbox")
        .label(label.clone())
        .checked(info.checked);
    if info.unnamed {
        item = item.disabled(true);
    } else {
        let name = info.name.clone().unwrap_or_default();
        item = item
            .hit()
            .cursor(Cursor::Pointer)
            .hover(c.row_hover)
            .focusable(true)
            .focus_ring(1.5, 1.0, c.accent)
            .on_press(move |state: &mut App| state.toggle_monitor(&name));
    }
    if info.checked {
        item = item.fill(c.row_selected);
    }
    let detail_color = if info.connected { c.muted } else { c.error_text };
    let mut right = row().gap(8.0).items_center();
    if info.primary {
        right = right.child(text("Primary").font(SMALL).color(c.accent));
    }
    right = right.child(text(info.detail.clone()).font(SMALL).color(detail_color));
    item.child(
        row()
            .items_center()
            .gap(8.0)
            .child(
                icons::checkbox(
                    info.checked && !info.unnamed,
                    if info.checked && !info.unnamed {
                        c.check_mark
                    } else {
                        c.track_border
                    },
                ),
            )
            .child(text(label).font(if info.checked { LABEL } else { NAV_IDLE }).color(if info.unnamed {
                c.muted
            } else if info.checked {
                c.heading
            } else {
                c.text
            })),
    )
    .child(right)
}

fn bar_page(s: &App, c: &Colors) -> El {
    let thick_tile = tile(
        row()
            .w_full()
            .h(44.0)
            .px(10.0)
            .items_center()
            .justify_between()
            .child(text("Thick borders").font(LABEL).color(c.text))
            .child(switch(
                "thick-borders-switch",
                "Thick borders",
                s.thick_borders,
                s.switch_words(),
                c,
                |state| state.toggle_thick_borders(),
            )),
        c,
    );

    let words = s.switch_words();
    col()
        .key("bar-page")
        .w_full()
        .grow(1.0)
        .gap(8.0)
        .child(section_label("Appearance", c))
        .child(
            col()
                .w_full()
                .gap(0.0)
                .child(switch_row(
                    "bar-light-theme-switch",
                    "Light theme",
                    s.bar_light_theme,
                    words,
                    c,
                    |state| state.toggle_bar_light_theme(),
                ))
                .child(switch_row(
                    "bar-glass-switch",
                    "Glass",
                    s.bar_glass,
                    words,
                    c,
                    |state| state.toggle_bar_glass(),
                )),
        )
        .child(section_label("Popup borders", c))
        .child(thick_tile)
        .child(section_label("Language", c))
        .child(
            col()
                .key("language-selector")
                .w_full()
                .child(language_trigger(s, c)),
        )
}

fn switch(
    key: &str,
    label: &str,
    on: bool,
    words: (&str, &str),
    c: &Colors,
    action: fn(&mut App),
) -> El {
    const TRACK_W: f32 = 40.0;
    const TRACK_H: f32 = 16.0;
    const KNOB: f32 = 12.0;
    let knob = el()
        .w(KNOB)
        .h(KNOB)
        .radius(KNOB / 2.0)
        .fill(if on { c.knob_on } else { c.text.alpha(0.38) });
    let word = text(if on { words.0 } else { words.1 })
        .font(SWITCH_WORD)
        .pt(1.0)
        .color(if on {
            c.knob_on
        } else {
            c.text.alpha(0.55)
        });
    let mut track = row()
        .key(key)
        .w(TRACK_W)
        .h(TRACK_H)
        .px(3.0)
        .radius(TRACK_H / 2.0)
        .items_center()
        .justify_between()
        .fill(if on { c.track_on } else { c.track_off })
        .border(1.0, c.track_border)
        .hit()
        .cursor(Cursor::Pointer)
        .focusable(true)
        .focus_ring(1.5, 2.0, c.accent)
        .role("switch")
        .label(label)
        .checked(on)
        .on_press(action);
    let spacer = || el().grow(1.0);
    track = if on {
        track
            .child(spacer())
            .child(word)
            .child(spacer())
            .child(knob)
    } else {
        track
            .child(knob)
            .child(spacer())
            .child(word)
            .child(spacer())
    };
    track
}

/// The full-window transparent scrim under the open language list: a press outside closes it.
fn language_scrim() -> El {
    el()
        .key("language-scrim")
        .role("none")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .on_press_tx(|state: &mut App, _| state.close_language())
        .on_secondary_press(|state: &mut App, _, _| state.close_language())
}

/// The Bar page's language combobox trigger, showing the current choice and the chevron.
fn language_trigger(s: &App, c: &Colors) -> El {
    let choices = s.language_choices();
    let current = choices.iter().find(|choice| choice.checked);
    let label = current
        .map(|choice| choice.label.clone())
        .unwrap_or_else(|| "Automatic".to_owned());
    let available = current.is_some_and(|choice| choice.available);
    let ink = if available { c.text } else { c.muted };
    let font = if s.language_open { LABEL } else { NAV_IDLE };
    let mut trigger = row()
        .key("language-trigger")
        .w_full()
        .h(42.0)
        .px(16.0)
        .items_center()
        .justify_between()
        .hit()
        .cursor(Cursor::Pointer)
        // The open trigger shares the listbox surface: its fill and border switch at once, not
        // through a crossfade that would briefly show two different surfaces.
        .motion(Spring::NONE)
        .focusable(true)
        .focus_ring(1.5, 1.0, c.accent)
        .role("combobox")
        .label("Language")
        .has_popup(HasPopup::Listbox)
        .controls("language-listbox")
        .expanded(s.language_open)
        .a11y_value(label.clone())
        .on_press(|state: &mut App| state.toggle_language())
        .on_key(|state: &mut App, event: &KeyEvent, _: &mut Tx| {
            language_trigger_key(state, event)
        })
        .child(text(label).font(font).color(ink).a11y_hidden())
        .child(icons::chevron(s.language_open, c.text.alpha(0.7)).a11y_hidden());
    if s.language_open {
        trigger = trigger
            .corners([theme::TILE_RADIUS, theme::TILE_RADIUS, 0.0, 0.0])
            .fill(c.menu_fill)
            .border_sides([1.0, 1.0, 0.0, 1.0], c.menu_border);
    } else {
        trigger = trigger
            .radius(theme::TILE_RADIUS)
            .fill(c.tile_fill)
            .border(1.0, c.tile_border)
            .hover(c.row_hover);
    }
    trigger
}

/// Enter, Space, Up, Down or Alt+Down open the closed combobox.
fn language_trigger_key(state: &mut App, event: &KeyEvent) -> bool {
    if state.language_open {
        return false;
    }
    let plain = event.mods == Mods::default();
    let alt_down = event.mods.alt
        && !event.mods.ctrl
        && !event.mods.cmd
        && !event.mods.logo
        && !event.mods.shift;
    let space = matches!(&event.key, Key::Text(text) if text == " ");
    let opens = (plain && (matches!(event.key, Key::Enter | Key::Up | Key::Down) || space))
        || (alt_down && event.key == Key::Down);
    if opens {
        state.open_language();
        true
    } else {
        false
    }
}

/// The open language listbox: every choice, capped in height and vertically scrollable.
fn language_listbox(s: &App, c: &Colors) -> El {
    let choices = s.language_choices();
    let total = choices.len();
    let mut rows = col()
        .key("language-options")
        .w_full()
        .padding(LANGUAGE_LIST_PAD)
        .gap(LANGUAGE_ROW_GAP)
        .items_stretch();
    for (index, choice) in choices.into_iter().enumerate() {
        rows = rows.child(language_option(choice, index, total, c));
    }
    let scroll = col()
        .key("language-scroll")
        .w_full()
        .shrink()
        .min_h(0.0)
        .scroll(ScrollSpec { stick_bottom: false })
        .scroll_edge_fade(12.0)
        .scroll_margin(12.0)
        .child(rows);
    col()
        .key("language-listbox")
        .role("listbox")
        .label("Language")
        .focus_group()
        .focus_return("language-trigger")
        .max_h(LANGUAGE_LIST_MAX_H)
        .min_h(0.0)
        .shrink()
        .w(LANGUAGE_MENU_W)
        .corners([0.0, 0.0, theme::TILE_RADIUS, theme::TILE_RADIUS])
        .fill(c.menu_fill)
        .border_sides([0.0, 1.0, 1.0, 1.0], c.menu_border)
        .child(scroll)
        .modal_tx(true, |state: &mut App, _| state.close_language())
        .anchored_fit("language-trigger", Side::Bottom, Align::Start, 0.0)
}

/// One option in the language listbox; the unavailable saved code stays dimmed and disabled.
fn language_option(choice: LangChoice, index: usize, total: usize, c: &Colors) -> El {
    let label = choice.label.clone();
    let code = choice.code.clone();
    let mut item = row()
        .key(format!("language-{}", choice.code))
        .role("option")
        .label(label.clone())
        .position_in_set(index + 1, total)
        .focus_selected(choice.checked)
        .h(LANGUAGE_ROW_H)
        .px(10.0)
        .items_center()
        .justify_between()
        .radius(theme::NAV_RADIUS);
    if choice.available {
        item = item
            .hit()
            .cursor(Cursor::Pointer)
            .hover(c.row_hover)
            .focusable(true)
            .focus_highlight(c.row_hover)
            .on_press(move |state: &mut App| state.select_language(&code));
    } else {
        item = item.disabled(true);
    }
    if choice.checked {
        item = item.fill(c.row_selected);
    }
    let mut right = row().gap(8.0).items_center();
    if !choice.available {
        right = right.child(text("Unavailable").font(SMALL).color(c.muted));
    }
    right = right.child(
        icons::radio(
            choice.checked,
            if choice.checked { c.check_mark } else { c.track_border },
        )
        .a11y_hidden(),
    );
    item.child(
        text(label)
            .font(if choice.checked {
                LABEL
            } else if choice.available {
                NAV_IDLE
            } else {
                VALUE
            })
            .color(if !choice.available {
                c.muted
            } else if choice.checked {
                c.heading
            } else {
                c.text
            })
            .a11y_hidden(),
    )
    .child(right)
}

fn lens_page(c: &Colors) -> El {
    col()
        .key("lens-page")
        .w_full()
        .grow(1.0)
        .items_center()
        .justify_center()
        .child(text("coming soon").font(COMING_SOON).color(c.muted))
}

fn empty_line(message: &str, c: &Colors) -> El {
    text(message)
        .key(format!("hint-{}", message.len()))
        .font(HINT)
        .color(c.muted)
        .px(2.0)
}

fn error_banner(message: &str, c: &Colors) -> El {
    row()
        .key("settings-error")
        .w_full()
        .px(10.0)
        .py(8.0)
        .radius(theme::TILE_RADIUS)
        .fill(c.error_fill)
        .border(1.0, c.error_border)
        .role("alert")
        .label(message.to_owned())
        .child(text(message).font(HINT).color(c.error_text))
}


#[cfg(test)]
mod tests {
    use omn_config::Monitors;
    use omn_config::lang::CatalogMeta;
    use rune::{Env, Key, KeyEvent, Mods, Runtime, WheelEvent};
    use serde_json::Value;

    use super::*;
    use crate::app::{DisplayInfo, Page};

    fn catalog(code: &str, name: &str) -> CatalogMeta {
        CatalogMeta {
            code: code.to_owned(),
            name: name.to_owned(),
        }
    }

    fn catalogs() -> Vec<CatalogMeta> {
        vec![catalog("en", "English"), catalog("es", "Español")]
    }

    fn many_catalogs() -> Vec<CatalogMeta> {
        (0..20)
            .map(|index| catalog(&format!("c{index:02}"), &format!("Catalog {index:02}")))
            .collect()
    }

    fn displays() -> Vec<DisplayInfo> {
        vec![
            DisplayInfo {
                name: Some("DP-1".to_owned()),
                primary: true,
                width: 2560,
                height: 1440,
                scale: 1.0,
            },
            DisplayInfo {
                name: Some("HDMI-A-1".to_owned()),
                primary: false,
                width: 1920,
                height: 1080,
                scale: 1.5,
            },
            DisplayInfo {
                name: None,
                primary: false,
                width: 1280,
                height: 720,
                scale: 1.0,
            },
        ]
    }

    fn runtime(state: App) -> Runtime<App> {
        let mut rt = Runtime::new(
            state,
            view,
            (crate::app::WIDTH, crate::app::HEIGHT),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt
    }

    fn app() -> App {
        App::from_parts(
            displays(),
            Monitors::default(),
            true,
            "auto".to_owned(),
            catalogs(),
        )
    }

    #[derive(Clone, Debug)]
    struct Node {
        role: String,
        name: Option<String>,
        value: Option<String>,
        checked: Option<bool>,
        selected: Option<bool>,
        disabled: bool,
        focused: bool,
        expanded: Option<bool>,
        has_popup: Option<String>,
        controls: Vec<String>,
        position: Option<u64>,
        key: Option<String>,
        bounds: Option<[f32; 4]>,
        scroll: Option<[f32; 3]>,
    }

    fn f32_list<const N: usize>(value: Option<&Value>) -> Option<[f32; N]> {
        let array = value.and_then(Value::as_array)?;
        if array.len() != N {
            return None;
        }
        let mut out = [0.0; N];
        for (slot, item) in out.iter_mut().zip(array) {
            *slot = item.as_f64()? as f32;
        }
        Some(out)
    }

    fn nodes(tree: &Value, out: &mut Vec<Node>) {
        let role = tree
            .get("role")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let name = tree
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let value = tree
            .get("value")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let states = tree
            .get("states")
            .and_then(Value::as_array)
            .map(|states| {
                states
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let checked = if states.contains(&"checked") {
            Some(true)
        } else if states.contains(&"unchecked") {
            Some(false)
        } else {
            None
        };
        let selected = if states.contains(&"selected") {
            Some(true)
        } else if states.contains(&"unselected") {
            Some(false)
        } else {
            None
        };
        let expanded = if states.contains(&"expanded") {
            Some(true)
        } else if states.contains(&"collapsed") {
            Some(false)
        } else {
            None
        };
        let disabled = states.contains(&"disabled");
        let focused = states.contains(&"focused");
        let key = tree
            .get("key")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let has_popup = tree
            .get("hasPopup")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let controls = tree
            .get("controls")
            .and_then(Value::as_array)
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        let position = tree.get("position").and_then(Value::as_u64);
        let bounds = f32_list::<4>(tree.get("bounds"));
        let scroll = f32_list::<3>(tree.get("scroll"));
        out.push(Node {
            role,
            name,
            value,
            checked,
            selected,
            disabled,
            focused,
            expanded,
            has_popup,
            controls,
            position,
            key,
            bounds,
            scroll,
        });
        if let Some(children) = tree.get("children").and_then(Value::as_array) {
            for child in children {
                nodes(child, out);
            }
        }
    }

    fn tree(rt: &Runtime<App>) -> Vec<Node> {
        let mut out = Vec::new();
        nodes(&rt.accessibility_json(), &mut out);
        out
    }

    fn names(rt: &Runtime<App>) -> Vec<String> {
        tree(rt)
            .into_iter()
            .filter_map(|node| node.name)
            .collect()
    }

    fn fill_of(rt: &Runtime<App>, key: &str) -> Color {
        rt.elements()
            .into_iter()
            .find(|element| element.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no element with key {key:?}"))
            .fill
    }

    fn find<'a>(nodes: &'a [Node], role: &str, name: &str) -> &'a Node {
        nodes
            .iter()
            .find(|node| node.role == role && node.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no {role} named {name:?} in {nodes:#?}"))
    }

    fn by_key<'a>(nodes: &'a [Node], key: &str) -> &'a Node {
        nodes
            .iter()
            .find(|node| node.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("no node with key {key:?} in {nodes:#?}"))
    }

    fn center(rt: &Runtime<App>, key: &str) -> (f32, f32) {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("no presented element with key {key:?}"));
        (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0)
    }

    fn click_at(rt: &mut Runtime<App>, x: f32, y: f32) {
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn click(rt: &mut Runtime<App>, key: &str) {
        let (x, y) = center(rt, key);
        click_at(rt, x, y);
    }

    fn focused_key(rt: &Runtime<App>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|element| element.focused)
            .and_then(|element| element.key)
    }

    fn key_press_with_mods(rt: &mut Runtime<App>, key: Key, mods: Mods) {
        rt.key(KeyEvent { key, mods });
        rt.frame(1.0 / 60.0);
    }

    fn key_press(rt: &mut Runtime<App>, key: Key) {
        key_press_with_mods(rt, key, Mods::default());
    }

    fn bar_state() -> App {
        let mut state = app();
        state.page = Page::Bar;
        state
    }

    fn open_language(rt: &mut Runtime<App>) {
        if !rt.state.language_open {
            click(rt, "language-trigger");
        }
        assert!(rt.state.language_open, "the trigger opens the language list");
    }

    fn tab_to_trigger(rt: &mut Runtime<App>) {
        for _ in 0..24 {
            if focused_key(rt).as_deref() == Some("language-trigger") {
                return;
            }
            key_press(rt, Key::Tab);
        }
        panic!(
            "Tab never reached language-trigger; focus = {:?}",
            focused_key(rt)
        );
    }

    #[test]
    fn starts_on_dock_and_the_sidebar_orders_bar_before_dock() {
        let rt = runtime(app());
        assert_eq!(rt.state.page, Page::Dock);
        let nodes = tree(&rt);
        let bar = find(&nodes, "radio-button", "Bar");
        let dock = find(&nodes, "radio-button", "Dock");
        let lens = find(&nodes, "radio-button", "Lens");
        assert!(bar.key.as_deref() == Some("nav-bar"));
        assert!(dock.key.as_deref() == Some("nav-dock"));
        assert!(lens.key.as_deref() == Some("nav-lens"));
        assert_eq!(bar.checked, Some(false));
        assert_eq!(dock.checked, Some(true));
        assert_eq!(lens.checked, Some(false));
        let positions: Vec<&str> = nodes
            .iter()
            .filter_map(|node| node.name.as_deref())
            .collect();
        let bar_at = positions.iter().position(|name| *name == "Bar").unwrap();
        let dock_at = positions.iter().position(|name| *name == "Dock").unwrap();
        let lens_at = positions.iter().position(|name| *name == "Lens").unwrap();
        assert!(bar_at < dock_at && dock_at < lens_at, "sidebar order Bar, Dock, Lens");
        let all = names(&rt);
        for expected in ["Monitors", "All monitors", "Selected monitors"] {
            assert!(all.iter().any(|name| name == expected), "{all:?}");
        }
    }

    #[test]
    fn navigation_switches_between_dock_and_bar_and_preserves_controls() {
        let mut rt = runtime(app());
        click(&mut rt, "nav-bar");
        assert_eq!(rt.state.page, Page::Bar);
        let nodes = tree(&rt);
        for expected in ["Popup borders", "Thick borders", "Language"] {
            assert!(
                nodes
                    .iter()
                    .any(|node| node.name.as_deref() == Some(expected)),
                "missing {expected}: {nodes:#?}"
            );
        }
        let thick = find(&nodes, "switch", "Thick borders");
        assert_eq!(thick.checked, Some(true));
        let trigger = find(&nodes, "combo-box", "Language");
        assert_eq!(trigger.value.as_deref(), Some("Automatic"));

        click(&mut rt, "thick-borders-switch");
        assert!(!rt.state.thick_borders);
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Thick borders").checked, Some(false));

        open_language(&mut rt);
        let nodes = tree(&rt);
        for expected in ["Automatic", "English", "Español"] {
            find(&nodes, "list-box-option", expected);
        }
        assert_eq!(
            find(&nodes, "list-box-option", "Automatic").selected,
            Some(true)
        );
        click(&mut rt, "language-es");
        assert_eq!(rt.state.language, "es");
        assert!(!rt.state.language_open);
        let nodes = tree(&rt);
        let trigger = find(&nodes, "combo-box", "Language");
        assert_eq!(trigger.value.as_deref(), Some("Español"));
        open_language(&mut rt);
        let nodes = tree(&rt);
        assert_eq!(
            find(&nodes, "list-box-option", "Español").selected,
            Some(true)
        );
        assert_eq!(
            find(&nodes, "list-box-option", "Automatic").selected,
            Some(false)
        );
        key_press(&mut rt, Key::Escape);

        click(&mut rt, "nav-dock");
        assert_eq!(rt.state.page, Page::Dock);
        assert!(names(&rt).iter().any(|name| name == "Monitors"));

        click(&mut rt, "nav-lens");
        assert_eq!(rt.state.page, Page::Lens);
        let all = names(&rt);
        assert!(all.iter().any(|name| name == "coming soon"), "{all:?}");
    }

    #[test]
    fn dock_page_shows_light_theme_and_glass_switches() {
        let mut rt = runtime(app());
        let nodes = tree(&rt);
        let light = find(&nodes, "switch", "Light theme");
        let glass = find(&nodes, "switch", "Glass");
        assert_eq!(light.key.as_deref(), Some("light-theme-switch"));
        assert_eq!(glass.key.as_deref(), Some("glass-switch"));
        assert_eq!(light.checked, Some(false));
        assert_eq!(glass.checked, Some(false));

        click(&mut rt, "light-theme-switch");
        assert!(rt.state.light_theme);
        assert!(!rt.state.glass, "light theme does not change glass");
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Light theme").checked, Some(true));
        assert_eq!(find(&nodes, "switch", "Glass").checked, Some(false));

        click(&mut rt, "glass-switch");
        assert!(rt.state.glass);
        assert!(rt.state.light_theme, "glass does not change the theme");
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Glass").checked, Some(true));
        assert_eq!(find(&nodes, "switch", "Light theme").checked, Some(true));

        click(&mut rt, "light-theme-switch");
        assert!(!rt.state.light_theme);
        assert!(rt.state.glass);
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Light theme").checked, Some(false));
        assert_eq!(find(&nodes, "switch", "Glass").checked, Some(true));
    }

    #[test]
    fn the_light_theme_switch_recolours_the_settings_window() {
        let mut rt = runtime(app());
        let dark_content = fill_of(&rt, "settings-content");
        let dark_sidebar = fill_of(&rt, "settings-sidebar");
        let blur = dark_content.a < 0.9;
        let dark = crate::theme::colors(true, blur, &crate::theme::Palette::default());
        let light = crate::theme::colors(false, blur, &crate::theme::Palette::default());
        assert_eq!(dark_content, dark.outer_fill);
        assert_eq!(dark_sidebar, dark.sidebar_fill);

        click(&mut rt, "light-theme-switch");
        assert!(rt.state.light_theme);
        rt.settle_all();
        rt.frame(0.0);
        assert_eq!(fill_of(&rt, "settings-content"), light.outer_fill);
        assert_eq!(fill_of(&rt, "settings-sidebar"), light.sidebar_fill);

        click(&mut rt, "light-theme-switch");
        assert!(!rt.state.light_theme);
        rt.settle_all();
        rt.frame(0.0);
        assert_eq!(fill_of(&rt, "settings-content"), dark.outer_fill);
        assert_eq!(fill_of(&rt, "settings-sidebar"), dark.sidebar_fill);
    }

    #[test]
    fn the_four_dock_appearance_preview_scenes_render_their_switches() {
        for (name, light, glass) in [
            ("settings-dock", false, false),
            ("settings-dock-light", true, false),
            ("settings-dock-glass", false, true),
            ("settings-dock-light-glass", true, true),
        ] {
            let scene = crate::previews::SCENES
                .iter()
                .find(|(scene_name, _)| *scene_name == name)
                .unwrap_or_else(|| panic!("{name} scene is registered"));
            let mut state = crate::previews::preview_init();
            (scene.1)(&mut state);
            assert_eq!(state.page, Page::Dock);
            assert_eq!(state.light_theme, light, "{name}");
            assert_eq!(state.glass, glass, "{name}");
            let rt = runtime(state);
            let nodes = tree(&rt);
            assert_eq!(
                find(&nodes, "switch", "Light theme").checked,
                Some(light),
                "{name}"
            );
            assert_eq!(
                find(&nodes, "switch", "Glass").checked,
                Some(glass),
                "{name}"
            );
            let content = fill_of(&rt, "settings-content");
            let blur = content.a < 0.9;
            let expected = crate::theme::colors(!light, blur, &crate::theme::Palette::default());
            assert_eq!(content, expected.outer_fill, "{name}");
            assert_eq!(
                fill_of(&rt, "settings-sidebar"),
                expected.sidebar_fill,
                "{name}"
            );
        }
    }

    #[test]
    fn dock_switches_toggle_dots_and_tooltip() {
        let mut rt = runtime(app());
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Show dots").checked, Some(true));
        assert_eq!(find(&nodes, "switch", "Show tooltip").checked, Some(true));

        click(&mut rt, "dots-switch");
        assert!(!rt.state.dots);
        assert_eq!(
            find(&tree(&rt), "switch", "Show dots").checked,
            Some(false)
        );

        click(&mut rt, "tooltip-switch");
        assert!(!rt.state.tooltip);
        assert_eq!(
            find(&tree(&rt), "switch", "Show tooltip").checked,
            Some(false)
        );
        assert!(!rt.state.tooltip && !rt.state.dots);
    }

    #[test]
    fn dock_switch_words_follow_the_selected_language() {
        let mut state = app();
        state.language = "es".to_owned();
        state.dots = true;
        state.tooltip = false;
        let rt = runtime(state);
        let all = names(&rt);
        assert!(all.iter().any(|name| name == "SÍ"), "{all:?}");
        assert!(all.iter().any(|name| name == "NO"), "{all:?}");
        assert!(
            !all.iter().any(|name| name == "ON" || name == "OFF"),
            "the Spanish window uses its own words: {all:?}"
        );
    }

    #[test]
    fn monitor_rows_render_displays_unnamed_primary_and_disconnected_names() {
        let mut state = app();
        state.monitors.mode = Mode::Selected;
        state.monitors.selected = vec!["DP-1".to_owned(), "DP-9".to_owned()];
        let mut rt = runtime(state);
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "radio-button", "All monitors").checked, Some(false));
        assert_eq!(find(&nodes, "radio-button", "Selected monitors").checked, Some(true));
        assert_eq!(find(&nodes, "check-box", "DP-1").checked, Some(true));
        assert!(!find(&nodes, "check-box", "DP-1").disabled);
        assert_eq!(find(&nodes, "check-box", "HDMI-A-1").checked, Some(false));
        assert!(find(&nodes, "check-box", "Unnamed display").disabled);
        assert_eq!(find(&nodes, "check-box", "DP-9").checked, Some(true));
        let all = names(&rt);
        for expected in ["Primary", "Not connected"] {
            assert!(all.iter().any(|name| name == expected), "{all:?}");
        }

        click(&mut rt, "monitor-row-1");
        assert!(rt.state.monitors.selected.contains(&"HDMI-A-1".to_owned()));
        assert!(rt.state.monitors.selected.contains(&"DP-9".to_owned()));
        click(&mut rt, "monitor-row-3");
        assert!(
            rt.state.monitors.selected.contains(&"DP-1".to_owned()),
            "checking another row preserves the existing selection"
        );
        assert!(
            !rt.state.monitors.selected.contains(&"DP-9".to_owned()),
            "unchecking a disconnected name removes it"
        );
        click(&mut rt, "monitors-all");
        assert_eq!(rt.state.monitors.mode, Mode::All);
        assert!(rt.state.monitors.selected.contains(&"HDMI-A-1".to_owned()));
    }

    #[test]
    fn empty_and_disconnected_states_show_their_lines() {
        let mut state = app();
        state.displays.clear();
        state.monitors.mode = Mode::Selected;
        state.monitors.selected.clear();
        let rt = runtime(state);
        let all = names(&rt);
        assert!(all.iter().any(|name| name == "No displays detected"), "{all:?}");
        assert!(
            all.iter().any(|name| name.contains("hidden on every monitor")),
            "{all:?}"
        );
        assert!(all.iter().any(|name| name == "All monitors"));

        let mut state = app();
        state.monitors.mode = Mode::Selected;
        state.monitors.selected = vec!["DP-9".to_owned()];
        let rt = runtime(state);
        let all = names(&rt);
        assert!(
            all.iter()
                .any(|name| name == "None of the selected monitors is connected."),
            "{all:?}"
        );
        assert!(all.iter().any(|name| name == "Not connected"), "{all:?}");
    }

    #[test]
    fn an_unavailable_saved_language_is_shown_checked_and_disabled() {
        let mut state = bar_state();
        state.language = "fr".to_owned();
        let mut rt = runtime(state);
        let nodes = tree(&rt);
        let trigger = find(&nodes, "combo-box", "Language");
        assert_eq!(trigger.value.as_deref(), Some("fr (unavailable)"));
        assert_eq!(rt.state.language, "fr", "opening did not rewrite the value");

        open_language(&mut rt);
        let nodes = tree(&rt);
        let unavailable = find(&nodes, "list-box-option", "fr (unavailable)");
        assert_eq!(unavailable.selected, Some(true));
        assert!(unavailable.disabled);
        assert_eq!(unavailable.key.as_deref(), Some("language-fr"));
        assert!(nodes.iter().any(|node| node.name.as_deref() == Some("Unavailable")));

        let (x, y) = center(&rt, "language-fr");
        click_at(&mut rt, x, y);
        assert_eq!(rt.state.language, "fr", "clicking the disabled row chooses nothing");

        let mut rt = runtime({
            let mut state = bar_state();
            state.language = "fr".to_owned();
            state
        });
        tab_to_trigger(&mut rt);
        key_press(&mut rt, Key::Down);
        assert!(rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));
        key_press(&mut rt, Key::Up);
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("language-es"),
            "Up wraps past the disabled unavailable row to the last enabled option"
        );
        assert_ne!(focused_key(&rt).as_deref(), Some("language-fr"));
        assert_eq!(rt.state.language, "fr");
        assert_eq!(
            find(&tree(&rt), "combo-box", "Language").value.as_deref(),
            Some("fr (unavailable)")
        );
    }


    #[test]
    fn bar_page_shows_light_theme_and_glass_switches() {
        let mut rt = runtime(bar_state());
        let nodes = tree(&rt);
        let light = find(&nodes, "switch", "Light theme");
        let glass = find(&nodes, "switch", "Glass");
        assert_eq!(light.key.as_deref(), Some("bar-light-theme-switch"));
        assert_eq!(glass.key.as_deref(), Some("bar-glass-switch"));
        assert_eq!(light.checked, Some(false));
        assert_eq!(glass.checked, Some(true));

        click(&mut rt, "bar-light-theme-switch");
        assert!(rt.state.bar_light_theme);
        assert!(rt.state.bar_glass, "bar theme does not change bar glass");
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Light theme").checked, Some(true));
        assert_eq!(find(&nodes, "switch", "Glass").checked, Some(true));

        click(&mut rt, "bar-glass-switch");
        assert!(!rt.state.bar_glass);
        assert!(rt.state.bar_light_theme);
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Glass").checked, Some(false));
        assert_eq!(find(&nodes, "switch", "Light theme").checked, Some(true));

        click(&mut rt, "bar-light-theme-switch");
        assert!(!rt.state.bar_light_theme);
        assert!(!rt.state.bar_glass);
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Light theme").checked, Some(false));
        assert_eq!(find(&nodes, "switch", "Glass").checked, Some(false));
    }

    #[test]
    fn the_four_bar_appearance_preview_scenes_render_their_switches() {
        for (name, light, glass) in [
            ("settings-bar", false, true),
            ("settings-bar-light", true, true),
            ("settings-bar-solid", false, false),
            ("settings-bar-light-solid", true, false),
        ] {
            let scene = crate::previews::SCENES
                .iter()
                .find(|(scene_name, _)| *scene_name == name)
                .unwrap_or_else(|| panic!("{name} scene is registered"));
            let mut state = crate::previews::preview_init();
            (scene.1)(&mut state);
            assert_eq!(state.page, Page::Bar);
            assert_eq!(state.bar_light_theme, light, "{name}");
            assert_eq!(state.bar_glass, glass, "{name}");
            let rt = runtime(state);
            let nodes = tree(&rt);
            assert_eq!(
                find(&nodes, "switch", "Light theme").checked,
                Some(light),
                "{name}"
            );
            assert_eq!(
                find(&nodes, "switch", "Glass").checked,
                Some(glass),
                "{name}"
            );
        }
    }

    #[test]
    fn bar_page_shows_a_language_combobox_trigger() {
        let mut rt = runtime(bar_state());
        let nodes = tree(&rt);
        let trigger = find(&nodes, "combo-box", "Language");
        assert_eq!(trigger.key.as_deref(), Some("language-trigger"));
        assert_eq!(trigger.value.as_deref(), Some("Automatic"));
        assert_eq!(trigger.expanded, Some(false));
        assert_eq!(trigger.has_popup.as_deref(), Some("listbox"));
        assert!(!trigger.focused);
        assert!(nodes.iter().all(|node| node.role != "list-box"));
        assert!(nodes.iter().all(|node| node.role != "list-box-option"));
        let all = names(&rt);
        for hidden in ["Automatic", "English", "Español"] {
            assert!(!all.iter().any(|name| name == hidden), "closed list shows {hidden}: {all:?}");
        }
        assert!(nodes.iter().any(|node| node.role == "switch" && node.name.as_deref() == Some("Thick borders")));

        tab_to_trigger(&mut rt);
        let nodes = tree(&rt);
        assert!(find(&nodes, "combo-box", "Language").focused);
    }

    #[test]
    fn opening_the_language_list_shows_all_options_anchored_below() {
        let mut rt = runtime(bar_state());
        open_language(&mut rt);
        let nodes = tree(&rt);
        let trigger = find(&nodes, "combo-box", "Language");
        assert_eq!(trigger.expanded, Some(true));
        assert!(
            trigger.controls.iter().any(|key| key == "language-listbox"),
            "controls = {:?}",
            trigger.controls
        );
        let list = find(&nodes, "list-box", "Language");
        assert_eq!(list.key.as_deref(), Some("language-listbox"));

        let options: Vec<&Node> = nodes
            .iter()
            .filter(|node| node.role == "list-box-option")
            .collect();
        assert_eq!(
            options
                .iter()
                .map(|node| node.name.as_deref().unwrap_or(""))
                .collect::<Vec<_>>(),
            ["Automatic", "English", "Español"]
        );
        for (index, option) in options.iter().enumerate() {
            assert_eq!(option.position, Some(index as u64 + 1));
        }
        assert_eq!(options[0].selected, Some(true));
        assert_eq!(options[1].selected, Some(false));
        assert_eq!(options[2].selected, Some(false));

        let (trigger_rect, _) = rt.presented("language-trigger").unwrap();
        let (list_rect, _) = rt.presented("language-listbox").unwrap();
        let trigger_bottom = trigger_rect[1] + trigger_rect[3];
        assert!(
            list_rect[1] >= trigger_bottom - 0.5,
            "listbox top {} sits above trigger bottom {trigger_bottom}",
            list_rect[1]
        );
        assert!(list_rect[0] >= -0.5);
        assert!(list_rect[1] >= -0.5);
        assert!(list_rect[0] + list_rect[2] <= crate::app::WIDTH + 0.5);
        assert!(list_rect[1] + list_rect[3] <= crate::app::HEIGHT + 0.5);
        let bounds = list.bounds.expect("listbox reports accessibility bounds");
        assert!(bounds[1] + bounds[3] <= crate::app::HEIGHT + 0.5);
    }

    #[test]
    fn the_open_language_list_continues_the_trigger_surface() {
        let mut rt = runtime(bar_state());
        open_language(&mut rt);
        let (trigger_rect, _) = rt.presented("language-trigger").unwrap();
        let (list_rect, _) = rt.presented("language-listbox").unwrap();
        let trigger_bottom = trigger_rect[1] + trigger_rect[3];
        assert!(
            (list_rect[1] - trigger_bottom).abs() <= 0.5,
            "listbox top {} should sit flush on trigger bottom {trigger_bottom}",
            list_rect[1]
        );
        assert!(
            (list_rect[0] - trigger_rect[0]).abs() <= 0.5,
            "listbox left {} should align with trigger left {}",
            list_rect[0],
            trigger_rect[0]
        );
        assert!(
            (list_rect[2] - trigger_rect[2]).abs() <= 0.5,
            "listbox width {} should match trigger width {}",
            list_rect[2],
            trigger_rect[2]
        );

        let elements = rt.elements();
        let trigger = elements
            .iter()
            .find(|element| element.key.as_deref() == Some("language-trigger"))
            .expect("trigger element");
        let list = elements
            .iter()
            .find(|element| element.key.as_deref() == Some("language-listbox"))
            .expect("listbox element");
        assert_eq!(
            trigger.fill, list.fill,
            "the open trigger and listbox share one surface fill"
        );
        assert_ne!(trigger.fill, Color::TRANSPARENT);
        assert_eq!(
            trigger.border_color, list.border_color,
            "the trigger and listbox share one border colour"
        );
        assert_eq!(
            list.radius, 0.0,
            "the listbox top corners are square so the dropdown does not read as a card"
        );
    }

    #[test]
    fn choosing_a_language_from_the_list_closes_it_and_updates_the_value() {
        let mut rt = runtime(bar_state());
        open_language(&mut rt);
        click(&mut rt, "language-es");
        assert_eq!(rt.state.language, "es");
        assert!(!rt.state.language_open);
        let nodes = tree(&rt);
        assert!(nodes.iter().all(|node| node.role != "list-box"));
        let trigger = find(&nodes, "combo-box", "Language");
        assert_eq!(trigger.value.as_deref(), Some("Español"));
        assert_eq!(trigger.expanded, Some(false));

        open_language(&mut rt);
        let nodes = tree(&rt);
        let selected: Vec<_> = nodes
            .iter()
            .filter(|node| node.role == "list-box-option" && node.selected == Some(true))
            .filter_map(|node| node.name.clone())
            .collect();
        assert_eq!(selected, ["Español"]);
    }

    #[test]
    fn escape_and_outside_press_close_the_list_and_return_focus() {
        let mut rt = runtime(bar_state());
        rt.on_key = Some(crate::app::on_key);
        tab_to_trigger(&mut rt);
        key_press(&mut rt, Key::Enter);
        assert!(rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));

        key_press(&mut rt, Key::Escape);
        assert!(!rt.state.language_open);
        assert_eq!(rt.state.language, "auto");
        assert_eq!(focused_key(&rt).as_deref(), Some("language-trigger"));
        assert!(tree(&rt).iter().all(|node| node.role != "list-box"));

        key_press(&mut rt, Key::Enter);
        assert!(rt.state.language_open);
        click_at(&mut rt, 4.0, 4.0);
        assert!(!rt.state.language_open, "an outside press closes the list");
        assert_eq!(rt.state.language, "auto");
        assert_eq!(focused_key(&rt).as_deref(), Some("language-trigger"));

        rt.update(|state, tx| {
            let event = KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            };
            assert!(
                crate::app::on_key(state, &event, tx),
                "Escape with the list closed still reaches the window handler"
            );
        });
    }

    #[test]
    fn keyboard_navigation_chooses_with_enter_or_space() {
        let mut rt = runtime(bar_state());
        tab_to_trigger(&mut rt);

        key_press(&mut rt, Key::Text(" ".into()));
        assert!(rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));
        key_press(&mut rt, Key::Down);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-en"));
        key_press(&mut rt, Key::Up);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));
        key_press(&mut rt, Key::Up);
        assert_eq!(
            focused_key(&rt).as_deref(),
            Some("language-es"),
            "Up wraps from the first option to the last"
        );
        key_press(&mut rt, Key::Down);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));
        key_press(&mut rt, Key::End);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-es"));
        key_press(&mut rt, Key::Home);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));

        key_press(&mut rt, Key::Tab);
        assert!(rt.state.language_open, "Tab stays inside the open list");
        let focused = focused_key(&rt).expect("an option keeps focus");
        assert!(
            ["language-auto", "language-en", "language-es"].contains(&focused.as_str()),
            "Tab moved focus inside the listbox, not to {focused:?}"
        );
        key_press(&mut rt, Key::Home);
        key_press(&mut rt, Key::Down);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-en"));
        key_press(&mut rt, Key::Enter);
        assert_eq!(rt.state.language, "en");
        assert!(!rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-trigger"));
        assert_eq!(
            find(&tree(&rt), "combo-box", "Language").value.as_deref(),
            Some("English")
        );

        key_press(&mut rt, Key::Text(" ".into()));
        assert!(rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-en"));
        key_press(&mut rt, Key::Down);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-es"));
        key_press(&mut rt, Key::Text(" ".into()));
        assert_eq!(rt.state.language, "es");
        assert!(!rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-trigger"));
        assert_eq!(
            find(&tree(&rt), "combo-box", "Language").value.as_deref(),
            Some("Español")
        );

        key_press(&mut rt, Key::Enter);
        assert!(rt.state.language_open);
        key_press(&mut rt, Key::Escape);
        assert!(!rt.state.language_open);
        assert_eq!(rt.state.language, "es", "Escape chooses nothing");

        key_press(&mut rt, Key::Down);
        assert!(rt.state.language_open, "Down opens a closed combobox");
        key_press(&mut rt, Key::Escape);
        key_press_with_mods(
            &mut rt,
            Key::Down,
            Mods {
                alt: true,
                ..Mods::default()
            },
        );
        assert!(rt.state.language_open, "Alt+Down opens a closed combobox");
        key_press(&mut rt, Key::Escape);
        assert!(!rt.state.language_open);
    }

    #[test]
    fn many_catalogs_scroll_inside_the_capped_list() {
        let mut state = bar_state();
        state.catalogs = many_catalogs();
        state.language = "fr".to_owned();
        let mut rt = runtime(state);
        tab_to_trigger(&mut rt);
        key_press(&mut rt, Key::Down);
        assert!(rt.state.language_open);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-auto"));

        let (list_rect, _) = rt.presented("language-listbox").unwrap();
        assert!(
            list_rect[3] <= LANGUAGE_LIST_MAX_H + 0.5,
            "listbox height {} exceeds the cap",
            list_rect[3]
        );
        let (scroll_rect, _) = rt.presented("language-scroll").unwrap();
        let (rows_rect, _) = rt.presented("language-options").unwrap();
        assert!(
            rows_rect[3] > scroll_rect[3],
            "rows {} should be taller than viewport {}",
            rows_rect[3],
            scroll_rect[3]
        );
        let nodes = tree(&rt);
        let unavailable = by_key(&nodes, "language-fr");
        assert!(unavailable.disabled);
        assert_eq!(unavailable.role, "list-box-option");
        assert_eq!(
            nodes
                .iter()
                .filter(|node| node.role == "list-box-option")
                .count(),
            22
        );

        key_press(&mut rt, Key::End);
        assert_eq!(focused_key(&rt).as_deref(), Some("language-c19"));
        for _ in 0..90 {
            rt.frame(1.0 / 60.0);
        }
        let (list_rect, _) = rt.presented("language-listbox").unwrap();
        let (option_rect, _) = rt.presented("language-c19").unwrap();
        assert!(
            option_rect[1] >= list_rect[1] - 0.5,
            "last option {option_rect:?} sits above listbox {list_rect:?}"
        );
        assert!(
            option_rect[1] + option_rect[3] <= list_rect[1] + list_rect[3] + 0.5,
            "last option {option_rect:?} sits below listbox {list_rect:?}"
        );

        let nodes = tree(&rt);
        let scroll_before = by_key(&nodes, "language-scroll")
            .scroll
            .expect("scroll viewport reports [x, y, max]");
        assert!(scroll_before[2] > 0.0);
        let (x, y) = (
            list_rect[0] + list_rect[2] / 2.0,
            list_rect[1] + list_rect[3] / 2.0,
        );
        for _ in 0..10 {
            rt.wheel_event(WheelEvent::new(0.0, 24.0).precise(true).at(x, y));
            rt.frame(1.0 / 60.0);
        }
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        let nodes = tree(&rt);
        let scroll_after = by_key(&nodes, "language-scroll")
            .scroll
            .expect("scroll viewport reports [x, y, max]");
        assert!(
            scroll_after[1] != scroll_before[1],
            "wheel should change the scroll offset: before {scroll_before:?} after {scroll_after:?}"
        );
    }

    #[test]
    fn the_open_dropdown_preview_scene_renders_the_listbox() {
        let scene = crate::previews::SCENES
            .iter()
            .find(|(name, _)| *name == "settings-bar-open")
            .expect("settings-bar-open scene is registered");
        let mut state = crate::previews::preview_init();
        state.catalogs = catalogs();
        (scene.1)(&mut state);
        assert_eq!(state.page, Page::Bar);
        assert_eq!(state.language, "es");
        assert!(state.language_open);
        let rt = runtime(state);
        let nodes = tree(&rt);
        assert_eq!(
            find(&nodes, "list-box", "Language").key.as_deref(),
            Some("language-listbox")
        );
        assert_eq!(
            find(&nodes, "list-box-option", "Español").selected,
            Some(true)
        );
    }

    #[test]
    fn the_inline_error_names_the_failing_path() {
        let mut state = app();
        state.error = Some("Could not save /tmp/bad/dock.jsonc: malformed JSONC".to_owned());
        let rt = runtime(state);
        let nodes = tree(&rt);
        let alert = nodes
            .iter()
            .find(|node| node.role == "alert")
            .expect("the error banner has alert role");
        assert!(
            alert
                .name
                .as_deref()
                .is_some_and(|name| name.contains("/tmp/bad/dock.jsonc")),
            "{alert:?}"
        );
    }
}
