# Settings light glass translucency

## Intent

In the light settings palette the content pane (86 % opaque) and sidebar (70 % opaque) sit so
close to opaque that over a dark desktop they read as flat white surfaces; the compositor blur
behind the card never shows through. Dark glass at 78 % / 65 % reads as glass because the
background bleeds through. Make the light glass panes visibly translucent too, while keeping the
opaque fallback when the compositor cannot blur.

## Decision

- Light + blur content fill (`outer_fill`) alpha goes from `0.86` to `0.68`.
- Light + blur sidebar tint alpha goes from `0.70` to `0.58` (including a configured six-digit
  `sidebar_fill`, which takes the sidebar's glass alpha).
- Dark glass values stay unchanged (`0.78` / `0.65`); opaque fallbacks stay `0.98` / `0.98`.
- The blur material, card shadow, borders, tiles, text contrast tokens and sidebar sheen recipe
  stay as they are.

## Non-goals

- No change to the dock, bar, settings state/save/worker logic or window rules.
- No change to the compositor blur request or tile fills.

## Verification

- `theme` tests pin the light blur alphas, the unchanged dark alphas, the opaque fallback, and
  the configured-sidebar alpha path.
- `cargo test --workspace`, `cargo clippy --all-targets -p omn-settings -p omn-dock`, rebuild and
  relaunch the live `omn-settings` binary under `nix develop -c` with PID verification; capture a
  live light screenshot and check the content/sidebar pixels show stronger background bleed.
