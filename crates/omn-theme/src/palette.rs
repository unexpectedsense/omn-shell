//! A component's palette: a JSONC file of sRGB colours, its defaults and their resolution.
//!
//! `omn-bar` is the only user today, at `~/.config/omynix/apps/omn-bar/colors.jsonc` (or
//! `$OMN_BAR_COLORS`); the folder and the variable are arguments to [`path`], [`load`] and
//! [`read`], so a second component keeps its own file with the same contract. The keys described
//! below are the bar's set, because they are what a view draws with; another component's palette
//! is its own keys, not a subset of these.
//!
//! The file holds sRGB colours, so a palette generator (matugen, pywal) can write it from the
//! rest of the desktop's theme and the bar follows without a rebuild. It is read as JSONC:
//! `//` and `/* */` comments and trailing commas are accepted, so the shipped file can document
//! each key where it sits:
//!
//! ```jsonc
//! {
//!   // Top-level keys are the dark theme's overrides. For light, add an optional "light" object
//!   // with the same keys; omitted keys keep the built-in light colours, and top-level keys
//!   // never change light.
//!   // Without alpha the tint takes the glass alpha (0.42 with blur, 0.78 without; light 0.50 /
//!   // 0.86). With settings.jsonc `style.glass: false` the tint is opaque and ignores that alpha.
//!   "background": "#151619",
//!   "base": "#eff0f2",
//!   "accent": "#4392f7",
//!   "variant": "#a2a5aa",
//!   "heading": "#becdd4",
//!   "clock_fill": "#1c1d1f",
//!   "clock_border": "#909da3",
//!   "app_fill": "#121d23",
//!   "app_border": "#909da3",
//!   "app_fill_alone": "#909da3",
//!   "app_border_alone": "#909da3",
//!   "app_fill_empty": "#ffffff",
//!   "app_border_empty": "#ffffff",
//!   "app_ink": "#becdd4",
//!   "app_ink_alone": "#000000",
//!   "app_ink_empty": "#000000"
//! }
//! ```
//!
//! `background` is the bar's fill: a value without alpha takes the glass alpha for the current
//! mode, so the blur still shows through, while an eight-digit one keeps its own. `base` is the
//! primary ink (clock, icons, and items that name no other), `accent` the workspace lines and a
//! hovered item, and `variant` the secondary ink (the centre month, the status labels, and the
//! hairlines drawn from it). `heading` is the centre weekday and day and, unless `app_ink` says
//! otherwise, the title's ink.
//!
//! The centre pill's two halves have their own keys: `clock_fill` and `clock_border` for the time
//! side, `app_fill`, `app_border` and `app_ink` for the title side. `clock_fill` also fills the
//! battery's bolt knockout, so the bolt reads as dark as the time pill. The title side has three
//! states, each with the same trio: the plain `app_*` keys for an ordinary window, `app_*_alone`
//! when that window is the only one on its workspace, and `app_*_empty` when the workspace holds
//! no window at all (white with black ink by default). A state's border falls back to
//! `app_border` when it sets none; with no `app_border` either, the empty state's border is white.
//!
//! A missing key, or a colour that does not parse, keeps that part's built-in colour and prints
//! one warning: the bar never ends up without colours.
//!
//! The first run writes the file with the theme's own colours, so there is always something to
//! edit or for a generator to overwrite. After that it is read again whenever it changes (see
//! `main`'s watcher), and the bar keeps the last palette that parsed while a partial write lands.

use std::path::PathBuf;
use std::time::SystemTime;

use rune::tok;
use rune::{Color, oklcha};
use serde_json::Value;

use crate::jsonc;

/// The file the first run writes, the theme's colours as hex, with a note on where each key shows.
const FIRST_RUN: &str = r##"{
  // The bar's glass tint for the dark theme. A value without alpha takes the glass alpha for the
  // current mode (0.42 with blur, 0.78 without); an #rrggbbaa value keeps its own. With
  // settings.jsonc "style.glass": false the tint is opaque and that alpha is not used.
  "background": "#151619",

  // Primary ink: the clock, the menu and Walker icons, and items that name no other ink.
  "base": "#eff0f2",

  // The active workspace's line, and the ink of a hovered item.
  "accent": "#4392f7",

  // Secondary ink: the centre month, the bluetooth label, and the hairlines beside the workspace
  // lines and the right-hand clock (this colour at 35% alpha).
  "variant": "#a2a5aa",

  // The centre date and, unless app_ink says otherwise, the window title's ink. Falls back to
  // base when omitted.
  "heading": "#becdd4",

  // The pill's left half, behind the time, and its ring. The ring draws its top, left and
  // bottom sides only; the title half's thicker ring closes the seam. This fill also backs the
  // battery's bolt knockout.
  "clock_fill": "#1c1d1f",
  "clock_border": "#909da3",

  // The pill's right half when the focused window shares its workspace: fill, ring and name.
  // app_border is also the fallback ring for the two states below.
  "app_fill": "#121d23",
  "app_border": "#909da3",
  "app_ink": "#becdd4",

  // The title half when the focused window is the only one on its workspace: light slate with
  // a black name.
  "app_fill_alone": "#909da3",
  "app_border_alone": "#909da3",
  "app_ink_alone": "#000000",

  // The title half when the display's workspace holds no window: white, border included, and a
  // black "Hello".
  "app_fill_empty": "#ffffff",
  "app_border_empty": "#ffffff",
  "app_ink_empty": "#000000"

  // Optional light-theme overrides. Every top-level key above is accepted here with the same
  // format. Without this object (or for keys it omits), the bar uses its built-in light
  // palette; top-level keys above apply only to dark. A six-digit "background" takes the light
  // glass alpha (0.50 with blur, 0.86 without); an eight-digit value keeps its own alpha unless
  // settings.jsonc "style.glass": false makes the bar opaque.
  // "light": {
  //   "background": "#f4f6f8",
  //   "base": "#1f2933",
  //   "accent": "#2f6fed",
  //   "variant": "#5c6672",
  //   "heading": "#1f2933",
  //   "clock_fill": "#eef1f4",
  //   "clock_border": "#93a0ad",
  //   "app_fill": "#e1e8ee",
  //   "app_border": "#93a0ad",
  //   "app_ink": "#1f2933",
  //   "app_fill_alone": "#c7d2db",
  //   "app_border_alone": "#8d99a5",
  //   "app_ink_alone": "#000000",
  //   "app_fill_empty": "#ffffff",
  //   "app_border_empty": "#ffffff",
  //   "app_ink_empty": "#000000"
  // }
}
"##;

/// The title ink when the file sets neither `heading` nor `base`: a slate that sits just above the
/// blur instead of shouting over it.
const HEADING_INK: &str = "#becdd4";

/// The pill's built-in colours, each used only when the file leaves that key out: the time half's
/// near-black slate, the title half's darker one and the outline both halves share, then the
/// title half's lone-window slate and its white empty state.
const CLOCK_FILL: &str = "#1c1d1f";
const CLOCK_BORDER: &str = "#909da3";
const APP_FILL: &str = "#121d23";
const APP_BORDER: &str = "#909da3";
const APP_FILL_ALONE: &str = "#909da3";
const APP_FILL_EMPTY: &str = "#ffffff";
const APP_BORDER_EMPTY: &str = "#ffffff";
/// Black ink for the two light title states, so the name stays readable on their fills.
const APP_INK_ALONE: &str = "#000000";
const APP_INK_EMPTY: &str = "#000000";
/// Built-in light-theme pill colours; used when the palette has no `"light"` override.
const LIGHT_CLOCK_FILL: &str = "#eef1f4";
const LIGHT_CLOCK_BORDER: &str = "#93a0ad";
const LIGHT_APP_FILL: &str = "#e1e8ee";
const LIGHT_APP_BORDER: &str = "#93a0ad";
const LIGHT_APP_FILL_ALONE: &str = "#c7d2db";
const LIGHT_APP_BORDER_ALONE: &str = "#8d99a5";

/// One theme's optional colour overrides: a `None` keeps that theme's built-in colour.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tone {
    pub background: Option<Color>,
    pub base: Option<Color>,
    pub accent: Option<Color>,
    pub variant: Option<Color>,
    pub heading: Option<Color>,
    pub clock_fill: Option<Color>,
    pub clock_border: Option<Color>,
    pub app_fill: Option<Color>,
    pub app_border: Option<Color>,
    pub app_ink: Option<Color>,
    pub app_fill_alone: Option<Color>,
    pub app_border_alone: Option<Color>,
    pub app_ink_alone: Option<Color>,
    pub app_fill_empty: Option<Color>,
    pub app_border_empty: Option<Color>,
    pub app_ink_empty: Option<Color>,
}

/// The colours the file sets; top-level fields are the legacy **dark** overrides and
/// [`Self::light`] holds the optional light overrides.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Palette {
    pub background: Option<Color>,
    pub base: Option<Color>,
    pub accent: Option<Color>,
    pub variant: Option<Color>,
    /// The window title's ink, when it should not be `base`.
    pub heading: Option<Color>,
    /// The time half's fill and outline; `clock_fill` also backs the battery's bolt knockout.
    pub clock_fill: Option<Color>,
    pub clock_border: Option<Color>,
    /// The title half's ordinary state: fill, outline and ink.
    pub app_fill: Option<Color>,
    pub app_border: Option<Color>,
    pub app_ink: Option<Color>,
    /// The title half when its window is alone on the workspace.
    pub app_fill_alone: Option<Color>,
    pub app_border_alone: Option<Color>,
    pub app_ink_alone: Option<Color>,
    /// The title half when its workspace holds no window.
    pub app_fill_empty: Option<Color>,
    pub app_border_empty: Option<Color>,
    pub app_ink_empty: Option<Color>,
    /// Optional overrides for the light theme; top-level keys above apply only to dark.
    pub light: Tone,
}

/// The colours the view draws with: the file's values where it has them, the theme's where it
/// does not.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    /// The bar's fill, with its finishing alpha, or `None` for the built-in glass tint.
    pub background: Option<Color>,
    /// Primary ink: clock and icons.
    pub base: Color,
    /// The workspace lines' blue.
    pub accent: Color,
    /// Secondary ink: the centre month and the status row's labels.
    pub variant: Color,
    /// The hairline between the groups, from `variant` when the file sets one.
    pub divider: Color,
    /// The window title's ink, and what an item asks for with `"ink": "heading"`.
    pub heading: Color,
    /// The time half's fill and outline; `clock_fill` also backs the battery's bolt knockout.
    pub clock_fill: Color,
    pub clock_border: Color,
    /// The title half's ordinary fill, outline and ink.
    pub app_fill: Color,
    pub app_border: Color,
    pub app_ink: Color,
    /// The title half when its window is alone on the workspace.
    pub app_fill_alone: Color,
    pub app_border_alone: Color,
    pub app_ink_alone: Color,
    /// The title half when its workspace holds no window.
    pub app_fill_empty: Color,
    pub app_border_empty: Color,
    pub app_ink_empty: Color,
}

impl Palette {
    /// The override set for `dark`: legacy top-level keys for dark, or the optional `"light"`
    /// section for light.
    fn tone(&self, dark: bool) -> Tone {
        if dark {
            Tone {
                background: self.background,
                base: self.base,
                accent: self.accent,
                variant: self.variant,
                heading: self.heading,
                clock_fill: self.clock_fill,
                clock_border: self.clock_border,
                app_fill: self.app_fill,
                app_border: self.app_border,
                app_ink: self.app_ink,
                app_fill_alone: self.app_fill_alone,
                app_border_alone: self.app_border_alone,
                app_ink_alone: self.app_ink_alone,
                app_fill_empty: self.app_fill_empty,
                app_border_empty: self.app_border_empty,
                app_ink_empty: self.app_ink_empty,
            }
        } else {
            self.light
        }
    }

    /// The bar's fill: the selected theme's colour, keeping an eight-digit alpha, giving a
    /// six-digit one the glass alpha for this mode, or the built-in tint when unset.
    pub fn tint(&self, dark: bool, blur: bool) -> Color {
        let alpha = match (dark, blur) {
            (true, true) => 0.42,
            (true, false) => 0.78,
            (false, true) => 0.50,
            (false, false) => 0.86,
        };
        let fallback = if dark {
            oklcha(0.2, 0.006, 265.0, alpha)
        } else {
            oklcha(0.985, 0.003, 265.0, alpha)
        };
        match self.tone(dark).background {
            Some(color) if color.a < 1.0 => color,
            Some(color) => color.alpha(alpha),
            None => fallback,
        }
    }

    /// The bar's fill with the frosted glass switch: when `glass` is false the surface is fully
    /// opaque (an eight-digit background alpha is overridden too), with no blur and no material;
    /// when true it uses [`Self::tint`] with the compositor `blur` flag.
    pub fn tint_with_glass(&self, dark: bool, glass: bool, blur: bool) -> Color {
        if glass {
            return self.tint(dark, blur);
        }
        let fallback = if dark {
            oklcha(0.2, 0.006, 265.0, 1.0)
        } else {
            oklcha(0.985, 0.003, 265.0, 1.0)
        };
        match self.tone(dark).background {
            Some(color) => color.alpha(1.0),
            None => fallback,
        }
    }

    /// This palette's colours over the light or dark theme.
    pub fn colors(&self, dark: bool) -> Colors {
        let t = tok::theme(dark);
        let o = self.tone(dark);
        let heading = o
            .heading
            .or(o.base)
            .or_else(|| {
                if dark {
                    rune::color::hex(HEADING_INK)
                } else {
                    None
                }
            })
            .unwrap_or(t.text);
        let app_border = o
            .app_border
            .unwrap_or_else(|| hex_or(if dark { APP_BORDER } else { LIGHT_APP_BORDER }, t.separator));
        let base = o.base.unwrap_or(t.text);
        let clock_fill = o.clock_fill.unwrap_or_else(|| {
            hex_or(if dark { CLOCK_FILL } else { LIGHT_CLOCK_FILL }, t.text)
        });
        let clock_border = o.clock_border.unwrap_or_else(|| {
            hex_or(if dark { CLOCK_BORDER } else { LIGHT_CLOCK_BORDER }, t.separator)
        });
        Colors {
            background: o.background,
            base,
            accent: o.accent.unwrap_or_else(|| tok::accent(0, dark)),
            variant: o.variant.unwrap_or(t.text_secondary),
            divider: o.variant.map_or(t.separator, |c| c.alpha(0.35)),
            heading,
            clock_fill,
            clock_border,
            app_fill: o.app_fill.unwrap_or_else(|| {
                hex_or(if dark { APP_FILL } else { LIGHT_APP_FILL }, t.text)
            }),
            app_border,
            app_ink: o.app_ink.unwrap_or(heading),
            app_fill_alone: o.app_fill_alone.unwrap_or_else(|| {
                hex_or(if dark { APP_FILL_ALONE } else { LIGHT_APP_FILL_ALONE }, heading)
            }),
            app_border_alone: o.app_border_alone.unwrap_or_else(|| {
                if dark {
                    app_border
                } else {
                    hex_or(LIGHT_APP_BORDER_ALONE, app_border)
                }
            }),
            app_ink_alone: o
                .app_ink_alone
                .unwrap_or_else(|| hex_or(APP_INK_ALONE, Color::BLACK)),
            app_fill_empty: o
                .app_fill_empty
                .unwrap_or_else(|| hex_or(APP_FILL_EMPTY, Color::WHITE)),
            app_border_empty: o
                .app_border_empty
                .or(o.app_border)
                .unwrap_or_else(|| hex_or(APP_BORDER_EMPTY, Color::WHITE)),
            app_ink_empty: o
                .app_ink_empty
                .unwrap_or_else(|| hex_or(APP_INK_EMPTY, Color::BLACK)),
        }
    }
}

/// A built-in literal as a colour; a bad one keeps `fallback` rather than panicking.
fn hex_or(text: &str, fallback: Color) -> Color {
    rune::color::hex(text).unwrap_or(fallback)
}

/// A component's palette path: `$<env>` when set (a test or an experiment), else the suite's
/// `~/.config/omynix/apps/<app>/colors.jsonc`.
pub fn path(app: &str, env: &str) -> Option<PathBuf> {
    if let Some(path) = std::env::var_os(env).filter(|p| !p.is_empty()) {
        return Some(PathBuf::from(path));
    }
    rune::dirs::AppDirs::new("omynix").map(|dirs| {
        dirs.config().join("apps").join(app).join("colors.jsonc")
    })
}

/// Reads the palette at start-up, writing the default file first when there is none.
pub fn load(app: &str, env: &str) -> (Palette, Vec<String>) {
    let Some(path) = path(app, env) else {
        return (Palette::default(), Vec::new());
    };
    match read(app, env) {
        Ok(result) => result,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
            let palette = Palette::default();
            match write_default(&path) {
                Ok(()) => (
                    palette,
                    vec![format!("wrote the default colours to {}", path.display())],
                ),
                Err(err) => (palette, vec![format!("{}: {err}", path.display())]),
            }
        }
        Err(err) => (
            Palette::default(),
            vec![format!("{}: {err}", path.display())],
        ),
    }
}

/// Reads the palette, without writing anything. A missing file is `NotFound`, so the caller
/// decides whether that means "write the defaults" (start-up) or "use the theme's colours"
/// (the watcher, which never recreates a file the user removed).
pub fn read(app: &str, env: &str) -> std::io::Result<(Palette, Vec<String>)> {
    let Some(path) = path(app, env) else {
        return Ok((Palette::default(), Vec::new()));
    };
    let text = std::fs::read_to_string(&path)
        .map_err(|err| std::io::Error::new(err.kind(), format!("{}: {err}", path.display())))?;
    from_json(&text).map_err(|why| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("{}: {why}", path.display()),
        )
    })
}

/// What the watcher compares to notice a write: the file's modification time and length, or
/// `None` while it is missing.
pub fn stamp(path: Option<&std::path::Path>) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path?).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn write_default(path: &std::path::Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, FIRST_RUN)
}

/// Every key read, unknown ones ignored so a richer palette file still loads.
fn from_json(text: &str) -> Result<(Palette, Vec<String>), String> {
    let normalized = jsonc::normalize(text);
    let value: Value = serde_json::from_str(&normalized)
        .map_err(|err| format!("not valid JSON ({err}); keeping the last colours"))?;
    let Some(object) = value.as_object() else {
        return Err("the top level is not an object; keeping the last colours".to_owned());
    };
    let mut warnings = Vec::new();
    let dark = read_tone(object, "", &mut warnings);
    let mut palette = Palette {
        background: dark.background,
        base: dark.base,
        accent: dark.accent,
        variant: dark.variant,
        heading: dark.heading,
        clock_fill: dark.clock_fill,
        clock_border: dark.clock_border,
        app_fill: dark.app_fill,
        app_border: dark.app_border,
        app_ink: dark.app_ink,
        app_fill_alone: dark.app_fill_alone,
        app_border_alone: dark.app_border_alone,
        app_ink_alone: dark.app_ink_alone,
        app_fill_empty: dark.app_fill_empty,
        app_border_empty: dark.app_border_empty,
        app_ink_empty: dark.app_ink_empty,
        light: Tone::default(),
    };
    if let Some(value) = object.get("light") {
        match value.as_object() {
            Some(light) => palette.light = read_tone(light, "light.", &mut warnings),
            None => warnings.push(
                "`light` is not an object; keeping the built-in light colours".to_owned(),
            ),
        }
    }
    Ok((palette, warnings))
}

/// Reads one theme's colour overrides; `prefix` is empty for top-level dark keys and `light.`
/// for the nested light object.
fn read_tone(
    object: &serde_json::Map<String, Value>,
    prefix: &str,
    warnings: &mut Vec<String>,
) -> Tone {
    let mut tone = Tone::default();
    let mut read = |key: &str, slot: &mut Option<Color>| {
        let Some(value) = object.get(key) else {
            return;
        };
        let path = format!("{prefix}{key}");
        let Some(text) = value.as_str() else {
            warnings.push(format!("`{path}` is not a string; keeping the built-in colour"));
            return;
        };
        match rune::color::hex(text) {
            Some(color) => *slot = Some(color),
            None => warnings.push(format!(
                "`{path}`: `{text}` is not #rgb, #rrggbb or #rrggbbaa; keeping the built-in colour"
            )),
        }
    };
    read("background", &mut tone.background);
    read("base", &mut tone.base);
    read("accent", &mut tone.accent);
    read("variant", &mut tone.variant);
    read("heading", &mut tone.heading);
    read("clock_fill", &mut tone.clock_fill);
    read("clock_border", &mut tone.clock_border);
    read("app_fill", &mut tone.app_fill);
    read("app_border", &mut tone.app_border);
    read("app_ink", &mut tone.app_ink);
    read("app_fill_alone", &mut tone.app_fill_alone);
    read("app_border_alone", &mut tone.app_border_alone);
    read("app_ink_alone", &mut tone.app_ink_alone);
    read("app_fill_empty", &mut tone.app_fill_empty);
    read("app_border_empty", &mut tone.app_border_empty);
    read("app_ink_empty", &mut tone.app_ink_empty);
    tone
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_key_is_read() {
        let (palette, warnings) = from_json(
            r##"{
                "background":"#101418bf","base":"#e6edf3","accent":"#4a9eff",
                "variant":"#7d8b96","heading":"#becdd4",
                "clock_fill":"#1c1d1f","clock_border":"#909da3",
                "app_fill":"#ffffff0d","app_border":"#909da3","app_ink":"#becdd4",
                "app_fill_alone":"#909da3","app_border_alone":"#909da3","app_ink_alone":"#000000",
                "app_fill_empty":"#ffffff","app_border_empty":"#909da3","app_ink_empty":"#000000"
            }"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(palette.background.is_some_and(|c| (c.a - 0xbf as f32 / 255.0).abs() < 1e-6));
        assert_eq!(palette.base, Some(rune::color::hex("#e6edf3").unwrap()));
        assert_eq!(palette.accent, Some(rune::color::hex("#4a9eff").unwrap()));
        assert_eq!(palette.variant, Some(rune::color::hex("#7d8b96").unwrap()));
        assert_eq!(palette.heading, Some(rune::color::hex("#becdd4").unwrap()));
        assert_eq!(palette.clock_fill, Some(rune::color::hex("#1c1d1f").unwrap()));
        assert_eq!(palette.clock_border, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_fill, Some(rune::color::hex("#ffffff0d").unwrap()));
        assert_eq!(palette.app_border, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_ink, Some(rune::color::hex("#becdd4").unwrap()));
        assert_eq!(palette.app_fill_alone, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_border_alone, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_ink_alone, Some(rune::color::hex("#000000").unwrap()));
        assert_eq!(palette.app_fill_empty, Some(rune::color::hex("#ffffff").unwrap()));
        assert_eq!(palette.app_border_empty, Some(rune::color::hex("#909da3").unwrap()));
        assert_eq!(palette.app_ink_empty, Some(rune::color::hex("#000000").unwrap()));
    }

    #[test]
    fn an_old_file_with_battery_keys_still_loads() {
        let (palette, warnings) = from_json(
            r##"{"base":"#e6edf3","battery_charging":"#26a65b","battery_bolt":"#eff0f2"}"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(palette.base, rune::color::hex("#e6edf3"));
    }

    #[test]
    fn a_state_border_falls_back_to_the_plain_one() {
        let (palette, warnings) = from_json(r##"{"app_border":"#112233"}"##).expect("valid JSON");
        assert!(warnings.is_empty());
        let colors = palette.colors(true);
        let plain = rune::color::hex("#112233").expect("a colour");
        assert_eq!(colors.app_border, plain);
        assert_eq!(colors.app_border_alone, plain);
        assert_eq!(colors.app_border_empty, plain);
    }

    #[test]
    fn the_plain_title_fill_is_the_dark_slate() {
        let colors = Palette::default().colors(true);
        assert_eq!(colors.app_fill, rune::color::hex("#121d23").expect("a colour"));
    }

    #[test]
    fn the_empty_title_state_is_white_with_black_ink() {
        let colors = Palette::default().colors(true);
        assert_eq!(colors.app_fill_empty, Color::WHITE);
        assert_eq!(colors.app_border_empty, Color::WHITE);
        assert_eq!(colors.app_ink_empty, Color::BLACK);
    }

    #[test]
    fn a_partial_file_keeps_the_rest() {
        let (palette, warnings) = from_json(r##"{"accent":"#ff0000"}"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert!(palette.base.is_none() && palette.background.is_none() && palette.heading.is_none());
        assert_eq!(palette.accent, rune::color::hex("#ff0000"));
    }

    #[test]
    fn a_bad_colour_warns_and_is_skipped() {
        let (palette, warnings) = from_json(r##"{"accent":"teal"}"##).expect("valid JSON");
        assert_eq!(palette, Palette::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("`accent`"), "{warnings:?}");
    }

    #[test]
    fn a_non_string_warns() {
        let (_, warnings) = from_json(r##"{"base":42}"##).expect("valid JSON");
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn comments_are_accepted() {
        let (palette, warnings) = from_json(
            "{\n  // the bar's glass\n  \"background\": \"#101418\", /* the rest\n  stays built-in */\n  \"accent\": \"#ff0000\",\n}",
        )
        .expect("valid JSONC");
        assert!(warnings.is_empty());
        assert!(palette.background.is_some());
        assert_eq!(palette.accent, rune::color::hex("#ff0000"));
    }

    #[test]
    fn broken_json_is_an_error() {
        let why = from_json("{").expect_err("not JSON");
        assert!(why.contains("not valid JSON"), "{why}");
    }

    #[test]
    fn a_six_digit_background_takes_the_glass_alpha() {
        let (palette, _) = from_json(r##"{"background":"#101418"}"##).expect("valid JSON");
        let blur = palette.tint(true, true);
        let solid = palette.tint(true, false);
        assert!((blur.a - 0.42).abs() < 1e-6);
        assert!((solid.a - 0.78).abs() < 1e-6);
        assert_eq!(rune::color::hex("#101418"), Some(blur.alpha(1.0)));
    }

    #[test]
    fn an_eight_digit_background_keeps_its_alpha() {
        let (palette, _) = from_json(
            r##"{"background":"#10141880","light":{"background":"#f4f6f880"}}"##,
        )
        .expect("valid JSON");
        assert!((palette.tint(true, true).a - 0x80 as f32 / 255.0).abs() < 1e-6);
        assert!((palette.tint(false, true).a - 0x80 as f32 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn legacy_top_level_keys_only_change_dark_and_light_overrides_only_light() {
        let (palette, warnings) = from_json(
            r##"{"base":"#e6edf3","light":{"base":"#101820"}}"##,
        )
        .expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(palette.colors(true).base, rune::color::hex("#e6edf3").unwrap());
        assert_eq!(palette.colors(false).base, rune::color::hex("#101820").unwrap());

        let (palette, warnings) = from_json(r##"{"base":"#e6edf3"}"##).expect("valid JSON");
        assert!(warnings.is_empty());
        assert_eq!(palette.colors(true).base, rune::color::hex("#e6edf3").unwrap());
        assert_eq!(palette.colors(false).base, tok::theme(false).text);
        assert_ne!(palette.colors(false).base, rune::color::hex("#e6edf3").unwrap());
    }

    #[test]
    fn the_builtin_light_palette_is_light_and_distinct_from_dark() {
        let dark = Palette::default().colors(true);
        let light = Palette::default().colors(false);
        assert_ne!(dark.base, light.base);
        assert_ne!(dark.app_fill, light.app_fill);
        assert_ne!(dark.clock_fill, light.clock_fill);
        assert_eq!(light.app_fill, rune::color::hex(LIGHT_APP_FILL).unwrap());
        assert_eq!(light.clock_fill, rune::color::hex(LIGHT_CLOCK_FILL).unwrap());
        assert!(
            light.clock_fill.luminance() > dark.clock_fill.luminance(),
            "light clock pill is lighter than dark"
        );
        assert!(
            light.app_ink.luminance() < light.app_fill.luminance(),
            "light title ink is darker than its fill"
        );
    }

    #[test]
    fn glass_off_paints_an_opaque_solid_tint_and_ignores_custom_alpha() {
        let palette = Palette::default();
        assert_eq!(palette.tint_with_glass(true, false, true).a, 1.0);
        assert_eq!(palette.tint_with_glass(false, false, true).a, 1.0);
        assert_eq!(palette.tint_with_glass(true, true, true).a, 0.42);
        assert_eq!(palette.tint_with_glass(false, true, false).a, 0.86);
        let (custom, _) = from_json(r##"{"background":"#10141880"}"##).expect("valid JSON");
        assert_eq!(custom.tint_with_glass(true, false, true).a, 1.0);
        assert_eq!(
            custom.tint_with_glass(true, true, true).a,
            0x80 as f32 / 255.0
        );
    }

    #[test]
    fn light_tint_alphas_follow_glass_and_mode() {
        let palette = Palette::default();
        assert!((palette.tint(false, true).a - 0.50).abs() < 1e-6);
        assert!((palette.tint(false, false).a - 0.86).abs() < 1e-6);
        let (custom, _) = from_json(r##"{"light":{"background":"#f4f6f8"}}"##).expect("valid");
        assert!((custom.tint(false, true).a - 0.50).abs() < 1e-6);
        assert!((custom.tint(false, false).a - 0.86).abs() < 1e-6);
        assert!((custom.tint(true, true).a - 0.42).abs() < 1e-6);
    }

    #[test]
    fn an_invalid_light_object_or_field_warns_and_keeps_the_light_default() {
        let (palette, warnings) = from_json(r##"{"light":"#ffffff"}"##).expect("valid JSON");
        assert!(palette.light == Tone::default());
        assert_eq!(warnings.len(), 1);
        assert!(warnings[0].contains("`light`"), "{warnings:?}");
        let (palette, warnings) =
            from_json(r##"{"light":{"base":"teal","accent":42}}"##).expect("valid JSON");
        assert!(palette.light.base.is_none() && palette.light.accent.is_none());
        assert_eq!(warnings.len(), 2, "{warnings:?}");
        assert!(warnings[0].contains("`light.base`"), "{warnings:?}");
        assert!(warnings[1].contains("`light.accent`"), "{warnings:?}");
    }

    #[test]
    fn the_path_sits_under_the_component() {
        // A variable that no real session sets, so the default path is the one under test.
        let path = path("omn-dock", "OMN_THEME_TEST_UNSET").expect("a config folder");
        assert!(
            path.ends_with("omynix/apps/omn-dock/colors.jsonc"),
            "{}",
            path.display()
        );
    }

    #[test]
    fn the_first_run_file_parses_cleanly() {
        let (palette, warnings) = from_json(FIRST_RUN).expect("the default file is valid JSONC");
        assert!(warnings.is_empty());
        assert!(palette.base.is_some() && palette.accent.is_some() && palette.variant.is_some());
        assert_eq!(palette.heading, rune::color::hex("#becdd4"));
        assert!(palette.background.is_some_and(|c| c.a == 1.0));
        assert!(palette.clock_fill.is_some() && palette.clock_border.is_some());
        assert_eq!(palette.app_fill, rune::color::hex("#121d23"));
        assert!(palette.app_border.is_some());
        assert!(palette.app_ink.is_some());
        assert!(palette.app_fill_alone.is_some() && palette.app_ink_alone.is_some());
        assert_eq!(palette.app_fill_empty, rune::color::hex("#ffffff"));
        assert_eq!(palette.app_border_empty, rune::color::hex("#ffffff"));
        assert_eq!(palette.app_ink_empty, rune::color::hex("#000000"));
    }
}