# Window shadow and blur under niri

Findings from tightening the `omn-settings` window shadow on 2026-12-21. They apply to any future
transparent Rune window that wants a rounded glass card and its own shadow.

## What the user saw

The settings window's shadow looked much larger on the top and left than on the right and bottom,
with a stepped falloff and a slightly grainy, hard-edged band around the card.

## Root causes

1. **The visible halo was niri's global window shadow, not the card's.** `~/.config/niri/rules.kdl`
   has a global `window-rule` with `shadow { softness 40 spread 5 offset x=0 y=5 color "#00000064" }`.
   niri draws it behind every window, around the whole 720×480 pt window (1080×720 px at scale 1.5),
   while the card sits inset inside the window. Reducing the card's own `.shadow(...)` cannot shrink
   that compositor halo.
2. **`WindowBackdrop::Blur` on the window blurred the transparent shadow margin too.** Rune blurred
   the entire surface, including the transparent padding around the card, and niri's default
   background noise (`noise 0.02`) added grain over it. That produced a translucent, noisy band
   between the card edge and the window edge with a hard cut at the window boundary.
3. **The card's Rune shadow was not drawn as expected in that mode.** `WindowBackdrop::Blur`
   switches Rune away from per-element Wayland blur materials; the card's
   `.system_material(SystemMaterial::Glass)` then no longer behaves like the glass-card path, and
   the card's own `.shadow(...)` is lost or clipped. In the headless render (no compositor) the
   shadow only occupied the 12 pt margin and was cut off at the window edge.
4. **12 pt of transparent padding was too little room for any shadow.** Even without the compositor
   halo, a shadow should reach zero alpha before the window edge; otherwise the window boundary is a
   visible cut.

## What works

- **Request blur per element, not per window.** Remove `.window_backdrop(WindowBackdrop::Blur)`
  from the window options and keep `.system_material(SystemMaterial::Glass)` on the rounded card.
  Rune then fills/blurs only the card's rounded region; the transparent margin stays clean.
- **Draw the card's own shadow inside a big enough transparent margin.** `omn-settings` now uses
  `SHADOW_PAD = 24 pt` on the root and `.shadow(3.0, 14.0, colour)` on the card (a short downward
  offset and a tight blur — roughly half the previous 28 pt reach). The alpha profile in the
  headless capture starts at 0 on the window edge, climbs smoothly to ~0.18 just outside the card
  border, and never touches the edge. Do not put `.clip_rounded` on the card: it clips its own
  shadow inside the margin.
- **Turn off niri's window-level shadow and grain for that app.** After any global window rules,
  match the app and disable both, and set the compositor corner radius to 0 so it does not clip the
  transparent window corners:

  ```kdl
  window-rule {
      match app-id="^omn-settings$"

      background-effect {
          xray false
          noise 0.0
      }
      shadow {
          off
      }
      geometry-corner-radius 0
  }
  ```

  niri reloads `rules.kdl` on change; the app itself needs no restart for the rule, though a new
  binary does.

## Checklist for another Rune window with a glass card

- Window: transparent, borderless, no `WindowBackdrop::Blur`; leave the background transparent.
- Card: rounded, `.shadow(offset_y, blur, colour)` with blur matching the padding, and
  `.system_material(SystemMaterial::Glass)` when blur is supported.
- Root padding: at least the shadow's full falloff (for blur 14, 24 pt is comfortable), so the
  shadow ends at alpha 0 before the window edge.
- niri: add the `window-rule` above for the app id, otherwise the global compositor shadow and
  background noise return.
- Compositors without behind-window blur still get the tint alone (`cx.window_backdrop_supported`
  is false, so the material is not attached) and the card's own shadow.

## Reference

Measurements and captures from the investigation were taken with `grim` and pixel analysis only;
never run `niri msg` or other compositor commands to inspect or change the live session. The
relevant Rune code is in the pinned checkout: `crates/rune/src/runtime/paint/build/primitives.rs`
(shadow casting vs. system material) and the Wayland backdrop policy/region modules.
