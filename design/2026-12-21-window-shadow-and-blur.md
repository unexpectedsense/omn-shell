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

## Translucent sidebar glass (the Nautilus look)

`omn-settings` adopted the effect of the Nautilus sidebar on 2026-12-21. Reuse this recipe for any
other panel that should read as tinted glass instead of a flat fill.

What the reference does: Nautilus' GTK CSS draws its sidebar with
`background-color: alpha(@ntl-accent-base, 0.65)` where the accent base is `#3a494f` (OKLCH
`0.395 0.021 224`), over a transparent window whose backdrop is blurred by the compositor. The
slate tint is therefore only 65% opaque, and the wallpaper's own light and colour show through the
blur: the top stays cool slate while a brighter or warmer wallpaper region near the bottom lifts
the panel gradually, without any authored gradient having to mimic it. The 2 px right border and
the selected row are separate details.

How `omn-settings` reproduces it:

1. **Blur the glass surface per element, not the whole window.** Keep `WindowBackdrop::None` (no
   `.window_backdrop(WindowBackdrop::Blur)`) and attach `.system_material(SystemMaterial::Glass)` to
   the card. The compositor then blurs behind the card's rounded region only, and the niri
   `window-rule` turns off the compositor's global window shadow and noise (see the section above).
2. **Split the card's tint between its panes.** A single card-level fill sits under the sidebar and
   makes it opaque. `settings-card` now carries no fill (only the radius, shadow and glass
   material); `settings-sidebar` and `settings-content` each paint their own fill with matching
   per-corner radii (`[OUTER_RADIUS, 0, 0, OUTER_RADIUS]` and `[0, OUTER_RADIUS, OUTER_RADIUS, 0]`).
3. **Give the sidebar the translucent slate tint.** Dark+blur uses OKLCH `0.395 0.021 224` (hex
   `#3a494f`) at alpha `0.65`; over a dark wallpaper that composites to the screenshot's
   `rgb(44, 55, 60)`, and over a bright bottom it warms naturally. Light+blur uses `#d8dfe4` at
   `0.58`, and the light blurred content pane uses 68 % alpha so the backdrop blur shows through
   both panes. Without blur the fallback is nearly opaque (`#101419` at `0.97` dark, `#eceff2` at
   `0.98` light) so the panel stays readable when no compositor blur exists.
4. **Add a subtle sheen for flat wallpapers.** The sidebar also paints
   `.gradient(white.alpha(0.055), Color::TRANSPARENT)` (light: white at `0.18`) in dark+blur. It is
   a gentle top-to-bottom light falloff in the sidebar itself, so the panel still has depth when
   the wallpaper behind it is uniform.
5. **Keep the outer border in an overlay.** Since both panes now fill the whole card, draw the
   1 px `outer_border` on an absolute `settings-outline` child after the panes so their fills do
   not cover it.

The tint is exposed through the optional palette file
`~/.config/omynix/apps/omn-settings/colors.jsonc` (`$OMN_SETTINGS_COLORS` overrides the path): the
key `sidebar_fill` accepts `#rgb`, `#rrggbb` or `#rrggbbaa`. A six-digit value takes the mode's
own glass alpha; an eight-digit one keeps its alpha. A missing file/key or an invalid value warns
once and keeps the built-in defaults above.

For another piece: put the blur material on a container without an opaque ancestor fill, give the
piece its own translucent fill with the desired alpha (about `0.65` over blur for a slate panel),
optionally layer a faint white-to-transparent vertical gradient, and only use the opaque fallback
when `cx.window_backdrop_supported(WindowBackdrop::Blur)` is false.

## Reference

Measurements and captures from the investigation were taken with `grim` and pixel analysis only;
never run `niri msg` or other compositor commands to inspect or change the live session. The
relevant Rune code is in the pinned checkout: `crates/rune/src/runtime/paint/build/primitives.rs`
(shadow casting vs. system material), the Wayland backdrop policy/region modules, and
`El::system_material` / `El::gradient` in `crates/rune/src/el/`.
