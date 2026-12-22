//! The settings window's drawing: the glass card, the sidebar and the Bar/Dock pages.

use omn_config::Mode;
use rune::{
    Color, Cursor, Cx, El, Family, SystemMaterial, TextStyle, WindowBackdrop, col, el, row, text,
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

pub(crate) fn view(s: &App, cx: &mut Cx<App>) -> El {
    let dark = cx.system_dark();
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
    col()
        .key("settings-root")
        .w_full()
        .h_full()
        .padding(SHADOW_PAD)
        .child(card)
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
    page = page.child(
        col()
            .w_full()
            .gap(0.0)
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

    let mut languages = col()
        .key("language-selector")
        .w_full()
        .gap(2.0)
        .role("radiogroup")
        .label("Language");
    for choice in s.language_choices() {
        languages = languages.child(language_row(choice, c));
    }

    col()
        .key("bar-page")
        .w_full()
        .grow(1.0)
        .gap(8.0)
        .child(section_label("Popup borders", c))
        .child(thick_tile)
        .child(section_label("Language", c))
        .child(tile(languages, c))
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

fn language_row(choice: LangChoice, c: &Colors) -> El {
    let label = choice.label.clone();
    let code = choice.code.clone();
    let mut item = row()
        .key(format!("language-{}", choice.code))
        .w_full()
        .h(30.0)
        .px(10.0)
        .items_center()
        .justify_between()
        .radius(theme::NAV_RADIUS)
        .role("radio")
        .label(label.clone())
        .checked(choice.checked);
    if choice.available {
        item = item
            .hit()
            .cursor(Cursor::Pointer)
            .hover(c.row_hover)
            .focusable(true)
            .focus_ring(1.5, 1.0, c.accent)
            .on_press(move |state: &mut App| state.choose_language(&code));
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
    right = right.child(icons::radio(
        choice.checked,
        if choice.checked { c.check_mark } else { c.track_border },
    ));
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
            }),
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
    use rune::{Env, Runtime};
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
        checked: Option<bool>,
        disabled: bool,
        key: Option<String>,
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
        let disabled = states.contains(&"disabled");
        let key = tree
            .get("key")
            .and_then(Value::as_str)
            .map(str::to_owned);
        out.push(Node {
            role,
            name,
            checked,
            disabled,
            key,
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

    fn find<'a>(nodes: &'a [Node], role: &str, name: &str) -> &'a Node {
        nodes
            .iter()
            .find(|node| node.role == role && node.name.as_deref() == Some(name))
            .unwrap_or_else(|| panic!("no {role} named {name:?} in {nodes:#?}"))
    }

    fn click(rt: &mut Runtime<App>, key: &str) {
        let (rect, _) = rt
            .presented(key)
            .unwrap_or_else(|| panic!("no presented element with key {key:?}"));
        let x = rect[0] + rect[2] / 2.0;
        let y = rect[1] + rect[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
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
        for expected in [
            "Popup borders",
            "Thick borders",
            "Language",
            "Automatic",
            "English",
            "Español",
        ] {
            assert!(
                nodes
                    .iter()
                    .any(|node| node.name.as_deref() == Some(expected)),
                "missing {expected}: {nodes:#?}"
            );
        }
        let thick = find(&nodes, "switch", "Thick borders");
        assert_eq!(thick.checked, Some(true));
        assert_eq!(find(&nodes, "radio-button", "Automatic").checked, Some(true));

        click(&mut rt, "thick-borders-switch");
        assert!(!rt.state.thick_borders);
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "switch", "Thick borders").checked, Some(false));

        click(&mut rt, "language-es");
        assert_eq!(rt.state.language, "es");
        let nodes = tree(&rt);
        assert_eq!(find(&nodes, "radio-button", "Español").checked, Some(true));
        assert_eq!(find(&nodes, "radio-button", "Automatic").checked, Some(false));

        click(&mut rt, "nav-dock");
        assert_eq!(rt.state.page, Page::Dock);
        assert!(names(&rt).iter().any(|name| name == "Monitors"));

        click(&mut rt, "nav-lens");
        assert_eq!(rt.state.page, Page::Lens);
        let all = names(&rt);
        assert!(all.iter().any(|name| name == "coming soon"), "{all:?}");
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
        let mut state = app();
        state.page = Page::Bar;
        state.language = "fr".to_owned();
        let rt = runtime(state);
        let nodes = tree(&rt);
        let unavailable = find(&nodes, "radio-button", "fr (unavailable)");
        assert_eq!(unavailable.checked, Some(true));
        assert!(unavailable.disabled);
        assert!(nodes.iter().any(|node| node.name.as_deref() == Some("Unavailable")));
        assert_eq!(rt.state.language, "fr", "opening did not rewrite the value");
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
