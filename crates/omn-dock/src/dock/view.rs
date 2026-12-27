//! The dock's drawing: one pill, a live row of pinned apps and an input band.

use rune::{
    Cx, El, Family, MotionIntent, PointerEvent, PointerPress, SurfaceFit, TextStyle, Transition,
    Tx, col, el, row, text, tok,
};
use omn_config::SurfaceEffects;
use super::theme::Theme;

use crate::apps::Entry;

use super::Dock;
use super::bubble::Bubble;
use super::layout::{
    DOT_CENTRE_FROM_BOTTOM, DOT_SIZE, SEPARATOR_RULE_H_RATIO, SEPARATOR_RULE_W,
    SEPARATOR_TEXT, TOOLTIP, TOOLTIP_ARROW_H, TOOLTIP_ARROW_TUCK, TOOLTIP_ARROW_W,
    TOOLTIP_BOX_H, TOOLTIP_H, TOOLTIP_PAD_X, TOOLTIP_RADIUS, TOOLTIP_TIP_GAP,
};
use super::settings_icon;
use super::theme;
use super::{Anchor, anim_band, anim_expansion, anim_in};

/// The hairline fill the hover label's box paints only so Rune cuts the interior of its outer
/// shadow (it punches that hole for a translucent box); the silhouette's own fill covers it, so
/// it never shows and the shadow keeps the spread it has always had.
const SHADOW_HOLE_ALPHA: f32 = 0.001;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Backend {
    Compositor,
    Simulated,
    Opaque,
}

fn resolve_backend(mode: omn_config::EffectMode, supported: bool) -> Backend {
    match mode {
        omn_config::EffectMode::Auto if supported => Backend::Compositor,
        omn_config::EffectMode::Auto => Backend::Opaque,
        omn_config::EffectMode::Compositor => Backend::Compositor,
        omn_config::EffectMode::Simulated => Backend::Simulated,
        omn_config::EffectMode::Opaque => Backend::Opaque,
    }
}

fn pill_colors(s: &Dock, backend: Backend) -> (rune::Color, rune::Color) {
    let glass = matches!(backend, Backend::Compositor | Backend::Simulated);
    let mut fill = theme::pill(glass, s.theme);
    if (s.style.effects.opacity - SurfaceEffects::dock_defaults().opacity).abs() > 1e-5 {
        fill = fill.alpha(s.style.effects.opacity);
    }
    (fill, theme::border(glass, s.theme))
}

pub(crate) fn view(s: &Dock, cx: &mut Cx<Dock>) -> El {
    let effects = s.style.effects;
    let supported = cx.window_backdrop_supported(rune::WindowBackdrop::Blur);
    let backend = resolve_backend(effects.mode, supported);
    let g = s.geometry;
    let radius = if (effects.radius - SurfaceEffects::dock_defaults().radius).abs() > 1e-5 {
        effects.radius
    } else {
        g.radius
    };
    let (pill_fill, pill_border) = pill_colors(s, backend);
    let rest = g.pill_rect();
    let items = g.item_rects();

    // The root draws nothing in the live dock: the headroom above the pill stays transparent,
    // takes no input (no `.hit()`) and clips whatever a magnified icon draws there.
    let mut root = el().w_full().h_full();
    if s.backdrop {
        root = root.fill(theme::snapshot_backdrop(s.theme));
    }

    // Auto-hidden keeps the surface mapped transparent and hit-testable only along the 6 pt
    // bottom trigger strip; the pill, row and band disappear until the pointer enters it.
    if s.auto_hidden {
        let trigger = g.trigger_rect();
        let trigger_el = el()
            .key("dock-trigger")
            .absolute(trigger[0], trigger[1])
            .w(trigger[2])
            .h(trigger[3])
            .hit()
            .transition(Transition::none())
            .motion_intent(MotionIntent::CUT)
            .on_hover_change(trigger_changed)
            .on_pointer_move_local(trigger_moved);
        return root.child(trigger_el);
    }

    // A headless capture paints the settled pose directly: a snapshot renders one frame, and a
    // `Live` snapped before the tree attaches reaches the paint on the next one. Scenes set
    // `backdrop`, so it doubles as the "captured, not animated" switch. The live dock keeps the
    // bindings, and its motion is covered by the render tests.
    let settled = s.backdrop;
    // An exit scene paints a frozen pose taken from a real animated run: every value below is
    // what that run presented, so the capture and the live frame agree.
    let capture = s.capture.as_ref();
    let frozen = settled || capture.is_some();

    // The pill behind the row. Its live rect widens with the curve in full mode and stays at rest
    // in place mode; the fill is the dark panel or the opt-in white glass, and the hairline is a
    // point lighter than either. The radius is AGS's 5/24, so the shape is a rounded rectangle,
    // not a capsule.
    let pill_rect = match capture {
        Some(c) => c.pill,
        None if settled => s.pill.get(),
        None => rest,
    };
    if backend == Backend::Simulated {
        let dark = s.theme == Theme::Dark;
        let t = tok::theme(dark);
        let accent = tok::accent(0, dark);
        root = root.child(
            el().key("dock-simulated-backdrop")
                .absolute(rest[0], rest[1])
                .w(rest[2])
                .h(rest[3])
                .radius(radius)
                .fill(t.card)
                .gradient(t.bg, accent.alpha(0.16)),
        );
    }
    let mut pill = el()
        .key("dock-pill")
        .absolute(pill_rect[0], pill_rect[1])
        .w(pill_rect[2])
        .h(pill_rect[3])
        .transition(Transition::none())
        .motion_intent(MotionIntent::CUT)
        .fill(pill_fill)
        .border(effects.border, pill_border)
        .radius(radius);
    if backend == Backend::Simulated {
        pill = pill.backdrop_blur(effects.blur_sigma);
    }
    if !frozen {
        pill = if s.anchor == Anchor::Pointer {
            // The pointer row's gain is the motion; the rect is snapped from it every frame, so
            // binding the live rect directly lets one global ramp drive it without a second
            // spring (and without the per-icon smoothing the old rule was rejected for).
            pill.live_rect(&s.pill)
        } else {
            pill.live_rect(s.pill.smooth_with(anim_in()).rest_with(s.timing.anim_out()))
        };
    }
    root = root.child(pill);

    // Each icon is three nested boxes so the two animated factors compose: the slot carries the
    // spread and the rise (neither is scaled by the expansion), the expander carries the shared
    // 1 -> 1.12 growth on its own 344 ms entry easing, and the square carries the cosine bell on
    // the 150 ms entry and the dock's exit curve.
    //
    // A real icon fills its slot with the theme's own drawing, aspect kept; an app whose icon did
    // not resolve keeps the slot and draws its initial on a muted tint instead. The square is the
    // same box either way, so a decode that lands never moves the row.
    for (i, (entry, r)) in s.apps.iter().zip(items.iter()).enumerate() {
        let mut slot = el()
            .key(format!("dock-slot-{i}"))
            .absolute(r[0], r[1])
            .w(r[2])
            .h(r[3])
            .transition(Transition::none())
            .motion_intent(MotionIntent::CUT)
            .origin(0.5, 1.0)
            // Rune snaps animated offsets to whole device pixels unless a scale or rotation is
            // above them. The pointer anchor needs the exact fractional slot position: a snapped
            // half-point would move the rest point under the pointer and open a gap in the row.
            // The centred row and its approved captures keep the snap.
            .pixel_snap(s.anchor != Anchor::Pointer);
        let mut expander = el()
            .key(format!("dock-expand-{i}"))
            .w_full()
            .h_full()
            .origin(0.5, 1.0);
        let mut square = el()
            .key(format!("dock-item-{i}"))
            .w_full()
            .h_full()
            .origin(0.5, 1.0)
            .label(&entry.name);
        if let Some(icon) = s.icons.get(i).filter(|icon| icon.is_ready()) {
            square = square.child(
                el().w_full()
                    .h_full()
                    .pixels_fit(icon.pixels(), SurfaceFit::Fit),
            );
        } else {
            square = square
                .radius(g.item_radius())
                .fill(theme::item(i))
                .items_center()
                .justify_center()
                .child(
                    text(initial(entry))
                        .key(format!("dock-label-{i}"))
                        .font(glyph(g.icon))
                        .color(theme::label()),
                );
        }
        if let Some(c) = capture {
            let offset = c.offsets[i];
            slot = slot.offset(offset[0], offset[1]);
            expander = expander.scale(1.0);
            square = square.scale(c.scales[i]);
        } else if settled {
            let offset = s.offsets[i].get();
            slot = slot.offset(offset[0], offset[1]);
            expander = expander.scale(s.expansion.get());
            square = square.scale(s.scales[i].get());
        } else if s.anchor == Anchor::Pointer {
            // One global gain already carries the motion: bind the values the per-frame snap
            // publishes, with no spring of their own. The expander is a constant 1 here.
            slot = slot.live_offset(&s.offsets[i]);
            expander = expander.scale(1.0);
            square = square.live_scale(&s.scales[i]);
        } else {
            slot = slot.live_offset(
                s.offsets[i]
                    .smooth_with(anim_in())
                    .rest_with(s.timing.anim_out()),
            );
            expander = expander.live_scale(
                s.expansion
                    .smooth_with(anim_expansion())
                    .rest_with(s.timing.anim_base_out()),
            );
            square = square.live_scale(
                s.scales[i]
                    .smooth_with(anim_in())
                    .rest_with(s.timing.anim_out()),
            );
        }
        root = root.child(slot.child(expander.child(square)));
    }

    // The separator hairline and, when no dynamic app runs, the configured message to its
    // right. Neither magnifies, scales, rises, shows a label or carries a dot; they ride the
    // row's live pose so the pill can widen around the app and settings slots without clipping.
    let separator_slot = match capture {
        Some(c) => c.separator,
        None if settled => s.separator_rect.get(),
        None => s.separator_rect.get(),
    };
    let rule_h = g.icon * SEPARATOR_RULE_H_RATIO;
    let mut separator = el()
        .key("dock-separator-slot")
        .absolute(separator_slot[0], separator_slot[1])
        .w(separator_slot[2])
        .h(separator_slot[3])
        .transition(Transition::none())
        .motion_intent(MotionIntent::CUT)
        .pl(g.separator_left_pad())
        .items_center()
        .child(
            el()
                .key("dock-separator")
                .w(SEPARATOR_RULE_W)
                .h(rule_h)
                .fill(theme::divider(s.theme)),
        );
    if !frozen {
        separator = if s.anchor == Anchor::Pointer {
            separator.live_rect(&s.separator_rect)
        } else {
            separator.live_rect(
                s.separator_rect
                    .smooth_with(anim_in())
                    .rest_with(s.timing.anim_out()),
            )
        };
    }
    root = root.child(separator);

    // The settings button's icon immediately right of the rule magnifies like an app icon (bell
    // scale, shared expansion and rise) and owns the running dot and hover label for the settings
    // window; it takes no app slot and opens `omn-settings-app` on a plain or Ctrl press.
    let rest_settings = g.rest_settings_rect();
    let mut settings_slot = el()
        .key("dock-settings-slot")
        .absolute(rest_settings[0], rest_settings[1])
        .w(rest_settings[2])
        .h(rest_settings[3])
        .transition(Transition::none())
        .motion_intent(MotionIntent::CUT)
        .origin(0.5, 1.0)
        .pixel_snap(s.anchor != Anchor::Pointer);
    let mut settings_expand = el()
        .key("dock-settings-expand")
        .w_full()
        .h_full()
        .origin(0.5, 1.0);
    let mut settings_square = el()
        .key("dock-settings-icon")
        .w_full()
        .h_full()
        .origin(0.5, 1.0)
        .radius(g.item_radius())
        .fill(theme::settings_icon_fill(s.theme))
        .role("button")
        .label("Settings")
        .items_center()
        .justify_center()
        .child(
            settings_icon::view(g.icon, theme::text(s.theme)).key("dock-settings-glyph"),
        );
    if let Some(c) = capture {
        settings_slot = settings_slot.offset(c.settings_offset[0], c.settings_offset[1]);
        settings_expand = settings_expand.scale(1.0);
        settings_square = settings_square.scale(c.settings_scale);
    } else if settled {
        let offset = s.settings_offset.get();
        settings_slot = settings_slot.offset(offset[0], offset[1]);
        settings_expand = settings_expand.scale(s.expansion.get());
        settings_square = settings_square.scale(s.settings_scale.get());
    } else if s.anchor == Anchor::Pointer {
        settings_slot = settings_slot.live_offset(&s.settings_offset);
        settings_expand = settings_expand.scale(1.0);
        settings_square = settings_square.live_scale(&s.settings_scale);
    } else {
        settings_slot = settings_slot.live_offset(
            s.settings_offset
                .smooth_with(anim_in())
                .rest_with(s.timing.anim_out()),
        );
        settings_expand = settings_expand.live_scale(
            s.expansion
                .smooth_with(anim_expansion())
                .rest_with(s.timing.anim_base_out()),
        );
        settings_square = settings_square.live_scale(
            s.settings_scale
                .smooth_with(anim_in())
                .rest_with(s.timing.anim_out()),
        );
    }
    root = root.child(settings_slot.child(settings_expand.child(settings_square)));

    let message_rect = match capture {
        Some(c) => c.message,
        None => {
            if s.geometry.shows_message() {
                Some(s.message_rect.get())
            } else {
                None
            }
        }
    };
    if let Some(rect) = message_rect {
        let label = s.separator_label.clone();
        let mut slot = row()
            .key("dock-message")
            .absolute(rect[0], rect[1])
            .w(rect[2])
            .h(rect[3])
            .transition(Transition::none())
            .motion_intent(MotionIntent::CUT)
            .items_center()
            .justify_center()
            .child(
                text(label)
                    .key("dock-message-label")
                    .font(SEPARATOR_TEXT)
                    .color(theme::muted(s.theme))
                    .truncate(),
            );
        if !frozen {
            slot = slot.absolute(0.0, 0.0);
            slot = if s.anchor == Anchor::Pointer {
                slot.live_rect(&s.message_rect)
            } else {
                slot.live_rect(
                    s.message_rect
                        .smooth_with(anim_in())
                        .rest_with(s.timing.anim_out()),
                )
            };
        }
        root = root.child(slot);
    }

    // The running dot: one per entry that has a window, hanging in the indicator strip under the
    // pill's edge. Like the hover label, it rides the very offset its icon rides, so a frame can
    // never draw them apart; the rise is the icon's alone and the dot neither rises nor scales.
    // Its y is a constant of the strip. It is a child of the root, not of the slot, because the
    // slot's rect is already in surface points and nesting it there would apply the offset twice.
    for i in 0..s.slides.len() {
        if !s.dots || s.window_count(i) == 0 {
            continue;
        }
        let mut dot = el()
            .key(format!("dock-dot-{i}"))
            .absolute(
                g.item_center(i) + frozen_slide(s, i) - DOT_SIZE / 2.0,
                g.window_h() - DOT_CENTRE_FROM_BOTTOM - DOT_SIZE / 2.0,
            )
            .w(DOT_SIZE)
            .h(DOT_SIZE)
            .transition(Transition::none())
            .motion_intent(MotionIntent::CUT)
            .radius(DOT_SIZE / 2.0)
            .fill(theme::dot(s.theme))
            .pixel_snap(s.anchor != Anchor::Pointer);
        if !frozen {
            dot = slide_el(s, i, dot);
        }
        root = root.child(dot);
    }
    if s.dots && s.settings_open() {
        let rest = g.rest_settings_rect();
        let mut dot = el()
            .key("dock-dot-settings")
            .absolute(
                rest[0] + rest[2] / 2.0 + frozen_settings_slide(s) - DOT_SIZE / 2.0,
                g.window_h() - DOT_CENTRE_FROM_BOTTOM - DOT_SIZE / 2.0,
            )
            .w(DOT_SIZE)
            .h(DOT_SIZE)
            .transition(Transition::none())
            .motion_intent(MotionIntent::CUT)
            .radius(DOT_SIZE / 2.0)
            .fill(theme::dot(s.theme))
            .pixel_snap(s.anchor != Anchor::Pointer);
        if !frozen {
            dot = settings_slide_el(s, dot);
        }
        root = root.child(dot);
    }

    // The hover label rides an ink-free anchor per entry, not a binding of its own. Each anchor
    // carries the very slide its icon rides (the same live value, the same spring), with the same
    // key on every commit, so the bubble can be a child of it and sit exactly on the icon's
    // presented centre even when the hover crosses items mid-flight. A label that bound the slide
    // itself would start from the previous item's position and spring across the row, out of time
    // with the icon it names; AGS keeps one label and moves it to the tick's own
    // `states[focus].x`, so it lands on the new icon and then tracks it.
    // The open card owns the air above the icon: the label would sit in the card's place, so it
    // waits for the close to come back.
    if s.tooltip && !s.menu_open {
        let hovered = s.pointer.and_then(|x| s.slot_at(x));
        for i in 0..s.slides.len() {
            let mut anchor = el()
                .key(format!("dock-tooltip-anchor-{i}"))
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .transition(Transition::none())
                .motion_intent(MotionIntent::CUT)
                .pixel_snap(s.anchor != Anchor::Pointer);
            if frozen {
                anchor = anchor.offset(frozen_slide(s, i), 0.0);
            } else {
                anchor = slide_el(s, i, anchor);
            }
            if hovered == Some(i)
                && let Some(label) = hover_label(s, i, backend)
            {
                anchor = anchor.child(label);
            }
            root = root.child(anchor);
        }
        if s.pointer.is_some_and(|x| s.on_settings(x)) {
            let mut anchor = el()
                .key("dock-tooltip-anchor-settings")
                .absolute(0.0, 0.0)
                .w_full()
                .h_full()
                .transition(Transition::none())
                .motion_intent(MotionIntent::CUT)
                .pixel_snap(s.anchor != Anchor::Pointer);
            if frozen {
                anchor = anchor.offset(frozen_settings_slide(s), 0.0);
            } else {
                anchor = settings_slide_el(s, anchor);
            }
            anchor = anchor.child(settings_hover_label(s, backend));
            root = root.child(anchor);
        }
    }

    // The input band sits above the glass and the row but paints nothing. It is the union of the
    // pill, every drawn icon and its rise, so the pointer can stay on a magnified icon above the
    // pill without leaving the dock and collapsing the curve (the anti-flicker reset). It opens
    // instantly and reports "outside" only after the dock's exit delay, so the region is always
    // ahead of the pointer on the way in and still armed for a re-entry on the way out.
    let band_rect = match capture {
        Some(c) => c.band,
        None if settled => s.band.get(),
        None => rest,
    };
    let mut band = el()
        .key("dock-band")
        .absolute(band_rect[0], band_rect[1])
        .w(band_rect[2])
        .h(band_rect[3])
        .transition(Transition::none())
        .motion_intent(MotionIntent::CUT)
        .hit()
        .hover_delays(std::time::Duration::ZERO, s.timing.exit_delay())
        .on_pointer_move_local(moved)
        .on_hover_change(changed)
        // The band routes a press to its icon; it is a surface, not a control. A button role
        // would put a nameless button in the accessibility tree and make the motion gate read
        // this ink-free leaf as a second painted box over every label.
        .on_background_press_tx(pressed)
        // A secondary press opens the window menu for the icon under it. While the menu is open
        // its own catcher owns every press but the card's hole, so a second right press closes
        // the menu and never reaches this handler.
        .on_secondary_press(secondary);
    if !frozen {
        band = if s.anchor == Anchor::Pointer {
            band.live_rect(&s.band)
        } else {
            band.live_rect(s.band.smooth_with(anim_band()))
        };
    }
    root.child(band)
}

/// The x a marker rides when the frame is frozen: a capture's own offset, or the settled target.
/// A live frame leaves it at zero and lets the binding carry the motion.
fn frozen_slide(s: &Dock, i: usize) -> f32 {
    match &s.capture {
        Some(c) => c.offsets.get(i).map_or(0.0, |offset| offset[0]),
        None if s.backdrop => s.slides.get(i).map_or(0.0, |live| live.get()[0]),
        None => 0.0,
    }
}

/// The one slide the dot and the hover label ride: the icon's own animated offset in x, so a
/// frame can never draw a marker ahead of or behind its icon. The pointer row carries its gain in
/// the published value; the centred row springs it exactly as the icons do, and the rect and
/// offset latches ignore the leave curve anyway, so only the entry animation matters.
fn slide_el(s: &Dock, i: usize, el: El) -> El {
    if s.anchor == Anchor::Pointer {
        el.live_offset(&s.slides[i])
    } else {
        el.live_offset(
            s.slides[i]
                .smooth_with(anim_in())
                .rest_with(s.timing.anim_out()),
        )
    }
}

/// The x the settings running dot rides when the frame is frozen.
fn frozen_settings_slide(s: &Dock) -> f32 {
    match &s.capture {
        Some(c) => c.settings_offset[0],
        None if s.backdrop => s.settings_slide.get()[0],
        None => 0.0,
    }
}

/// The settings dot and label ride the settings icon's animated x offset.
fn settings_slide_el(s: &Dock, el: El) -> El {
    if s.anchor == Anchor::Pointer {
        el.live_offset(&s.settings_slide)
    } else {
        el.live_offset(
            s.settings_slide
                .smooth_with(anim_in())
                .rest_with(s.timing.anim_out()),
        )
    }
}

/// The hover label's bubble for entry `i`.
fn hover_label(s: &Dock, i: usize, backend: Backend) -> Option<El> {
    let name = s.apps.get(i)?.name.clone();
    Some(hover_bubble(s, &name, s.geometry.item_center(i), backend))
}

/// The hover bubble for the synthetic cog: the settings window's launcher.
fn settings_hover_label(s: &Dock, backend: Backend) -> El {
    let rest = s.geometry.rest_settings_rect();
    hover_bubble(s, "Settings", rest[0] + rest[2] / 2.0, backend)
}

/// A label's bubble: a tight rounded bubble with a tail pointing at its icon, drawn above the
/// peak.
///
/// This Rune rev exposes no text measurement, so the box hugs the text inside a row that
/// reserves the name's maximum width, and the row centres the box on the icon's rest centre. The
/// anchor that carries the row supplies the slide, so everything here is static geometry. The row
/// is bounded by the room the icon has on both sides, so a very long name truncates instead of
/// drawing outside the surface: AGS can clamp nothing because its window spans the monitor, ours
/// is only the row.
fn hover_bubble(s: &Dock, name: &str, centre: f32, backend: Backend) -> El {
    let g = s.geometry;
    let max_w = (g.surface_w() * 0.6).min(2.0 * centre.min(g.surface_w() - centre));
    let x = centre - max_w / 2.0;
    // With Ctrl held the row rests, so the label floats one tip gap above the rest icon rather
    // than reserving the height of a magnified peak that is not drawn.
    let icon_top = if s.magnify_frozen {
        g.pad_bottom + g.icon
    } else {
        g.pad_bottom + g.peak() + g.rise_max()
    };
    let y = g.window_h() - (icon_top + TOOLTIP_TIP_GAP + TOOLTIP_BOX_H);
    let (fill, border) = pill_colors(s, backend);

    // One bubble, not a card with a tail stuck under it: the element hugs the name and keeps the
    // card's own box (so its shadow is cast from the card, not from the point), while
    // `shape_with` paints the whole silhouette — rounded card and its point as one ring — from
    // the width layout only knows at paint time. One fill means the label's translucency is even
    // across the join; the outline runs down into the point instead of across its base.
    // AGS toggles `.dock-tooltip`'s `visible` with no CSS transition, so it appears and
    // vanishes on the tick. Rune's default presence fade would ease the bubble in and out;
    // every node in the label cuts instead, which is deliberate (`MotionIntent::CUT`).
    col()
        .key("dock-tooltip-row")
        .transition(Transition::none())
        .motion_intent(MotionIntent::CUT)
        .absolute(x, y)
        .w(max_w)
        .h(TOOLTIP_BOX_H)
        .items_center()
        .child(
            el().key("dock-tooltip")
                .transition(Transition::none())
                .max_w(max_w)
                .h(TOOLTIP_H)
                .radius(TOOLTIP_RADIUS)
                // Rune cuts an outer shadow's interior hole only for a box that paints a
                // translucent fill (`see_through` in its paint build). This hairline does
                // that; the silhouette's fill, painted over it, hides it, so the card keeps
                // exactly the shadow it had before the point joined its shape.
                .fill(fill.alpha(SHADOW_HOLE_ALPHA))
                .shadow(4.0, 28.0, theme::shadow())
                .shape_with(move |[w, _], _| tooltip_bubble(w).shape(fill, border))
                .items_center()
                .justify_center()
                .px(TOOLTIP_PAD_X)
                .child(
                    text(name.to_owned())
                        .key("dock-tooltip-name")
                        .transition(Transition::none())
                        .truncate()
                        .font(TOOLTIP)
                        .color(theme::text(s.theme)),
                ),
        )
}

/// The label's silhouette for a card `width` wide: the card's box, its radius, the point centred
/// on the card. Only the exposed part of the 16x9 triangle shows, so the point's base is the
/// width that triangle already has where the card's bottom edge cuts it — the sides keep their
/// slope and the tip keeps its depth.
pub(super) fn tooltip_bubble(width: f32) -> Bubble {
    let exposed = TOOLTIP_ARROW_H - TOOLTIP_ARROW_TUCK;
    Bubble {
        width,
        card_h: TOOLTIP_H,
        radius: TOOLTIP_RADIUS,
        arrow: width / 2.0,
        half_base: TOOLTIP_ARROW_W / 2.0 * exposed / TOOLTIP_ARROW_H,
        tail_h: exposed,
    }
}

/// The one letter a fallback glyph shows: the app's initial, or `?` for a nameless entry.
fn initial(entry: &Entry) -> String {
    entry
        .name
        .chars()
        .next()
        .map(|first| first.to_uppercase().collect())
        .unwrap_or_else(|| "?".to_owned())
}

/// The fallback glyph: a little over half the slot, never below the 9 pt floor where it stops
/// reading. It is also the text-scale probe the snapshots read.
fn glyph(icon: f32) -> TextStyle {
    TextStyle::new((icon * 0.52).max(9.0), 600.0).family(Family::Named("Inter"))
}

fn moved(s: &mut Dock, p: PointerEvent, tx: &mut Tx) {
    // A reveal from the auto-hide trigger can land on a fresh band without a hover edge; make
    // sure the keyboard is held for this visit before reading the modifiers.
    s.sync_pointer_keys(true);
    // The hover label names the entry under the pointer, and it is drawn by the view, not bound:
    // crossing from one slot to another must run the view or the panel would keep the last name.
    // Inside one slot only live-bound values change, so the move paints without a commit.
    let before = s.pointer.and_then(|x| s.slot_at(x));
    let was_frozen = s.magnify_frozen;
    s.move_pointer_with(p.window_x, tx.mods().ctrl);
    // The view must re-run for a hovered slot or freeze change; inside one slot only live-bound
    // values change, so the move paints without a commit.
    if s.tooltip && before == s.slot_at(p.window_x) && was_frozen == s.magnify_frozen {
        tx.live_only();
    }
    // The pointer row's gain is frame-driven: ask for the poll round that starts or continues
    // the ramp in this same frame. A poll with no ramp is quiet.
    if s.anchor == Anchor::Pointer {
        tx.request_poll();
    }
}

fn changed(s: &mut Dock, inside: bool, tx: &mut Tx) {
    s.sync_pointer_keys(inside);
    let was_frozen = s.magnify_frozen;
    s.set_ctrl_frozen(tx.mods().ctrl);
    if inside {
        s.notify_pointer(true);
        if s.link.is_some() {
            tx.request_poll();
        }
        return;
    }
    s.rest();
    s.notify_pointer(false);
    if was_frozen != s.magnify_frozen {
        if s.anchor == Anchor::Pointer || s.link.is_some() {
            tx.request_poll();
        }
        return;
    }
    // Leaving removes the hover label, so the view has to run when the label is on; with it
    // off the only change is in bound values. The dots are bound either way.
    if !s.tooltip {
        tx.live_only();
    }
    if s.anchor == Anchor::Pointer || s.link.is_some() {
        tx.request_poll();
    }
}

fn trigger_changed(s: &mut Dock, inside: bool, tx: &mut Tx) {
    if !inside {
        return;
    }
    if s.reveal_from_trigger(true) {
        tx.request_poll();
    }
}

fn trigger_moved(s: &mut Dock, p: PointerEvent, tx: &mut Tx) {
    let in_band = s.pointer_in_band(p.window_x);
    if s.auto_hidden {
        if s.reveal_from_trigger(in_band) {
            tx.request_poll();
        }
    } else if s.link.is_some() {
        s.notify_pointer(in_band);
        tx.request_poll();
    }
}

fn pressed(s: &mut Dock, tx: &mut Tx) {
    let ctrl = tx.mods().ctrl;
    let was_frozen = s.magnify_frozen;
    s.press(ctrl);
    if was_frozen == s.magnify_frozen {
        tx.live_only();
    }
}

fn secondary(s: &mut Dock, p: PointerPress, tx: &mut Tx) {
    let ctrl = tx.mods().ctrl;
    let was_frozen = s.magnify_frozen;
    // Keep an already frozen rest pose for this menu too: if Ctrl was released without motion,
    // the row under the pointer is still at rest and the card must land on the visible icon.
    s.move_pointer_with(p.x, ctrl || was_frozen);
    s.open_menu();
    // Opening freezes the row and hides the label, so the view has to run when a card really
    // opened; a dock without a menu only moved bound values.
    if !s.menu_open && was_frozen == s.magnify_frozen {
        tx.live_only();
    }
}
