# Bar control-centre settings icon

## Intent

Users without the dock need a direct way to open the shared settings window from the bar. Add the
same settings cog used by the dock as a compact button in the control-centre card's header, right
of the `Control Center` title.

## Design

- The header becomes a row with the title on the left and a 24×24 pt settings button with no
  background on the right. The button has no tile fill, radius or hover wash; only the cog is
  drawn. The card width, height bounds, gaps and existing switch/language rows do not change.
- The glyph is Lucide's `cog` drawn with Rune `Shape`/`canvas` primitives (no image or SVG
  parser), on the dock's 24×24 grid at its 1.75 pt stroke, scaled to 75 % of the 24 pt button with
  round caps. The cog uses the bar's primary ink (`colors.base`).
- The button has key `control-settings`, role `button`, accessible label and tooltip from the
  localized key `control.settings` (`Settings` / `Configuración`).
- Pressing launches `omn-settings-app` directly without a shell, using the bar's existing launcher
  (spawned off the UI thread and reaped), then closes the control card. If the settings window is
  already running, the settings app focuses it through its existing single-instance socket.
- The control card's state owns an injectable launcher closure, defaulting to the bar's real
  launcher, so render/click tests record the command without starting a process.

## Non-goals

- No configuration key, no new page/action in `omn-settings-app`, and no bar launch shortcut.
- No shared crate extraction of the dock glyph; the bar's copy uses the same geometry and stays
  within `omn-bar`.
- No change to the bar itself, other popup cards, dock behavior or non-control snapshots.

## Verification

- Shape tests assert the cog has fourteen strokes, builds at all bar tile sizes and the source
  uses only Rune shape primitives.
- Render tests find `control-settings` with the localized accessible name and tooltip in the
  header, and assert its fill is transparent, its radius is zero and hovering adds no wash.
- Click test injects a fake launcher, asserts `["omn-settings-app"]` is requested exactly once and
  the open card closes.
- Regenerate only the six control-centre snapshots (`controls-*`) and verify everything else is
  byte-identical. Update README/AGENTS.
