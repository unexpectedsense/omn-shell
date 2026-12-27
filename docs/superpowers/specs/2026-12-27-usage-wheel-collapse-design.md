# Collapsible CPU/RAM wheels — design

## Intent

The CPU/RAM block in the bar's right status row shows two narrow 26 pt wheels inset 3 pt from the
bar's top and bottom, with two outside labels. For users who want that horizontal space back, clicking either label should
collapse the block to a narrow vertical `CPU`/`RAM` label stack, hide the wheels with a short
motion, and pause the shared CPU/RAM sampler just as hiding the whole bar does. Clicking either
stacked label restores the wheels exactly as they were: same values, animation state and layout.

## Goals

- Expanded rendering stays byte-identical to today's bar.
- Pressing `CPU` or `RAM` toggles the whole block between expanded and collapsed; the two wheels
  never collapse independently.
- Collapsing hides both wheels with a short animation and reflows the block to a narrow column
  with `CPU` above `RAM`.
- The sampler stops reading `/proc/stat` and `/proc/meminfo` when no selected, manually shown bar
  has its wheels expanded. Expanding one resumes it with the existing baseline rules.
- The collapsed flag is per display, lives only in memory, and survives the bar being hidden and
  shown again.

## Non-goals

- Persisting the collapsed state in `settings.jsonc` or another file.
- Remembering it across bar restarts.
- Changing the CPU/RAM sampling intervals, thresholds, colors or wheel spin rules.
- Replacing the existing hide/show socket commands or monitor-selection rules.

## Constraints

- `omn-bar` motion follows the runtime clock; a motion change needs a `motion_gate` cell.
- The sampler is one thread for the whole process, so pausing is process-wide: it pauses only
  when no bar is both effectively visible and showing its wheels.
- Press handlers must not do file work; updating the sampler gate is an in-memory channel send.
- Render tests read the accessibility tree; keep the `CPU` and `RAM` names and their order.

## Approaches

1. **Rune presence transitions and matched labels (chosen).** Render the expanded and compact
   layouts conditionally from the collapsed flag. Removed wheels use a short scale-plus-fade
   presence transition; the labels use shared matched geometry so they travel into the vertical
   stack, and the block's layout settles through Rune's normal animated commit. The runtime clock
   drives the motion, Reduce Motion works automatically, and no bespoke frame timer is added.
2. **Manual progress clock in `Deck`.** Track a 0..1 progress value alongside the wheels and
   interpolate wheel opacity/scale/width in `poll`. This gives exact control but duplicates Rune's
   transition system, needs explicit reduce-motion handling and adds a second animation clock to
   the bar.
3. **Immediate swap with no motion.** Simplest, but does not meet the request for the wheels to
   hide with an animation.

## Design

### Interaction and view

- `Deck` (or the bar's usage view state) holds `collapsed: bool`, initially `false`.
- Each label is a pointer target with a pointer cursor. A press on either label calls one toggle:
  both labels share the same action and state.
- Expanded view remains `[CPU label][CPU wheel][RAM wheel][RAM label]` with the current gaps and
  keys. The labels also carry stable matched ids.
- Collapsed view removes the two wheel windows and renders a centred vertical column with `CPU`
  above `RAM`, using the same label font and palette, within the bar height. Both labels stay
  clickable; either one expands the block.
- The wheel containers leave and enter with a short scale/fade transition; the labels are matched
  across the layout change. The block's reduced width reflows the right status row.
- The compact scene uses stable keys for tests (`label-cpu-compact`, `label-ram-compact`) while
  keeping accessible names `CPU` and `RAM` in that order.

### Sampler demand gate

`usage::provider` gains a cloneable demand tracker fed with the existing `Commands`:

- per display: `selected`, `expanded`;
- process-wide: `manual_shown`;
- effective demand = `manual_shown && any(selected[i] && expanded[i])`.

Only an effective-demand edge sends `Command::Shown` or `Command::Hidden`, so rapid toggles do not
queue duplicate commands. The bar's press handler updates its display's `expanded` bit.
`BarGroup::hide/show` update `manual_shown`; `BarGroup::apply` mirrors selected displays into the
tracker. The provider thread and its `pause()`/baseline semantics are unchanged.

### Wheel state while collapsed

- While collapsed, `Deck` does not advance wheel spins or ask the runtime to wake for them, and
  ignores incoming readings it can avoid queueing; the last shown values remain in the deck.
- Expanding renders the wheels with their existing rows/values and lets the next reading spin or
  resume normally.
- Hiding the bar and showing it while the block is collapsed keeps the sampler paused. Expanding
  while the bar is shown resumes it immediately.

### Verification

- Unit tests for the demand gate (single/multiple displays, manual hide/show, selected changes,
  duplicate suppression).
- Bar render tests: clicking either label collapses, after the exit transition no wheels are
  presented, labels stack vertically with `CPU` above `RAM`, expanded geometry returns after
  clicking either stacked label, and collapsed state survives hide/show state calls.
- A `motion_gate` cell drives the real bar through collapse and expand and requires it to settle
  without jumping, reversing or continuing to wake.
- Existing `crates/omn-bar/snapshots/` remain byte-identical; add a compact bar preview scene and
  capture (with `verify-snapshots.sh` and README updated) to pin the new look.
- README documents the label toggle, compact layout and sampling gate behavior.
