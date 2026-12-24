//! Material test surfaces for Rune on Wayland.
//!
//! This is an experimental lab, separate from the dock binary. It renders four test surfaces:
//! compositor-backed glass, in-window blurred glass, liquid metal and glass with a metal border.
//! The themed colours come from Rune's `tok` palette; the settings are CLI flags or live keys.
//!
//! ```sh
//! cargo run -p omn-dock --example material_lab -- --scene compositor
//! cargo run -p omn-dock --example material_lab -- --scene metal --radius 32 --alpha 0.45
//! ```
//!
//! Keys: `1`-`4` switch surface, `t` flips dark/light, `Esc` quits.

#![forbid(unsafe_code)]

use rune::tok::{self, type_};
use rune::{
    col, el, row, text, App, AppSpec, Color, Cx, El, Key, KeyEvent, SystemMaterial, TextStyle, Tx,
    WindowBackdrop, WindowOptions,
};

/// The rounded card in the test window, in points.
const CARD_X: f32 = 60.0;
const CARD_Y: f32 = 70.0;
const CARD_W: f32 = 600.0;
const CARD_H: f32 = 280.0;
const WINDOW_W: f32 = 720.0;
const WINDOW_H: f32 = 420.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Compositor,
    Simulated,
}

impl Variant {
    fn title(self) -> &'static str {
        match self {
            Self::Compositor => "Compositor glass",
            Self::Simulated => "Simulated glass",
        }
    }
}

struct Lab {
    variant: Variant,
    /// Card corner radius, points.
    radius: f32,
    /// Tint alpha behind the glass, 0..=1.
    alpha: f32,
    /// Backdrop blur sigma in points, for the in-window glass.
    blur_sigma: f32,
    /// Live theme override: XORed with the system theme so snapshots follow `--theme`.
    flip_theme: bool,
}

impl Default for Lab {
    fn default() -> Self {
        Self {
            variant: Variant::Compositor,
            radius: 28.0,
            alpha: 0.52,
            blur_sigma: 18.0,
            flip_theme: false,
        }
    }
}

fn arg_value(args: &[String], flag: &str) -> Option<f32> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .and_then(|pair| pair[1].parse::<f32>().ok())
}

impl Lab {
    fn from_args() -> Self {
        let mut s = Self::default();
        let args = rune::extra_args();
        if let Some(v) = arg_value(args, "--radius") {
            s.radius = v.clamp(0.0, 120.0);
        }
        if let Some(v) = arg_value(args, "--alpha") {
            s.alpha = v.clamp(0.0, 1.0);
        }
        if let Some(v) = arg_value(args, "--blur") {
            s.blur_sigma = v.clamp(0.0, 80.0);
        }
        s
    }
}

fn on_key(s: &mut Lab, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match &ev.key {
        Key::Text(t) if t == "1" => {
            s.variant = Variant::Compositor;
            true
        }
        Key::Text(t) if t == "2" => {
            s.variant = Variant::Simulated;
            true
        }
        Key::Text(t) if t.eq_ignore_ascii_case("t") => {
            s.flip_theme = !s.flip_theme;
            true
        }
        Key::Escape => {
            tx.quit();
            true
        }
        _ => false,
    }
}

/// A busy, entirely theme-derived backdrop: enough contrast to see a blur or a tint change.
fn pattern(dark: bool) -> El {
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    let mut root = el().key("pattern").w_full().h_full().fill(t.bg);
    for row in 0..6 {
        for col in 0..10 {
            let fill = if (row + col) % 2 == 0 { t.card } else { t.bg };
            root = root.child(
                el().absolute(col as f32 * 72.0, row as f32 * 70.0)
                    .size(72.0, 70.0)
                    .fill(fill),
            );
        }
    }
    root.child(
        el().absolute(24.0, 28.0)
            .size(196.0, 196.0)
            .radius(98.0)
            .fill(accent.alpha(0.55)),
    )
    .child(
        el().absolute(250.0, 226.0)
            .size(252.0, 120.0)
            .radius(60.0)
            .fill(t.knob.alpha(0.22)),
    )
    .child(
        el().absolute(500.0, 44.0)
            .size(180.0, 150.0)
            .radius(28.0)
            .fill(t.text.alpha(0.14)),
    )
    .child(
        el().absolute(0.0, 280.0)
            .size(WINDOW_W, 4.0)
            .fill(t.separator),
    )
    .child(
        text("OMN")
            .absolute(44.0, 292.0)
            .font(TextStyle::new(72.0, 800.0))
            .color(t.text.alpha(0.18)),
    )
}

fn glass_tint(dark: bool, alpha: f32) -> Color {
    tok::theme(dark).card.alpha(alpha)
}

fn pill(label: &str, dark: bool) -> El {
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    row()
        .h(30.0)
        .px(14.0)
        .center()
        .radius(15.0)
        .fill(accent.alpha(0.20))
        .border(1.0, accent.alpha(0.45))
        .child(text(label).font(TextStyle::new(12.0, 600.0)).color(t.text))
}

fn surface_card(s: &Lab, dark: bool, cx: &mut Cx<Lab>) -> El {
    let t = tok::theme(dark);
    let blur = cx.window_backdrop_supported(WindowBackdrop::Blur);
    let subtitle = match s.variant {
        Variant::Compositor if rune::is_headless() => {
            "headless snapshot: compositor blur is not captured (flat tint over pattern)"
        }
        Variant::Compositor if blur => {
            "El::system_material(Glass) · ext_background_effect_v1 · niri"
        }
        Variant::Compositor => {
            "El::system_material(Glass) fallback: compositor blur unsupported (flat tint)"
        }
        Variant::Simulated => "El::backdrop_blur · blurs in-window content only, not the desktop",
    };
    let mut card = col()
        .key("surface")
        .absolute(CARD_X, CARD_Y)
        .size(CARD_W, CARD_H)
        .radius(s.radius)
        .padding(28.0)
        .gap(10.0)
        .fill(glass_tint(dark, s.alpha))
        .border(1.0, t.text.alpha(0.18))
        .shadow(12.0, 28.0, t.shadow);
    match s.variant {
        Variant::Compositor => card = card.system_material(SystemMaterial::Glass),
        Variant::Simulated => card = card.backdrop_blur(s.blur_sigma),
    }
    let effect_line = match s.variant {
        Variant::Compositor => format!(
            "radius {:.0} pt · tint alpha {:.2} · compositor blur {}",
            s.radius,
            s.alpha,
            if blur { "supported" } else { "unavailable" }
        ),
        Variant::Simulated => format!(
            "radius {:.0} pt · tint alpha {:.2} · blur σ {:.1} pt",
            s.radius, s.alpha, s.blur_sigma
        ),
    };
    card.child(
        text(s.variant.title())
            .key("surface-title")
            .font(TextStyle::new(24.0, 650.0))
            .color(t.text),
    )
    .child(
        text(subtitle)
            .key("surface-subtitle")
            .w_full()
            .wrap()
            .font(type_::BODY)
            .color(t.text_secondary),
    )
    .child(
        text(effect_line)
            .font(type_::MONO_CAPTION)
            .color(t.text_secondary),
    )
    .child(el().grow(1.0))
    .child(
        row()
            .gap(10.0)
            .items_center()
            .child(pill(s.variant.title(), dark)),
    )
    .child(
        text("Keys: 1-4 surface · t theme · Esc quit")
            .font(type_::LABEL)
            .color(t.text_secondary),
    )
}

fn view(s: &Lab, cx: &mut Cx<Lab>) -> El {
    let dark = cx.system_dark() ^ s.flip_theme;
    // The live compositor variant must leave its surface transparent for the compositor to show
    // the desktop through it. Every other variant, and every headless capture, paints the themed
    // pattern inside the window so the blur or tint has something visible to work on.
    let show_pattern = s.variant != Variant::Compositor || rune::is_headless();
    let mut root = el().key("root").w_full().h_full();
    if show_pattern {
        root = root.child(pattern(dark));
    }
    root.child(surface_card(s, dark, cx))
}

fn main() {
    App::new(AppSpec::<Lab> {
        min_size: Some((WINDOW_W, WINDOW_H)),
        scenes: &[
            ("compositor", |s| s.variant = Variant::Compositor),
            ("simulated", |s| s.variant = Variant::Simulated),
        ],
        on_key: Some(on_key),
        ..AppSpec::new(
            "Omn Material Lab",
            (WINDOW_W, WINDOW_H),
            Lab::from_args,
            view,
        )
    })
    .window_options(WindowOptions {
        transparent: true,
        borderless: true,
        resizable: false,
        ..Default::default()
    })
    .float_on_open()
    .app_id("omn-material-lab")
    .run();
}
