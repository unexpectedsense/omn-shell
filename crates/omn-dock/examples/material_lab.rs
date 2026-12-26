//! Material test surfaces for Rune on Wayland.
//!
//! This is an experimental lab, separate from the dock binary. It renders five test surfaces:
//! compositor-backed glass (`system_material`), in-window blurred glass (`backdrop_blur`), liquid
//! metal (`rune-fx`), glass with a liquid-metal border, and thick refractive glass (`rune-light`).
//! The themed colours come from Rune's `tok` palette; the settings are CLI flags or live keys.
//!
//! ```sh
//! cargo run -p omn-dock --example material_lab -- --scene compositor
//! cargo run -p omn-dock --example material_lab -- --scene simulated --radius 32 --alpha 0.45 --blur 18
//! cargo run -p omn-dock --example material_lab -- --scene metal --flow 0.6 --metal-scale 160 --speed 0.35
//! cargo run -p omn-dock --example material_lab -- --scene combined --border 8 --blur 18
//! cargo run -p omn-dock --example material_lab -- --scene light-glass --frost 0.55
//! ```
//!
//! Keys: `1`-`5` switch surface, `t` flips dark/light, `Esc` quits.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicBool, Ordering};

use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::Renderer;
use rune::tok::{self, type_};
use rune::wgpu;
use rune::{
    col, effect, el, row, text, App, AppSpec, Color, Cx, El, Key, KeyEvent, SystemMaterial,
    TextStyle, Tx, WindowBackdrop, WindowOptions,
};
use rune_fx::{
    FillAnchor, Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, LiquidMetalParams, Rgb, Shape,
};
use rune_light::{Glass, GlassLight, GlassRenderer, GlassSettings};

/// The rounded card in the test window, in points.
const CARD_X: f32 = 60.0;
const CARD_Y: f32 = 70.0;
const CARD_W: f32 = 600.0;
const CARD_H: f32 = 280.0;
const WINDOW_W: f32 = 720.0;
const WINDOW_H: f32 = 420.0;
const METAL_EFFECT: u32 = 1;
const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Variant {
    Compositor,
    Simulated,
    LiquidMetal,
    Combined,
    LightGlass,
}

impl Variant {
    fn title(self) -> &'static str {
        match self {
            Self::Compositor => "Compositor glass",
            Self::Simulated => "Simulated glass",
            Self::LiquidMetal => "Liquid metal",
            Self::Combined => "Glass + metal border",
            Self::LightGlass => "rune-light glass",
        }
    }
}

/// The knobs of `LiquidMetalParams` exposed by the lab.
#[derive(Clone, Copy, Debug)]
struct MetalParams {
    flow: f32,
    scale: f32,
    speed: f32,
    bevel: f32,
    dome: f32,
    angle: f32,
    iridescence: f32,
    contrast: f32,
    border: f32,
}

impl Default for MetalParams {
    fn default() -> Self {
        Self {
            flow: 0.6,
            scale: 160.0,
            speed: 0.35,
            bevel: 18.0,
            dome: 0.55,
            angle: -0.18,
            iridescence: 0.08,
            contrast: 1.1,
            border: 8.0,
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
    /// Frost amount 0..=1 for the rune-light glass slab.
    frost: f32,
    /// Liquid metal fill parameters.
    metal: MetalParams,
    /// Live theme override: XORed with the system theme so snapshots follow `--theme`.
    flip_theme: bool,
    /// The theme resolved by the view, so the compositor can colour effects with it.
    dark: AtomicBool,
}

impl Default for Lab {
    fn default() -> Self {
        Self {
            variant: Variant::Compositor,
            radius: 28.0,
            alpha: 0.52,
            blur_sigma: 18.0,
            frost: 0.55,
            metal: MetalParams::default(),
            flip_theme: false,
            dark: AtomicBool::new(false),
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
        if let Some(v) = arg_value(args, "--frost") {
            s.frost = v.clamp(0.0, 1.0);
        }
        let metal = &mut s.metal;
        if let Some(v) = arg_value(args, "--flow") {
            metal.flow = v.clamp(0.0, 1.5);
        }
        if let Some(v) = arg_value(args, "--metal-scale") {
            metal.scale = v.clamp(16.0, 480.0);
        }
        if let Some(v) = arg_value(args, "--speed") {
            metal.speed = v.clamp(0.0, 2.0);
        }
        if let Some(v) = arg_value(args, "--bevel") {
            metal.bevel = v.clamp(0.0, 48.0);
        }
        if let Some(v) = arg_value(args, "--dome") {
            metal.dome = v.clamp(0.0, 1.0);
        }
        if let Some(v) = arg_value(args, "--angle") {
            metal.angle = v.clamp(-std::f32::consts::PI, std::f32::consts::PI);
        }
        if let Some(v) = arg_value(args, "--iridescence") {
            metal.iridescence = v.clamp(0.0, 1.0);
        }
        if let Some(v) = arg_value(args, "--contrast") {
            metal.contrast = v.clamp(0.5, 2.0);
        }
        if let Some(v) = arg_value(args, "--border") {
            metal.border = v.clamp(0.0, 24.0);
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
        Key::Text(t) if t == "3" => {
            s.variant = Variant::LiquidMetal;
            true
        }
        Key::Text(t) if t == "4" => {
            s.variant = Variant::Combined;
            true
        }
        Key::Text(t) if t == "5" => {
            s.variant = Variant::LightGlass;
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

fn mix(a: Color, b: Color, t: f32) -> Color {
    Color {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

fn rgb(c: Color) -> Rgb {
    Rgb([c.r, c.g, c.b])
}

/// Studio metal tinted from the theme: its bright face is the theme's knob ink, and its key
/// light takes a little of the theme accent instead of a fixed hex colour.
fn liquid_metal(dark: bool, m: MetalParams) -> LiquidMetalParams {
    let t = tok::theme(dark);
    let accent = tok::accent(0, dark);
    LiquidMetalParams {
        tint: rgb(mix(t.knob, t.card, 0.28)),
        light: rgb(mix(t.knob, accent, 0.32)),
        flow: m.flow,
        scale: m.scale,
        speed: m.speed,
        bevel: m.bevel,
        dome: m.dome,
        angle: m.angle,
        iridescence: m.iridescence,
        contrast: m.contrast,
        anchor: FillAnchor::Element,
    }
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
        Variant::LiquidMetal => {
            "rune-fx::Fx::fill(LiquidMetalParams) · studio reflection, animated in-flow"
        }
        Variant::Combined => {
            "El::backdrop_blur glass + rune-fx::Fx::fill(...).border(width) liquid-metal rim"
        }
        Variant::LightGlass => "rune-light::GlassRenderer over the in-window frame",
    };
    let mut card = col()
        .key("surface")
        .absolute(CARD_X, CARD_Y)
        .size(CARD_W, CARD_H)
        .radius(s.radius)
        .padding(28.0)
        .gap(10.0);
    if s.variant != Variant::LiquidMetal {
        card = card
            .fill(glass_tint(dark, s.alpha))
            .border(1.0, t.text.alpha(0.18))
            .shadow(12.0, 28.0, t.shadow);
    } else {
        // A translucent theme-coloured scrim keeps the lab labels legible over bright metal while
        // leaving the flowing finish visible underneath.
        card = card.fill(t.bg.alpha(0.44));
    }
    let detail_ink = if s.variant == Variant::LiquidMetal {
        t.text.alpha(0.86)
    } else {
        t.text_secondary
    };
    match s.variant {
        Variant::Compositor => card = card.system_material(SystemMaterial::Glass),
        Variant::Simulated | Variant::Combined => card = card.backdrop_blur(s.blur_sigma),
        Variant::LiquidMetal | Variant::LightGlass => {}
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
        Variant::LiquidMetal => format!(
            "radius {:.0} pt · flow {:.2} · scale {:.0} pt · speed {:.2} · bevel {:.0} pt · dome {:.2} · contrast {:.2}",
            s.radius,
            s.metal.flow,
            s.metal.scale,
            s.metal.speed,
            s.metal.bevel,
            s.metal.dome,
            s.metal.contrast
        ),
        Variant::Combined => format!(
            "radius {:.0} pt · tint alpha {:.2} · blur σ {:.1} pt · metal border {:.1} pt · flow {:.2} · scale {:.0} pt",
            s.radius,
            s.alpha,
            s.blur_sigma,
            s.metal.border,
            s.metal.flow,
            s.metal.scale
        ),
        Variant::LightGlass => format!(
            "radius {:.0} pt · frost {:.2} · thickness 40 pt · bevel 30 pt · dome 6 pt · ior 1.50",
            s.radius, s.frost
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
            .color(detail_ink),
    )
    .child(
        text(effect_line)
            .w_full()
            .wrap()
            .font(type_::MONO_CAPTION)
            .color(detail_ink),
    )
    .child(el().grow(1.0))
    .child(
        row()
            .gap(10.0)
            .items_center()
            .child(pill(s.variant.title(), dark)),
    )
    .child(
        text("Keys: 1-5 surface · t theme · Esc quit")
            .font(type_::LABEL)
            .color(detail_ink),
    )
}

fn light_glass_labels(s: &Lab, dark: bool) -> El {
    let t = tok::theme(dark);
    let effect_line = format!(
        "GlassRenderer · radius {:.0} pt · frost {:.2} · thickness 40 pt · bevel 30 pt · dome 6 pt · ior 1.50",
        s.radius, s.frost
    );
    el().key("light-labels")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(
            text("rune-light glass")
                .absolute(CARD_X, 14.0)
                .font(TextStyle::new(22.0, 650.0))
                .color(t.text),
        )
        .child(
            text(effect_line)
                .absolute(CARD_X, 43.0)
                .font(type_::BODY)
                .color(t.text_secondary),
        )
        .child(
            text("Keys: 1-5 surface · t theme · Esc quit")
                .absolute(CARD_X, 378.0)
                .font(type_::LABEL)
                .color(t.text_secondary),
        )
}

fn view(s: &Lab, cx: &mut Cx<Lab>) -> El {
    let dark = cx.system_dark() ^ s.flip_theme;
    s.dark.store(dark, Ordering::Relaxed);
    // The live compositor variant must leave its surface transparent for the compositor to show
    // the desktop through it. Every other variant, and every headless capture, paints the themed
    // pattern inside the window so the blur or tint has something visible to work on.
    let show_pattern = s.variant != Variant::Compositor || rune::is_headless();
    let mut root = el().key("root").w_full().h_full();
    if show_pattern {
        root = root.child(pattern(dark));
    }
    if s.variant == Variant::LightGlass {
        return root.child(light_glass_labels(s, dark));
    }
    if s.variant == Variant::LiquidMetal {
        root = root.child(
            effect(METAL_EFFECT)
                .key("metal-fill")
                .absolute(CARD_X, CARD_Y)
                .size(CARD_W, CARD_H)
                .radius(s.radius),
        );
    }
    root = root.child(surface_card(s, dark, cx));
    if s.variant == Variant::Combined && s.metal.border > 0.0 {
        root = root.child(
            effect(METAL_EFFECT)
                .key("metal-border")
                .absolute(CARD_X, CARD_Y)
                .size(CARD_W, CARD_H)
                .radius(s.radius),
        );
    }
    root
}

const RESOLVE_WGSL: &str = r#"
@group(0) @binding(0) var scene: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) vi: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((vi << 1u) & 2u), f32(vi & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

fn from_srgb(c: vec3f) -> vec3f {
    let lo = c / 12.92;
    let hi = pow((max(c, vec3f(0.0)) + 0.055) / 1.055, vec3f(2.4));
    return select(hi, lo, c <= vec3f(0.04045));
}

@fragment
fn fs_passthrough(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let c = textureLoad(scene, vec2i(pos.xy), 0);
    return vec4f(clamp(c.rgb, vec3f(0.0), vec3f(1.0)), 1.0);
}

@fragment
fn fs_from_srgb(@builtin(position) pos: vec4f) -> @location(0) vec4f {
    let c = textureLoad(scene, vec2i(pos.xy), 0);
    return vec4f(from_srgb(clamp(c.rgb, vec3f(0.0), vec3f(1.0))), 1.0);
}
"#;

fn texture_view(
    device: &wgpu::Device,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::TextureView {
    device
        .create_texture(&wgpu::TextureDescriptor {
            label: Some("material-lab texture"),
            size: wgpu::Extent3d {
                width: size.0.max(1),
                height: size.1.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage,
            view_formats: &[],
        })
        .create_view(&Default::default())
}

struct ResolvePipeline {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,
}

impl ResolvePipeline {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("material-lab resolve"),
            source: wgpu::ShaderSource::Wgsl(RESOLVE_WGSL.into()),
        });
        // The runtime instances are premultiplied in sRGB encoding (the window's default blend
        // mode), so the offscreen Rune pass keeps that encoding and the final resolve only
        // decodes when the target itself is an *Srgb format.
        let entry = if format.is_srgb() {
            "fs_from_srgb"
        } else {
            "fs_passthrough"
        };
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("material-lab resolve"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let bgl = pipeline.get_bind_group_layout(0);
        Self { pipeline, bgl }
    }
}

struct LightResources {
    key: DeviceKey,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    base: wgpu::TextureView,
    glassed: wgpu::TextureView,
    black: wgpu::TextureView,
    ui: Renderer,
    glass: GlassRenderer,
    resolve: ResolvePipeline,
    clear_black: bool,
}

impl LightResources {
    fn new(
        device: &wgpu::Device,
        key: DeviceKey,
        size: (u32, u32),
        format: wgpu::TextureFormat,
    ) -> Self {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let mut ui = Renderer::new(device, HDR);
        ui.set_srgb_blend(true);
        Self {
            key,
            size,
            format,
            base: texture_view(device, size, HDR, usage),
            glassed: texture_view(device, size, HDR, usage),
            black: texture_view(device, (1, 1), HDR, usage),
            ui,
            glass: GlassRenderer::new(device, size.0.max(1), size.1.max(1), HDR),
            resolve: ResolvePipeline::new(device, format),
            clear_black: true,
        }
    }
}

#[derive(Default)]
struct LabGfx {
    fx: Option<FxRenderer>,
    light: Option<LightResources>,
    animating: bool,
}

impl Compositor<Lab> for LabGfx {
    fn animating(&self) -> bool {
        self.animating
    }

    fn release_gpu(&mut self) {
        self.fx = None;
        self.light = None;
    }

    fn render(&mut self, f: &mut Frame<'_, Lab>) {
        let variant = f.rt.state.variant;
        let metal = f.rt.state.metal;
        let radius = f.rt.state.radius;
        let dark = f.rt.state.dark.load(Ordering::Relaxed);
        if variant == Variant::LightGlass {
            self.animating = false;
            let key = f.device_key();
            let size = f.size;
            let format = f.format;
            let stale = self
                .light
                .as_ref()
                .is_none_or(|r| r.key != key || r.size != size || r.format != format);
            if stale {
                self.light = Some(LightResources::new(f.device, key, size, format));
            }
            let res = self.light.as_mut().expect("light resources");
            if res.clear_black {
                let _pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("material-lab black"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &res.black,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                res.clear_black = false;
            }
            let scale = size.0 as f32 / WINDOW_W;
            res.ui.prepare(
                f.device,
                f.queue,
                &mut f.rt.text.atlas,
                &f.rt.instances,
                size,
            );
            res.ui.draw(f.encoder, &res.base, [0.0, 0.0, 0.0, 1.0]);
            let theme = tok::theme(dark);
            let accent = tok::accent(0, dark);
            let card = theme.card;
            let absorb = [
                (1.0 - card.r).max(0.0) * 0.0005 + 0.0001,
                (1.0 - card.g).max(0.0) * 0.0005 + 0.0001,
                (1.0 - card.b).max(0.0) * 0.0005 + 0.0001,
            ];
            let slab = Glass::rounded(
                CARD_X * scale,
                CARD_Y * scale,
                CARD_W * scale,
                CARD_H * scale,
                radius * scale,
            )
            .thickness(40.0 * scale)
            .bevel(30.0 * scale)
            .dome(6.0 * scale)
            .gap(12.0 * scale)
            .ior(1.5)
            .dispersion(0.025)
            .frost(f.rt.state.frost)
            .tint(absorb);
            let lamp = mix(theme.knob, accent, 0.30);
            let light = GlassLight {
                pos: [
                    (CARD_X + CARD_W * 0.3) * scale,
                    (CARD_Y - 150.0) * scale,
                    320.0 * scale,
                    220.0 * scale,
                ],
                color: [lamp.r, lamp.g, lamp.b, 0.0],
            };
            let settings = GlassSettings {
                env: 0.55,
                shadow: 0.18,
                shadow_offset: [0.0, 18.0 * scale],
                shadow_blur: 30.0 * scale,
                caustic: 0.55,
            };
            res.glass.render(
                f.device,
                f.queue,
                f.encoder,
                &[slab],
                &[light],
                settings,
                &res.base,
                &res.black,
                &res.glassed,
            );
            let bg = f.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("material-lab resolve"),
                layout: &res.resolve.bgl,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&res.glassed),
                }],
            });
            let mut pass = f.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("material-lab resolve"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: f.target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&res.resolve.pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.draw(0..3, 0..1);
            return;
        }
        let slots: Vec<(u32, [f32; 4], f32, f32)> =
            f.rt.effect_slots()
                .map(|slot| (slot.mark, slot.rect, slot.scale, slot.opacity))
                .collect();
        let animating = matches!(variant, Variant::LiquidMetal | Variant::Combined)
            && metal.flow > 0.0
            && metal.speed > 0.0;
        self.animating = animating && !slots.is_empty();
        if slots.is_empty() {
            f.draw_ui();
            return;
        }
        let t = f.rt.t as f32;
        let border = if variant == Variant::Combined {
            metal.border
        } else {
            0.0
        };
        let layers: Vec<FxLayer> = slots
            .iter()
            .map(|&(_, rect, scale, opacity)| {
                let [x, y, w, h] = rect.map(|v| v / scale);
                let params = liquid_metal(dark, metal);
                let fx = if border > 0.0 {
                    Fx::fill(params.border(border))
                } else {
                    Fx::fill(params)
                };
                fx.on(Shape::rounded(x, y, w, h, radius))
                    .at(t)
                    .opacity(opacity)
            })
            .collect();
        let placements: Vec<FxSlot> = slots
            .iter()
            .map(|&(_, _, scale, _)| FxSlot::default().scale(scale))
            .collect();
        let (device, queue, size) = (f.device, f.queue, f.size);
        let fx = self
            .fx
            .get_or_insert_with(|| FxRenderer::new(device, f.format, FxOptions { dither: false }));
        // A newly keyed effect slot fades in, so Rune draws it inside an isolated Rgba16Float
        // layer; FxRenderer must know that target format before drawing the slot.
        fx.add_format(device, wgpu::TextureFormat::Rgba16Float);
        fx.set_srgb_blend(f.srgb_blend());
        fx.prepare_with_slots(
            device,
            queue,
            &FxFrame {
                viewport: [size.0, size.1],
                scale: 1.0,
                layers: &layers,
                backdrop: None,
                sources: &[],
            },
            &placements,
        );
        let clear = f.rt.clear_color();
        f.ui.prepare(device, queue, &mut f.rt.text.atlas, &f.rt.instances, size);
        f.ui.draw_with(f.encoder, f.target, clear, &mut |pass, site| {
            if let Some(i) = slots.iter().position(|&(mark, ..)| mark == site.mark) {
                fx.draw_layer_in(pass, site.format, site.origin, i);
            }
        });
    }
}

fn main() {
    App::new(AppSpec::<Lab> {
        min_size: Some((WINDOW_W, WINDOW_H)),
        scenes: &[
            ("compositor", |s| s.variant = Variant::Compositor),
            ("simulated", |s| s.variant = Variant::Simulated),
            ("metal", |s| s.variant = Variant::LiquidMetal),
            ("combined", |s| s.variant = Variant::Combined),
            ("light-glass", |s| s.variant = Variant::LightGlass),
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
    .compositor(LabGfx::default())
    .float_on_open()
    .app_id("omn-material-lab")
    .run();
}
