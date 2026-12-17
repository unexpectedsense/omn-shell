//! The dock's drawing: one pill, a live row of pinned apps and an input band.

use rune::{Cx, El, Family, PointerEvent, PointerPress, SurfaceFit, TextStyle, Tx, el, text};

use crate::apps::Entry;

use super::Dock;
use super::layout::{DOT_CENTRE_FROM_BOTTOM, DOT_SIZE, TOOLTIP, TOOLTIP_H, TOOLTIP_TIP_GAP};
use super::theme;
use super::{Anchor, anim_band, anim_expansion, anim_in};

pub(crate) fn view(s: &Dock, _cx: &mut Cx<Dock>) -> El {
    let g = s.geometry;
    let rest = g.pill_rect();
    let items = g.item_rects();

    // The root draws nothing in the live dock: the headroom above the pill stays transparent,
    // takes no input (no `.hit()`) and clips whatever a magnified icon draws there.
    let mut root = el().w_full().h_full();
    if s.backdrop {
        root = root.fill(theme::snapshot_backdrop());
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
    let mut pill = el()
        .key("dock-pill")
        .absolute(pill_rect[0], pill_rect[1])
        .w(pill_rect[2])
        .h(pill_rect[3])
        .fill(theme::pill(s.style.glass, s.theme))
        .border(1.0, theme::border(s.style.glass, s.theme))
        .radius(g.radius);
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

    // The running dot: one per entry that has a window, hanging in the indicator strip under the
    // pill's edge. It rides the very offset its icon rides — the same bound value in x, the same
    // pixel snap — so a frame can never draw them apart; the rise is the icon's alone and the dot
    // neither rises nor scales. Its y is a constant of the strip, and a capture paints the frozen
    // slide. It is a child of the root, not of the slot, because the slot's rect is already in
    // surface points and nesting it there would apply the offset twice.
    for (i, live) in s.dot_offsets.iter().enumerate() {
        if !s.dots || s.window_count(i) == 0 {
            continue;
        }
        let slide = match capture {
            Some(c) => c.offsets.get(i).map_or(0.0, |offset| offset[0]),
            None if settled => live.get()[0],
            None => 0.0,
        };
        let mut dot = el()
            .key(format!("dock-dot-{i}"))
            .absolute(
                g.item_center(i) + slide - DOT_SIZE / 2.0,
                g.window_h() - DOT_CENTRE_FROM_BOTTOM - DOT_SIZE / 2.0,
            )
            .w(DOT_SIZE)
            .h(DOT_SIZE)
            .radius(DOT_SIZE / 2.0)
            .fill(theme::dot(s.theme))
            .pixel_snap(s.anchor != Anchor::Pointer);
        if !frozen {
            // Exactly the icon's own slide binding: a raw value would land the dot at once while
            // the icon is still travelling, which is the defect this shares the value to avoid.
            dot = if s.anchor == Anchor::Pointer {
                dot.live_offset(live)
            } else {
                dot.live_offset(live.smooth_with(anim_in()).rest_with(s.timing.anim_out()))
            };
        }
        root = root.child(dot);
    }

    // The hover label rides above the peak, so a drawn icon can never overlap it.
    if let Some(label) = hover_label(s) {
        root = root.child(label);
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

/// The hover label's row: the name of the entry under the pointer, one line above the peak.
///
/// The box hugs its text and truncates at 60 % of the surface, because this Rune rev exposes no
/// text measurement: the row reserves that room, the panel takes what it needs up to it, and the
/// row centres the panel on the slot, clamped so the ends never leave the surface. It draws only
/// when the label is on and the pointer is over a slot; a stale slot has no entry and no label.
fn hover_label(s: &Dock) -> Option<El> {
    if !s.tooltip {
        return None;
    }
    let g = s.geometry;
    let i = s.slot_at(s.pointer?)?;
    let name = &s.apps.get(i)?.name;
    let max_w = (g.surface_w() * 0.6).min(g.surface_w());
    let x = (s.slots.get(i)?[0] - max_w / 2.0).clamp(0.0, g.surface_w() - max_w);
    let y = g.window_h() - (g.pad_bottom + g.peak() + g.rise_max() + TOOLTIP_TIP_GAP + TOOLTIP_H);
    Some(
        el().absolute(x, y)
            .w(max_w)
            .h(TOOLTIP_H)
            .justify_center()
            .child(
                el().key("dock-tooltip")
                    .max_w(max_w)
                    .h(TOOLTIP_H)
                    .radius(6.0)
                    .fill(theme::pill(false, s.theme))
                    .items_center()
                    .justify_center()
                    .px(6.0)
                    .child(
                        text(name.clone())
                            .key("dock-tooltip-name")
                            .truncate()
                            .font(TOOLTIP)
                            .color(theme::text(s.theme)),
                    ),
            ),
    )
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
    // The hover label names the entry under the pointer, and it is drawn by the view, not bound:
    // crossing from one slot to another must run the view or the panel would keep the last name.
    // Inside one slot only live-bound values change, so the move paints without a commit.
    let before = s.pointer.and_then(|x| s.slot_at(x));
    s.move_pointer(p.window_x);
    if !s.tooltip || before == s.slot_at(p.window_x) {
        tx.live_only();
    }
    // The pointer row's gain is frame-driven: ask for the poll round that starts or continues
    // the ramp in this same frame. A poll with no ramp is quiet.
    if s.anchor == Anchor::Pointer {
        tx.request_poll();
    }
}

fn changed(s: &mut Dock, inside: bool, tx: &mut Tx) {
    if !inside {
        s.rest();
        // Leaving removes the hover label, so the view has to run when the label is on; with it
        // off the only change is in bound values. The dots are bound either way.
        if !s.tooltip {
            tx.live_only();
        }
        if s.anchor == Anchor::Pointer {
            tx.request_poll();
        }
    }
}

fn pressed(s: &mut Dock, tx: &mut Tx) {
    s.activate();
    tx.live_only();
}

fn secondary(s: &mut Dock, p: PointerPress, tx: &mut Tx) {
    s.move_pointer(p.x); // sets `pointer` and settles the pose at the press point
    s.open_menu();
    tx.live_only();
}
