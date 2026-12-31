# omn-shell

A desktop shell for [niri](https://github.com/YaLTeR/niri), built with
[Rune](https://github.com/anomalyco/rune). It holds three components today: `omn-bar`,
`omn-dock` and the shared `omn-settings-app` window, with component-neutral code in `omn-theme` and
`omn-config`.

## omn-bar

A frosted top bar for niri: one `wlr-layer-shell` surface per display, anchored to the top edge
and full width, reserving its height so maximized windows and tiled columns start below it
instead of underneath. It draws the workspaces, the focused window's title, a clock, two inset
CPU and RAM wheels, the Wi-Fi fan and the battery, plus whatever items `items.jsonc` adds, with a
translucent tint over compositor blur where the compositor offers it, a Rune-only simulated glass,
or a dense solid tint. Its dark/light theme, `effects.bar`/`effects.popups` settings and named
effect profiles live in `settings.jsonc` and the profile library, and apply to the bar and all
three popup cards.

## omn-dock

A bottom dock, also drawn with Rune: one `wlr-layer-shell` surface per display, anchored to the
bottom edge, a pill centred on the display whose row magnifies under the pointer with the AGS
curve and shows the icons of the apps in `pinnedApps`, followed by the unpinned apps that have a
window. It reserves only the pill's height. The surface is wider than the pill so a magnified
icon can grow upward without a resize; the transparent headroom takes no input.

```sh
cargo run -p omn-dock          # ./target/debug/omn-dock
OMN_DOCK_CONFIG=/tmp/dock.jsonc cargo run -p omn-dock
```

The dock's settings live in `~/.config/omynix/apps/omn-dock/dock.jsonc` (or `$OMN_DOCK_CONFIG`):
the pinned apps, the per-app icon overrides, the running dots (`dots.show`), the hover label and
its 36 pt of headroom (`tooltip.enabled`), the icon size, the magnification mode and anchor, the
three exit timings, the legacy glass and blur fills, the portable `effects.dock` block (mode,
opacity, radius, border, `blur_sigma`, frost), the dark or light theme, the display selection
(`monitors`: `all` or `selected` connector names), auto-hide (`autoHide.enabled` and
`autoHide.delay`, 0..=5000 ms) and the optional separator message (`separator.label`, default
`""`, trimmed and capped at 24 Unicode scalars; empty hides the message and keeps the rule and
cog icon). It is JSONC, written with
documented defaults on the first run and followed while the dock runs; a bad value warns and keeps
the default, and an out-of-range one clamps. The anchor and the sweep are read at start-up because
they size the surface and decide the poll, and newly connected or disconnected displays are not
picked up until a restart; the other keys, including a changed pinned list, apply to a running
dock. The geometry and the curve are documented in the crate
(`crates/omn-dock/src/main.rs`). `scripts/verify-dock-snapshots.sh` checks the captures in
`crates/omn-dock/snapshots/`, including the separator/label and auto-hide cells; after a visual
change regenerate them with `UPDATE=1 scripts/verify-dock-snapshots.sh`.

`pinnedApps` is an ordered array of `{ "id": "..." }` or `{ "id": "...", "cmd": "..." }`, 0 to 60
entries. The dock hides when there is neither a pin nor an open window. Each `id` resolves like
this:

1. `<id>.desktop`, matched case-insensitively, in `$XDG_DATA_HOME/applications` and then every
   `$XDG_DATA_DIRS/*/applications`; failing that, the entry whose `Name` matches exactly, and then
   the entry whose `StartupWMClass` matches. The entry supplies the label, `Icon`, `Exec` and
   `StartupWMClass`.
2. The `Icon` name, or the id's entry in `specialIcon`, is looked up in the GTK icon theme named by
   `gtk-icon-theme-name` (`gtk-4.0`, then `gtk-3.0`, then `org.gnome.desktop.interface icon-theme`
   from GSettings/dconf, default `hicolor`), its `Inherits` chain, and the icon directories
   declared by the theme's `index.theme` (scalable first, then rasters largest first, flat `apps`
   last; the freedesktop layout when it declares none) under `$XDG_DATA_HOME/icons`, `~/.icons`
   and `<XDG_DATA_DIRS>/icons` plus their `pixmaps`. `specialIcon` matches the pin's id first and
   then its `StartupWMClass`, ignoring case and a `.desktop` suffix; the first value the theme
   actually has wins. The icon draws in its theme box, as AGS draws it, not cropped to its ink,
   and an SVG rasterizes at the size the magnified icon reaches, so the zoom never upscales a
   rest-size bitmap; at rest Rune minifies it with its mip chain.
3. An id that resolves to nothing draws its first letter on a muted tint, so the slot stays legible.

The scans happen off the UI thread, and the decoded images are cached by app list, icon size and
display scale, so a reload that only changes a colour reads no icon file again. No `.desktop` or
icon file is read during a frame. The first run writes an empty `pinnedApps`, so a fresh install
shows the dock only while an app has a window, until you add a pin.

A left click focuses the app's first window, or launches it when none is open: the pin's `cmd`
when it has one, then the `.desktop` `Exec`, then the id. A right click opens a card above that
item listing the app's windows, the focused one in bold, then `Pin It`/`Unpin It` and, when there
are windows, `Close`; pressing a window focuses it, and Escape, a press outside, a change in the
entry's window count or a row change closes the card. The card's left edge sits on the item's,
flipping to the item's right edge near the screen's edge, its tail points at the item's centre and
floats clear of the magnified icon, and the row holds its magnification while the card is up. Each
entry with a window carries one dot in the strip under the icons, and the entry under the pointer
shows its name above the peak. Holding Ctrl freezes the whole row at its rest layout so left and
right presses land on the unmagnified icons and the card anchors to the rest icon; releasing Ctrl
restores magnification. On Wayland the dock takes keyboard focus only while the pointer is over
its band so it can receive the modifier state; moving the pointer off the dock returns the keys to
the window underneath. `Pin It` rewrites the `pinnedApps` array in `dock.jsonc` in place,
so comments and every other key survive; a file with no such key is re-rendered from the parsed
settings instead. The running dock reloads the new list at once.

A thin separator always divides the pinned apps on the left from the unpinned running apps on
the right, with a Lucide cog settings icon immediately to its right as the first item after the
rule, drawn over a translucent rounded tile that is near-white in the light theme. The optional
`separator.label` message (empty by default, so no text is drawn) follows the icon only when no
unpinned app is running; a non-empty label sits on its right and an empty label hides only the
text. Plain left and Ctrl+left presses on the icon launch `omn-settings-app`; the separator rule
itself is inert, Ctrl+pressing a non-empty message also opens settings, and a plain press on the
message is reserved for a future About popup and does nothing today. The settings icon
magnifies under the pointer like an app icon; the separator and message do not magnify, and none
of the synthetic slots carry a dot or open the app menu. The bell stays continuous as the pointer
crosses them and gaps between items, so neighbouring icons keep magnifying instead of the row
collapsing to rest.

Manual visibility and auto-hide are separate: `omn-dock hide` unmaps the dock manually and only
`show`/`toggle` undoes that, while `autoHide` collapses the dock to a transparent 6 pt trigger
strip at the bottom edge after the pointer leaves and reveals it when the pointer enters the
strip. `monitors` masks the docks created at start-up by connector name (`all` includes an unnamed
display; `selected` matches exact names and omits unnamed displays with a warning). The bar and
dock do not hot-plug displays: a new display needs a restart to get a surface, while selecting a
different existing display applies live.

### Compositor

The dock detects the session's compositor from the environment only; it never probes a socket or
runs a compositor command to find out. `OMN_WM=niri|hypr|mango|none` wins when set. Otherwise the
compositor's own signal is read and kept only if its path exists: `NIRI_SOCKET`,
`MANGO_INSTANCE_SIGNATURE`, or Hyprland's second socket at
`$XDG_RUNTIME_DIR/hypr/<signature>/.socket2.sock`. The desktop names `XDG_CURRENT_DESKTOP`,
`XDG_SESSION_DESKTOP` and `DESKTOP_SESSION` are the fallback. Crossed signals take the fixed order
Hyprland, niri, Mango and one warning lists every compositor that validated, not just the winner;
`OMN_WM` chooses instead. With nothing found the dock is a launcher and says so once.

Only niri has a backend today. At connect it runs `niri msg --json windows` and `niri msg --json
workspaces`, then follows `niri msg --json event-stream`; a stream that ends is retried after 1, 2,
4, 8 and then 10 seconds, and a decoded event resets the wait. Nothing polls. A compositor restart
is not a reconnect: the dock is a Wayland client and, like any client, ends with the compositor;
the next dock detects the new session at start-up. A Mango or Hyprland session lands in the
no-window-manager backend with one warning until step 8 of the roadmap.

The window set lands in each dock and feeds the join: an entry with a window gets its dot, a left
click focuses that window, the menu lists them, and an unpinned app with a window takes a row
after the pins. The event names and JSON shapes are **read in source** (`niri-ipc/src/lib.rs`);
they are evidence, not a guarantee, and a stream that cannot be read warns once and retries.

### Migrating the AGS dock

The AGS dock keeps its pinned list in `~/.config/omn-dock-ags/config.json` under `dock.pinnedApps`
and `dock.specialIcon`; this dock reads the same two keys from `dock.jsonc`. `omn-dock
--migrate-ags` copies them across:

```sh
omn-dock --migrate-ags                        # reads ~/.config/omn-dock-ags/config.json
omn-dock --migrate-ags /tmp/ags-config.json   # or an explicit source
```

It writes `dock.jsonc.new` beside your settings (or beside `$OMN_DOCK_CONFIG`), keeping every
other key the settings already had, and never edits `dock.jsonc` itself. Diff the two files,
rename `.new` over the original when it looks right, and restart the dock. Without the command,
open both files and copy `pinnedApps` and `specialIcon` into `dock.jsonc` by hand: pins keep
their `id` and optional `cmd`, and `specialIcon` maps an app id to an icon-theme name.

[`docs/dock-roadmap.md`](docs/dock-roadmap.md) is the step-by-step plan to parity with the AGS
dock, and the only place that work is tracked.

## omn-settings-app

The shared settings window for the bar and the dock. Its stable runtime identifiers keep the old
`omn-settings` name, so existing compositor rules, sockets, environment variables and profiles keep
working after the crate/binary rename.

```sh
cargo run -p omn-settings-app     # or omn-settings-app, or ./result/bin/omn-settings-app
omn-settings-app focus            # focus the running window through its activation socket
```

It opens one centred, floating, borderless glass window (about 720 × 480 pt) with `Bar`, `Dock`,
`Bluetooth`, `Effects` and `Lens` pages in sidebar order; it starts on `Dock`. Its dark/light palette follows the
dock's `theme` value read from `dock.jsonc` and switches live with the `Light theme` toggle. A
second `omn-settings-app`
invocation sends `focus` over `$OMN_SETTINGS_SOCKET`, else
`$XDG_RUNTIME_DIR/omn-settings.sock`; when the running window answers the new process exits `0`
and the first focuses its window (`omn-settings-app focus` exits `1` when no window answers and `2` for
unknown verbs). Without a runtime folder the window still opens and the failure is logged once.

- **Dock page**: the shared `Monitors` selection: `All monitors` (keeps the remembered list) or
  `Selected monitors` with a checklist of the start-up displays. Unnamed displays are shown
  disabled under `Selected monitors`; stored names that are not currently attached appear checked
  as `Not connected` and are preserved until unchecked. Empty and disconnected states explain
  that the bar and dock will be hidden. The `Show dots` and `Show tooltip` switches edit
  `dots.show` and `tooltip.enabled` in `dock.jsonc`. The `Light theme` and `Glass` switches edit
  `theme` (`"light"`/`"dark"`) and the dock glass shortcut (`style.glass` plus `effects.dock.mode`,
  writing `"opaque"` off and `"auto"` on); they are independent, giving dark, light, dark glass and
  light glass variants. `theme` also changes the settings window's own dark/light palette live, and
  both axes style the dock pill, the hover tooltip and the right-click window menu. Turning `Glass`
  off also clears `style.blur`, since blur implies glass. Every press updates the window immediately
  and queues a save; the save worker edits only the changed leaves in `dock.jsonc` and/or
  `settings.jsonc`, preflighting both from the documented defaults when a file is missing. If
  either file is malformed or an edit fails, neither is written and the inline error names the
  failing path; a failed second rename restores the first file best-effort.
- **Bar page**: the `Appearance` section adds `Light theme` and `Glass` switches writing `theme`
  and the bar glass shortcut (`style.glass` plus `effects.bar.mode`, `"opaque"` off and `"auto"` on)
  in the bar's `settings.jsonc` (independent of the dock's switches; defaults are dark and glass
  on), alongside the `Thick borders` switch (`thick_borders`) and the
  `Language` dropdown (`language`) with the same targeted edit. The closed combobox shows the
  current choice; opening it lists `Automatic` plus every discovered catalog in an anchored,
  height-capped scrollable list. A saved code with no catalog stays visible as a disabled,
  unavailable choice until another is selected.
- **Bluetooth page**: `Downloads folder` (`bluetooth.downloads_dir`) and `Open with`
  (`bluetooth.opener`) text fields with a `Save` button. Both paths and the opener are validated
  together on Save or Return; invalid input shows an inline error, keeps the drafts and queues no
  write. Typing alone never writes. A valid save trims both values and lets the worker edit only
  those two leaves in `settings.jsonc` in one atomic write, preserving comments, key order and
  unknown keys. External file edits refresh clean fields without clobbering a field being edited.
- **Effects page**: three surface cards (`Bar`, `Popups` and `Dock`), each with a mode selector
  (`Auto`, `Compositor`, `Simulated`, `Opaque`) and opacity, border, blur sigma and frost sliders,
  plus a read-only `Compositor blur: available/unavailable` capability note from Rune's
  `window_backdrop_supported(WindowBackdrop::Blur)`. The `Profiles` section shows the active
  profile (`None` or its name), a name field with `Save` and `Update`, per-profile `Apply` and
  `Delete` actions, and `Unapply` while active. `Save` snapshots the current displayed effect
  values under a trimmed 1..=40-scalar name; `Update` overwrites the active profile; `Apply` writes
  the profile into both component files; `Unapply` restores the snapshot captured before the first
  apply. Deleting the active profile is disabled until it is unapplied. Profiles store only effect
  settings, never themes or colours. The library is
  `~/.config/omynix/apps/omn-settings/effect-profiles.jsonc` (override `$OMN_SETTINGS_PROFILES`),
  accepted as JSONC and written atomically as pretty JSON at version 1; its watcher refreshes the
  list and active state on external edits.

Saving never happens on the UI thread: one worker drains generation-numbered jobs in order, a
2 s watcher picks up external edits (pausing while a save is in flight), and stale completions
cannot overwrite a newer choice. Neither the bar nor the dock has to be restarted for a setting
change; a changed monitor list applies live to the surfaces that already exist.

The window's sidebar glass tint is themeable through an optional
`~/.config/omynix/apps/omn-settings/colors.jsonc` (or `$OMN_SETTINGS_COLORS`), read at start-up.
Its key is `sidebar_fill`, a `#rgb`, `#rrggbb` or `#rrggbbaa` colour; a value without alpha takes
the sidebar's own glass alpha for the current mode. Missing keys, a missing file or an invalid
value keep the built-in defaults (dark `#3a494f` at 65% over blur, light `#d8dfe4` at 58%; the
light blurred content pane uses 68% alpha). The sidebar sits translucently over the card's
per-element backdrop blur with a subtle top sheen, so the wallpaper shows through as in Nautilus;
`design/2026-12-21-window-shadow-and-blur.md` records how the effect is put together.

## Requirements

- Linux with a Wayland compositor that supports `zwlr_layer_shell_v1`. niri is the tested one;
  other wlroots compositors and KDE are untested.
- `niri msg` on `PATH`: workspaces, the window title and workspace clicks go through niri's IPC.
- Rust 1.99.1 through rustup (`rust-toolchain.toml` pins it), or Nix.

## Build

```sh
nix develop          # runtime libraries and the pinned toolchain
cargo build -p omn-bar --release
cargo build -p omn-dock
cargo build -p omn-settings-app
cargo test --workspace

# or the packages directly
nix build .#omn-bar .#omn-dock .#omn-settings-app
nix build .#omn-shell           # one symlinkJoin with all three binaries
nix run .#omn-bar               # default; also .#omn-dock and .#omn-settings-app
```

All three binaries have Nix packages built from the same workspace recipe, with the runtime
libraries wrapped through `LD_LIBRARY_PATH`; `omn-shell` bundles them together.

The Nix package bundles the runtime libraries the windowing, graphics and font backends load:
Wayland, X11, GL/EGL, the Vulkan loader, fontconfig and FreeType. GPU drivers and Vulkan ICDs come
from the host system. On systems where adapter detection needs help, set `VK_ICD_FILENAMES` (or
`VK_DRIVER_FILES`) and `WGPU_BACKEND` in the bar's environment.

`scripts/verify-snapshots.sh` renders every capture in `crates/omn-bar/snapshots/` with the
commands below, checks them against `crates/omn-bar/snapshots/SHA256SUMS` and exits non-zero on
any diff. After an intended visual change run `UPDATE=1 scripts/verify-snapshots.sh` to rewrite
the list; run the plain script inside `nix develop` to verify a committed tree. It finds the
repository root, so it works from the root and from `crates/omn-bar`.

## Run

```sh
cargo run -p omn-bar            # or target/release/omn-bar, or ./result/bin/omn-bar
```

It runs windowless: there is no window to close, so `Ctrl+C` stops it. With `LD_LIBRARY_PATH`
unset it still starts, because the Nix wrapper supplies the libraries; a plain `cargo` build needs
`nix develop` or an equivalent environment.

The bar's own items and the programs they launch (`niri`, `walker`, `omynix-menu`, whatever
`on_click` names) must be on the `PATH` the compositor gives its children. Nothing else is bundled.

## Battery

The battery sits at the far right and is drawn rather than set in a font: a rounded outline, a
terminal, a fill proportional to the charge, and a bolt while the machine is connected. The
outline, terminal and bolt stroke use the `ink` palette token at `ink_alpha`; the fill uses the
`fill` token and stays solid. The bolt itself is a dark knockout filled with the clock pill's
background (`clock_fill`) and outlined in the same ink, so it reads over both the fill and the
empty body. `Charging` pulses it; `Plugged` and `Full` draw it still, with no fill motion at
`Full`. It appears only when the machine has a system battery.

It is read from `/sys/class/power_supply` every five seconds, off the frame loop. Supplies are
classified by their `type`, never by a fixed `BAT0` or `AC` name, and peripherals whose `scope` is
`Device` are ignored. Several batteries are one reading: capacity is weighted by their full
charge, power is summed, and any charging battery marks the whole machine as charging. If
`power_now` is missing, current times voltage stands in for it.

The tooltip shows the power and the percentage (`5.0W↓ 85%`); the arrow points down while
discharging and up whenever the machine is connected. While discharging at or below a configured
capacity the module blinks between that rule's opacity and 1.0. A lower threshold can blink
faster and deeper, and the lowest matching threshold wins. Reduced motion holds the matching
opacity instead of blinking. A watts-only update does not redraw a resting bar, but it does
refresh an open tooltip.

The colours and the blink live in
[`battery.jsonc`](#battery-signals), beside `colors.jsonc`.

The module's snapshots live in `crates/omn-bar/snapshots/`, and these regenerate them:

```sh
for s in 85 charging plugged full; do
  cargo run -p omn-bar -- --scene "battery-$s" --snap "crates/omn-bar/snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 0.5
done
for s in 15 5; do
  cargo run -p omn-bar -- --scene "battery-$s" --snap "crates/omn-bar/snapshots/battery-$s.png" \
    --crop battery --scale 2 --at 2.0
done
```

## Network

The Wi-Fi indicator sits immediately left of the battery and is drawn, not typeset: a dot and
three concentric arcs. The arcs light as signal bars (0–100: three at 67 or more, two at 34, one
above zero), and light outward one at a time while an attempt connects; reduced motion holds a
static frame. Disconnected or Wi-Fi off is a dimmed fan with a diagonal slash; Ethernet alone is a
drawn cable; limited connectivity or a captive portal keeps the fan and adds a warning mark.

Hovering shows `SSID (5.2 GHz)` and, on the next line, the interface's current rate
(`⇣1.2 MB/s  ⇡34 kB/s`); Ethernet shows the rate alone, and no network reads `Disconnected`. The
rate comes from `/sys/class/net/<iface>/statistics` while the tooltip or the panel is open, never
from a resting bar.

Clicking the indicator opens the panel below it, on the display whose bar was clicked. The header
has the `Wi-Fi` title and a switch for `WirelessEnabled`; the current network gets a row with the
fan, the SSID, a check and `Disconnect`. Opening scans once and then follows
`AccessPointAdded`/`AccessPointRemoved`; rows are deduplicated by SSID (the strongest AP wins)
and empty SSIDs are hidden. The list is split into `Known networks` (saved profiles minus the
current one; in range first by signal, then the dimmed out-of-range ones by name) and `Available
networks` (the scan minus the current and known SSIDs, by signal). A lock marks protected
networks. Saved rows add `Forget`, which asks for a second press before deleting the profile.

Known and open networks connect on click, including a saved profile with no access point in
range. A new protected network expands a password field (eight characters minimum) and
`Connect`, or Return; the secret is passed to NetworkManager once to create a saved profile,
and omn-bar never stores, logs or keeps it after the attempt. A wrong key reopens the field, a
saved key that stopped working (the router's password changed) reopens it too when its AP is in
range, and any other failure shows `Couldn't connect` and leaves the row retryable. The
footer's `Network settings…` replaces the panel content with a details view (header,
connection grid, DNS controls and, in the portal look, a captive-portal block); the back arrow
or Escape returns to the list and a press outside closes the panel. The signal, IP, gateway and
ping values are still placeholders, but the DNS section is live: it shows the active connection's
resolvers, `DHCP`, `Cloudflare` and `Google` apply their preset, and `Custom` opens a field
for one to three IPv4 addresses. A change writes the saved profile and reapplies it to the device
without dropping Wi-Fi; if `Reapply` is refused the profile stays saved for the next connection.
A network without a saved profile disables the controls. IPv6 DNS is not supported yet. The
`advanced_command` setting in [`network.jsonc`](#network-signals) is kept for a future
advanced link but the footer no longer runs it.

Everything is NetworkManager over D-Bus through `zbus`: the bar follows `State`, `Connectivity`,
`PrimaryConnection`, `WirelessEnabled`, the active access point and its `Strength`/`Frequency`,
plus both settings and access-point lists, without polling. When NetworkManager is stopped the
indicator dims and the panel says it is unavailable; starting it again recovers.

The indicator and panel snapshots live in `crates/omn-bar/snapshots/`, and these regenerate them:

```sh
for s in 3 2 1 0 connecting off ethernet limited unavailable; do
  cargo run -p omn-bar -- --scene "network-$s" --snap "crates/omn-bar/snapshots/network-$s.png" \
    --crop network --scale 2 --at 1.0
done
for s in list secret connecting error scanning details details-portal details-custom; do
  cargo run -p omn-bar -- --window omn-bar-panel --scene "panel-$s" \
    --snap "crates/omn-bar/snapshots/panel-$s.png" --size 270x540 \
    --scale 2 --at 1.0
done
for s in panel-light panel-light-solid; do
  cargo run -p omn-bar -- --window omn-bar-panel --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 270x540 \
    --scale 2 --at 1.0
done
```

Limitations: there is no secret agent, so a new protected network is typed in the panel; the
resulting profile is saved to disk and joins `Known networks`, where it can be reconnected or
forgotten. An open network is used only for the session and is not saved. NetworkManager writes
the key in its own keyfile and keeps its default `autoconnect`, so a saved network may join on a
later boot; omn-bar itself never stores or logs the password. There is no iwd backend yet (the
backend trait is the seam); scan completion depends on `LastScan` (with a three-second fallback);
access-point list events are dropped while no panel is open; the signal list scrolls when it
outgrows the panel's height cap.

## Bluetooth

The Bluetooth rune sits immediately left of the Wi-Fi fan. Clicking it opens the Bluetooth card
below the bar on that display, using the same width, glass card, radius and placement as the other
panels; opening it closes the Wi-Fi, sound and control cards, and clicking outside or pressing
`Esc` closes it. The existing temporary text `bluetooth` item in the status row is unchanged.

The card has a `Bluetooth` title and close button, an adapter selector with a popover for each
adapter BlueZ reports, and four clickable status pills: `Powered`, `Scanning`, `Discoverable` and
`Pairable`. The non-powered pills are disabled while `Powered` is off. Below them the device list
shows each device's Rune-drawn type icon, display name (alias, else name, else address), address and
type, status chips (`Connected`, `Connecting…`, `Paired`, `Trusted`, `Pairing…`) and battery
percentage when BlueZ reports one. Paired devices sort first, connected first within them; unnamed
discovered devices are hidden until the `Show unnamed (N)` switch is turned on. The list scrolls
inside the card's height cap.

Right-clicking a row, or pressing `Enter` on the selected row, opens its context menu: Connect or
Disconnect, Pair (disabled once paired), Trust or Untrust, Info and Remove. Info opens a bounded
glass detail page inside the card with the cached fields (address, type, adapter, flags, RSSI,
battery and UUIDs/services) in a scrollable body under a fixed header and close button. Dialogs
replace the card body with the same glass fill, border and radius — there is no dimmed or black
scrim — and stay within the panel height cap. Remove asks for confirmation first and only then
removes the device. With a device selected and no dialog or menu owning the keyboard, the
shortcuts `c`, `p`, `t`, `i` and `d` run Connect, Pair, Trust, Info and Remove; Pair is disabled
when the device is already paired.

Everything is keyboard and pointer operable: `Tab` and `Shift+Tab` cycle the card's controls, the
up/down arrows select devices, `Home`/`End` and `Page Up`/`Page Down` jump through the list,
`Space` activates a focused control and `Enter` opens the selected device's menu. The wheel scrolls
the list. `Esc` closes the innermost layer first: a pairing prompt or dialog, then the adapter
popover, then the device menu, then the panel. All controls expose accessible roles and labels.

Pairing uses the BlueZ `org.bluez.Agent1` interface registered as `KeyboardDisplay` on a dedicated
D-Bus connection. BlueZ requests become bounded pairing dialogs in the panel: PIN entry (`Pair` /
`Cancel`, letters and digits accepted), PIN display, passkey entry (digits only, `0`–`999999`),
passkey display with the digit count BlueZ reports, passkey confirmation, pairing authorization and
service authorization showing the service name and UUID. Answers return the exact
`Pin`/`Passkey`/`Accept`/`Reject`/`Acknowledge` reply to BlueZ. Display prompts are acknowledged;
`Esc` or Close rejects a request/confirmation (and acknowledges a display prompt); BlueZ `Cancel`
and `Release` clear the prompt, and closing an answered dialog returns focus to the panel. A pending
prompt appears in every open panel and can be answered from any of them. A text field owns its
typing, so letters typed there never trigger the device shortcuts.

Incoming Bluetooth file pushes use `org.bluez.obex.Agent1` registered through
`org.bluez.obex.AgentManager1` on a second session-bus connection; registering activates `obexd`,
which advertises OBEX Object Push on the adapter. An incoming push auto-opens the panel (if needed)
with an `Incoming file` dialog naming the sender device, filename and size; `Accept` returns a unique
path under obexd's cache root and `Reject`, Close or `Esc` declines it. Accepted transfers show a
compact progress row with received percentage/bytes, a bar, and a cancel button while active;
when a transfer completes it is moved into the configured `bluetooth.downloads_dir` (default
`~/Downloads/bluetooth`, created if missing) with a unique name so no existing file is overwritten.
Completed rows carry a small folder icon that opens the file's folder directly with the configured
`bluetooth.opener` (default `nautilus`; optional arguments allowed, the folder is appended as the
last argument, no shell or `xdg-open`), and finished rows stay until dismissed. Both settings apply
live without restarting the bar; progress comes from `org.bluez.obex.Transfer1` property signals, so
there is no polling.

The bar talks to BlueZ over D-Bus with `zbus`, off the UI thread: one provider thread reads the
managed objects, follows adapter/device/battery signals without polling and runs blocking pair,
connect and remove calls on short-lived workers so pairing prompts and property updates stay
responsive. The pure service layer lives in `crates/omn-bar/src/modules/bluetooth/service/` and
contains no Rune imports. All built-in Bluetooth icons are Rune `Shape`/`canvas` drawings; the
custom-SVG support in `items.jsonc` is unchanged.

The panel's snapshots live in `crates/omn-bar/snapshots/`, and these regenerate them:

```sh
for s in bluetooth-main bluetooth-header bluetooth-menu bluetooth-info bluetooth-remove bluetooth-pair bluetooth-passkey; do
  cargo run -p omn-bar -- --window omn-bar-bluetooth --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 320x540 \
    --scale 2 --at 1.0
done
```

## Control

```sh
omn-bar show
omn-bar hide
omn-bar toggle
omn-bar status
```

The client talks to the running bar over `$OMN_BAR_SOCKET`, else
`$XDG_RUNTIME_DIR/omn-bar.sock`. Every command prints the state it left (`shown` or `hidden`), so a
script can read it. Exit codes: `0` answered, `1` nothing listening or no socket to reach, `2`
unknown command.

Hiding fades and lifts the bar as one block, then unmaps each surface, which is what makes the
compositor give the reserved height back; showing remaps at once and brings the space and the bar
back the same way. One socket moves every display together. Without `XDG_RUNTIME_DIR` and without
`OMN_BAR_SOCKET` the bar runs without a socket, and clients exit `1`.

The dock mirrors the same interface:

```sh
omn-dock show
omn-dock hide
omn-dock toggle
omn-dock status
```

It listens on `$OMN_DOCK_SOCKET`, else `$XDG_RUNTIME_DIR/omn-dock.sock`, with the same line
protocol and exit codes (`0` answered, `1` no dock/socket, `2` unknown command). The reply is
always the effective aggregate state after the command (`shown` or `hidden`): `shown` when at
least one selected content display is visible, `hidden` otherwise. `hide` sets the process-wide
manual hidden flag, cancels timers and closes menus; `show` clears manual and auto-hide on every
display; `toggle` hides all when any display is visible and shows all otherwise. A display with
no pin and no open window is hidden regardless, and a `monitors` mask that selects no content
display answers `hidden`.

The settings window has its own activation socket (`$OMN_SETTINGS_SOCKET`, else
`$XDG_RUNTIME_DIR/omn-settings.sock`) and the `omn-settings-app focus` verb; it focuses the existing
window rather than opening a second one, and exits `1` when none runs.

A niri binding:

```kdl
Mod+Shift+ArrowUp { spawn "omn-bar" "toggle"; }
Mod+Shift+ArrowDown { spawn "omn-dock" "toggle"; }
Mod+comma { spawn "omn-settings-app"; }
```

## Control centre

The switch icon right of the battery opens a small card. Its header carries a compact,
background-free settings cog on the right; pressing it launches `omn-settings-app` (which focuses
an existing settings window through its activation socket) and closes the card. Its `Look & feel`
section has switches for thick popup borders, `Light theme` and `Glass`, and a `Language`
selector. The theme and glass switches share the bar's `settings.jsonc` handle with the Wi-Fi,
sound and control-centre cards, so a change repaints every bar surface at once. The selector shows
`Automatic` (follow the system locale) or one catalog's `<name> (<abbr>)`, and pressing it drops a
row per language in `lang/`; opening the card rescans that folder. A choice is saved in
`settings.jsonc` and applies to the bar and both panels at once. Escape, a primary press outside
the card, or the icon again closes it. Pressing the Wi-Fi icon while the card is open switches to
the Wi-Fi panel in the same click, and the reverse works too. Its snapshots regenerate with:

```sh
for s in off on; do
  cargo run -p omn-bar -- --window omn-bar-controls --scene "controls-$s" \
    --snap "crates/omn-bar/snapshots/controls-dark-$s.png" --size 220x252 \
    --scale 2 --theme dark --at 1.0
done
cargo run -p omn-bar -- --window omn-bar-controls --scene controls-language \
  --snap "crates/omn-bar/snapshots/controls-dark-language.png" --size 220x342 \
  --scale 2 --theme dark --at 1.0
for s in controls-light controls-solid controls-light-solid; do
  cargo run -p omn-bar -- --window omn-bar-controls --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 220x252 \
    --scale 2 --theme dark --at 1.0
done
```

The switch itself has its own preview, one scene per mode; the scene picks the mode, so the
theme flag does not change it:

```sh
for s in toggle-dark-off toggle-dark-on toggle-light-off toggle-light-on; do
  cargo run -p omn-bar -- --window omn-bar-toggle --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 120x80 --scale 2 --theme dark --at 1.0
done
```

## Sound

The speaker icon left of the Wi-Fi fan opens the sound card, and the card drives PipeWire through
`wpctl` and `pactl` (PulseAudio's tools speak to the same server). The track is a thick pill with
the knob inside it, the fill runs from the left edge to the knob's centre and the title shows the
value; a click jumps, a drag follows and throttles its commands to one every 50 ms, and the last
value always goes out on release. The fill dims to half while muted. `Output` lists the sinks the
server really has — the description, a Lucide glyph from the device's icon/form factor, and one
check on `pactl get-default-sink`'s answer. When a sink exposes several ports, the active port
(`active_port`) picks the glyph (headphones/headset, speakers, HDMI) and, when that port is usable,
the row shows its description; single-port and Bluetooth sinks keep their existing glyph. Choosing
a sink calls `pactl set-default-sink` and
normally carries streams along automatically; if a stream remains on the old default or on a sink
that no longer exists, it moves only that stream with `pactl move-sink-input`, leaving streams
explicitly routed elsewhere alone. More than five sinks scroll inside the card; an empty
list says `No output devices`.

`Input` is the microphone half: the same slider and mute button under a small grey title, its
percentage on the right, and the list of real sources below. The slider and mute drive
`wpctl @DEFAULT_AUDIO_SOURCE@`; the list comes from `pactl -f json list sources`, where monitors
(`.monitor` names or `device.class: "monitor"`) are dropped and every row carries the microphone
glyph. A source with several ports shows the active port's description, as a sink does. Choosing a
source calls `pactl set-default-source`, then, after 300 ms, `pactl move-source-output` for each
stream left on the old default or on a source that disappeared, leaving pinned streams alone. The
section appears only when `wpctl` can read the default source, so a machine without a microphone
simply hides it; with a readable level but no listed source the list says
`No input devices` and the slider is hidden.

`Output` also lists inactive one-sink outputs of the sound cards, derived from
`pactl -f json list cards`, as `<description> (activate)`. Choosing one calls
`pactl set-card-profile`, waits up to five seconds for the new sink, and makes it the default; the
inferred sink name is only a preference, and a sole new sink under another name is accepted. Zero
or several new sinks leave the default alone and show `Couldn't identify the new output`.
While the switch runs the list says `Changing…` and ignores presses. Multi-sink profiles such as
`pro-audio` are never offered, and channel layouts of one physical output (`hdmi-stereo`,
`hdmi-surround`, …) collapse to a single row; the active output is not listed again.

One `pactl subscribe` child stays alive for the bar's lifetime. A sink, source, card or server
event debounces for 100 ms, then the volume, mute, sinks, sources, cards and both defaults are read
again — so a multimedia key, another mixer, or an unplugged Bluetooth headset reaches the card and
the icon. Stream events (`sink-input`, `source-output`) are ignored: an application opening the
microphone does not re-read anything. The card body scrolls once it reaches 70% of the display's
height, so `Input` grows the card without pushing the footer off screen. The subscription
restarts after a failure with a 1, 2, 4, 8, then 10-second backoff, and opening the card re-reads
once. Volume is read with `wpctl get-volume` and set with `wpctl set-volume -l 1.0`, so over-
amplified values such as 120% are shown as they are while the slider still stops at 100.

The icon's waves follow the panel's ranges: none when muted or at zero, one up to 33, two up to
66, three above; a missing `wpctl` leaves the three waves and `Audio unavailable` in the card.
Wheel away from you over the icon raises the volume by 5 and toward you lowers it (`5%+` / `5%-`),
unmuting when raising from a muted sink; a middle click toggles mute; a left click opens or closes
the card. A failed command shows
one short line in the card and re-reads the real state — the tool's own text only reaches stderr.
Escape, a primary press outside the card, or the icon again closes it. Opening the sound card
closes the Wi-Fi panel, and opening either the Wi-Fi panel or the control card closes the sound
card, so only one is ever open. The footer's `Sound settings…` runs `pavucontrol` and
closes the card; when the program is not on `PATH`, the row is hidden.

Its snapshots regenerate with:

```sh
for s in "" "-muted" "-input-muted"; do
  cargo run -p omn-bar -- --window omn-bar-sound --scene "panel-sound$s" \
    --snap "crates/omn-bar/snapshots/panel-sound-dark$s.png" --size 320x360 \
    --scale 2 --theme dark --at 1.0
done
for s in panel-sound-light panel-sound-light-solid; do
  cargo run -p omn-bar -- --window omn-bar-sound --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 320x360 \
    --scale 2 --theme dark --at 1.0
done
for t in dark light; do
  for s in 0 18 65 100; do
    cargo run -p omn-bar -- --window omn-bar-slider --scene "slider-$s" \
      --snap "crates/omn-bar/snapshots/slider-$t-$s.png" --size 272x60 \
      --scale 2 --theme "$t" --at 1.0
  done
done
cargo run -p omn-bar -- --window omn-bar-device-icons --scene device-icons \
  --snap crates/omn-bar/snapshots/device-icons-dark.png --size 112x48 \
  --scale 4 --theme dark --at 1.0
```

The volume icon beside the control switch is drawn by the same code, so its preview is its own
window:

```sh
cargo run -p omn-bar -- --window omn-bar-volume --scene volume \
  --snap crates/omn-bar/snapshots/volume-dark.png --size 120x80 --scale 4 --theme dark --at 1.0
```

## CPU and RAM

Two wheels sit in the right-hand status row, immediately left of the sound icon. Each is a 26 pt
window (narrow, sized for three digits with minimal horizontal padding either side of its edge
rules) inset 3 pt from the bar's top and bottom, rounded and clipped at the corners, with a vertical
vignette and a faint gold rule down each side that fades to nothing at its ends. The current value
is centred in the largest type; the numbers above and below ride a cylinder —
`y = R · sin(d · 38°)`, shrinking by `cos(d · 38°)`.

Each wheel paints a short *belt*. At rest it is the value plus `WHEEL_PAD` (3) consecutive
neighbours on each side, and the meter is a ring: past `100` the padding paints `0`, and before
`0` it paints `100`, so `100` shows `0` below it and `0` shows `100` above it. A change of
at most `WHEEL_MAX_TRAVEL` (5) rows keeps every real integer between old and new; a longer jump
compresses to five rows — the two neighbours next to the movement, two evenly spaced fillers and
the endpoints — so `75 → 87` rolls through `76, 79, 83, 86` and `87 → 23` through
`24, 45, 65, 86`. Every row is a fixed-size box (width `WHEEL_W`, height `WHEEL_FONT_SIZE`)
anchored by its centre; only the position moves, and `El::scale` shrinks the neighbours around
that centre. Opacity is `1 - 0.5|d|` through one row and falls linearly to zero at `1.5`, so a
row at opacity zero is never built.

One continuous `pos`, in belt indices, eases from the change's start row to its end row on
`WHEEL_SPIN_EASING` (Rune's `Easing::EASE_IN_OUT`, smooth at both ends). The duration is
`WHEEL_ROW_MS` (110 ms) per row travelled, clamped to `WHEEL_ANIM_MS_MIN` (300 ms) and
`WHEEL_ANIM_MS_MAX` (650 ms). The central number and its level colour take the target from the
first frame; when the spin lands the temporary belt gives way to the rest strip of the new value
without a pop. A reading that arrives mid-spin waits in a one-slot queue (the last one wins) and
starts only after `WHEEL_HOLD_MS` (1200 ms) on the landing; a queued reading equal to the landing
is dropped. The bar wakes for the end of the hold through `Deck::wait`, so a settled wheel still
redraws nothing.

The `CPU` label sits 6 pt to the left of its window and the `RAM` label 6 pt to its right, so both
labels stay outside and the two windows meet at the centre with a 2 pt gap. The labels are 20%
smaller than the original nine-point size. The central value is neutral through 70, amber from 71
to 90 and red from 91; the neighbours stay neutral and inherit the position's opacity. One
semantic palette (`wheel_colors`) supplies every colour in both modes, as the toggle and the
slider do, so the view never names a colour of its own.

The digits take `WHEEL_FONT_RATIO` of the window height (0.44, tunable between 0.36 and 0.44).

Pressing either the `CPU` or the `RAM` label toggles both wheels together. Collapsed hides the
two wheel windows with a short scale and fade and shows a centred vertical `CPU`/`RAM` stack in
their place; the compact labels stay clickable and expand the pair again. Expanding restores the
original geometry and any spin that was in flight, resuming from the same position. The flag is
in-memory per display, starts expanded, survives hiding and showing the bar, and is not persisted
to any config file.

The wheels read the machine itself, through one shared sampler. It reads
`/proc/stat` every 3 s and `/proc/meminfo` every 10 s; the CPU share is
`100 · (1 - Δidle / Δtotal)` with `idle + iowait` as idle, and the memory share is
`(MemTotal - MemAvailable) / MemTotal`, falling back to
`MemFree + Buffers + Cached + SReclaimable - Shmem` when an older kernel has no `MemAvailable`.
The first CPU read only takes the baseline, so the first percentage lands after one interval.
Five consecutive failed reads paint `--` on that wheel alone; a good read clears the run, and
after one the next CPU read re-establishes the baseline. Reads stop whenever the bar is manually
hidden or no selected display has expanded wheels, and resume with the existing baseline rules
when both conditions clear again, so a paused interval never reaches the next share. A label
press only updates an in-memory demand gate. The wheel preview (`omn-bar-wheel`) starts on
`CPU_VALUE` and `RAM_VALUE`; the live bar starts on `--` and fills each wheel as its first
reading arrives. The `bar-dark` scene pins both wheels at 63 and 88, so the full-bar capture
needs no sampler and reproduces byte for byte; `bar-dark-compact` uses the same pinned state
with both wheels collapsed.

The block sits between the status divider and the sound icon, with the `bluetooth` button to its
left and the volume, Bluetooth, network, battery and control switch to its right.

Its snapshots regenerate with:

```sh
for s in dark-0 dark-7 dark-63 dark-63-5 dark-64 dark-100; do
  cargo run -p omn-bar -- --window omn-bar-wheel --scene "wheel-$s" \
    --snap "crates/omn-bar/snapshots/wheel-$s.png" --size 56x45 --scale 4 --theme dark --at 1.0
done
cargo run -p omn-bar -- --window omn-bar-wheel --scene wheel-light-63 \
  --snap crates/omn-bar/snapshots/wheel-light-63.png --size 56x45 --scale 4 --theme light --at 1.0
for s in bar-dark bar-light bar-solid bar-light-solid; do
  cargo run -p omn-bar -- --window omn-bar --scene "$s" \
    --snap "crates/omn-bar/snapshots/$s.png" --size 1280x33 --scale 2 --theme dark --at 1.0
done
cargo run -p omn-bar -- --window omn-bar --scene bar-dark-compact \
  --snap crates/omn-bar/snapshots/bar-dark-compact.png --size 1280x33 --scale 2 --theme dark --at 1.0
```

`wheel-dark-63-5` is the halfway point of the real `63 → 64` spin. `bar-dark` is the whole bar with
every live value pinned: the clock stays at `TUE DEC 01 11:41` as literal English strings, and the
CPU and RAM wheels rest at 63 and 88. `bar-light`, `bar-solid` and `bar-light-solid` pin the
configured light and glass-off appearances. `bar-dark-compact` pins the same state with the
collapsed `CPU`/`RAM` stack in place of the wheels. It reads no clock, time zone, language or
sampler, so it is byte-identical across runs and is checked by
`crates/omn-bar/snapshots/SHA256SUMS` like the other captures.

## Configuration

Every file is read at start-up, written with defaults on the first run, and followed while the bar
runs. Deleting `items.jsonc` falls back to the three items compiled into the bar.

### Colours

`~/.config/omynix/apps/omn-bar/colors.jsonc`, or `$OMN_BAR_COLORS`. The file is read as JSONC:
`//` and `/* */` comments and trailing commas are accepted, and the shipped file documents each
key where it sits.

```jsonc
{
  // Top-level keys are the dark theme's overrides. For light, add an optional "light" object with
  // the same keys; omitted keys keep the built-in light colours, and top-level keys never change
  // light.
  // The bar's glass tint; without alpha it takes the glass alpha for the mode (dark 0.42 with
  // blur, 0.78 without; light 0.50 / 0.86). With style.glass false the tint is opaque.
  "background": "#151619",
  "base": "#eff0f2",
  "accent": "#4392f7",
  "variant": "#a2a5aa",
  "heading": "#becdd4",
  // Optional example of the light overrides; same keys and formats as above.
  // "light": {
  //   "background": "#f4f6f8",
  //   "base": "#1f2933",
  //   "accent": "#2f6fed",
  //   "variant": "#5c6672",
  //   "heading": "#1f2933"
  // }
}
```

`#rgb`, `#rrggbb` and `#rrggbbaa` all parse. The top-level keys are the legacy **dark** overrides;
a `"light"` object accepts the same keys for the light theme (including `clock_fill`,
`clock_border`, the `app_*` pill/title tokens and their `_alone`/`_empty` states). If `"light"` is
missing or omits a key, light uses the built-in light colour, so an existing dark palette file
never leaks into light. A `background` without alpha takes the glass alpha for the current mode
when glass is on; an `#rrggbbaa` one keeps its own alpha; with `style.glass: false` the tint is
opaque. `heading` is optional and falls back to `base`; the centre date and, unless `app_ink`
overrides it, the window title draw with it. A missing key or a colour that does not parse keeps
that part's built-in colour and prints one warning. A palette generator (matugen, pywal) can write
the file from the desktop's theme and the bar follows without a rebuild. The battery picks its
colours by token name in [`battery.jsonc`](#battery-signals), not here.

### Battery signals

`~/.config/omynix/apps/omn-bar/battery.jsonc`, or `$OMN_BAR_BATTERY`. Its `ink` and `fill` name a
palette key (`base`, `accent`, `variant` or `heading`); `ink` colours the outline, terminal and
bolt stroke, scaled by `ink_alpha`, while `fill` colours the solid capacity fill. The `blink`
rules apply only while discharging.

```jsonc
{
  "ink": "base",
  "fill": "accent",
  "ink_alpha": 0.75,
  "blink": [
    { "at": 20, "period": 2.0, "opacity": 0.35 },
    { "at": 10, "period": 1.0, "opacity": 0.18 }
  ]
}
```

Tokens ignore case, and an unknown one warns and keeps that field's default. `ink_alpha` is
clamped to `0.1..=1.0`, a blink `period` to `0.3..=60` seconds and its `opacity` to `0..=1`; an
invalid blink entry is skipped with a warning. At or below a rule's `at`, the module loops
between its `opacity` and 1.0 every `period` seconds; the lowest matching threshold wins, and
equal thresholds keep the first listed. An empty `blink` list turns the blink off. Reduced
motion holds that opacity instead of blinking. If `ink` and `fill` resolve to the same colour in
either theme, the bar warns once that the bolt may vanish over the fill but still uses the file.
The file is reloaded while the bar runs; deleting it falls back to the defaults without writing
it again. Old `colors.jsonc` files with `battery`, `battery_warning`, `battery_critical`,
`battery_charging` or `battery_bolt` still load, and those keys are ignored.

### Network signals

`~/.config/omynix/apps/omn-bar/network.jsonc`, or `$OMN_BAR_NETWORK`. The only key is
`advanced_command`, a program and its arguments reserved for a future "Advanced…" link in the
details view. The footer no longer runs it, and an empty list no longer hides the footer; it
just leaves no command to run. `$HOME` expands when the command would run, not when the file
is read.

```jsonc
{
  "advanced_command": ["rio", "-e", "wifitui", "--theme=$HOME/.config/wifitui/theme.toml"]
}
```

The file is reloaded while the bar runs; deleting it falls back to the default command without
writing it again.

### Sound settings

`~/.config/omynix/apps/omn-bar/sound.jsonc`, or `$OMN_BAR_SOUND`. The only key is
`settings_command`, the program the card's `Sound settings…` footer opens. An empty list
hides the footer, and so does a program that is not on `PATH` — a press that could not run anything
would be a dead control. `$HOME` expands in each argument when the command runs.

```jsonc
{
  "settings_command": ["pavucontrol"]
}
```

The file is read at start-up; a malformed file warns and keeps the default. The default is written
on the first run.

### Settings

`~/.config/omynix/apps/omn-bar/settings.jsonc`, or `$OMN_BAR_SETTINGS`. It holds the popup border
weight, the language and the shared monitor selection:

```jsonc
{
  // Popup cards: a 2 pt border when true, the 1 pt one when false.
  "thick_borders": true,
  // "auto" follows the system locale; any code in lang/ selects that catalog.
  "language": "auto",
  // The bar's appearance: "dark" (the default slate) or "light". Applies live to the bar and its
  // Wi-Fi, sound and control-centre cards.
  "theme": "dark",
  // The frosted glass treatment. true draws the translucent tint and asks the compositor for
  // behind-window blur when available; false skips the blur material and uses a dense solid
  // tint.
  "style": {
    "glass": true
  },
  // Portable glass effects. "mode" is auto, compositor, simulated or opaque; colors still come
  // from the theme/palette. opacity is 0.05..=1, radius 0..=64 pt, border 0..=4 pt, blur_sigma
  // 0..=80 pt (simulated mode) and frost 0..=1. An effects block wins over legacy style keys.
  "effects": {
    "bar": { "mode": "auto", "opacity": 0.42, "radius": 0, "border": 1, "blur_sigma": 18, "frost": 0.55 },
    "popups": { "mode": "auto", "opacity": 0.42, "radius": 6, "border": 1, "blur_sigma": 18, "frost": 0.55 }
  },
  // Bluetooth file transfers. `downloads_dir` is an absolute path or `~/...`; completed
  // files are moved there and the folder is created when missing.
  "bluetooth": {
    "downloads_dir": "~/Downloads/bluetooth",
    // Program that opens a completed transfer's folder. May include arguments.
    "opener": "nautilus"
  },
  // Which displays draw the bar. "all" draws every display; "selected" draws only the listed
  // connector names (Display.name, e.g. "DP-1"). A newly connected display needs a restart.
  "monitors": {
    "mode": "all",
    "selected": []
  }
}
```

A missing key keeps its default (`thick_borders: true`, `language: "auto"`, `theme: "dark"`,
`style.glass: true`, `effects.bar`/`effects.popups` auto at the values above,
`bluetooth.downloads_dir: "~/Downloads/bluetooth"`, `bluetooth.opener: "nautilus"`), an unknown key
is ignored, and a value of the wrong type or an invalid Bluetooth path/opener warns and keeps the
default. Out-of-range effect numbers clamp to their documented ranges. The switches and the
selector edit only their own leaf in the file, keeping comments, key order and unknown keys; the
settings window edits the monitor block in both this file and `dock.jsonc` as one preflighted
transaction, writes `bluetooth.downloads_dir` and `bluetooth.opener` together in one atomic edit,
and writes `effects.bar`/`effects.popups`/`effects.dock` plus the profile library through the same
worker with rollback on failure. External edits are picked up by the watchers: `thick_borders`,
`theme`, `style.glass`, `bluetooth` and the `effects` blocks are remembered by the bar's shared
settings handle, `language` reloads the catalogs, `monitors` masks the displays live, and
profile-file edits refresh the active profile.
Deleting the file brings back the defaults.
The settings file's display precedence in `omn-settings-app` is a valid `monitors` in `dock.jsonc`,
then a valid one here, then `all`.

### Effects and profiles

The same effect schema is available per surface: `effects.bar` and `effects.popups` in
`settings.jsonc`, and `effects.dock` in `dock.jsonc`. Each object has `mode` (`"auto"`,
`"compositor"`, `"simulated"` or `"opaque"`), `opacity` (`0.05..=1`), `radius` (`0..=64` pt),
`border` (`0..=4` pt), `blur_sigma` (`0..=80` pt) and `frost` (`0..=1`). Defaults preserve the old
appearance: bar and popups are `auto` at opacity `0.42`, radius `0` / `6`, border `1`,
`blur_sigma` `18`, frost `0.55`; the dock is `opaque` at opacity `0.86`, radius `5` and the same
border/blur/frost values. Missing `effects` blocks map legacy keys: `style.blur: true` becomes
`compositor`, `style.glass: false` becomes `opaque`, and bar glass on or dock `style.glass: true`
becomes `auto`; an `effects` block takes precedence over the legacy keys.

- `auto` uses compositor blur when Rune reports the compositor supports it, otherwise the dense
  opaque fallback.
- `compositor` always requests the compositor material/backdrop; the compositor may ignore it.
- `simulated` draws a Rune-only themed underlay inside the surface and blurs it with
  `El::backdrop_blur`; it never blurs the desktop or asks the compositor for material.
- `opaque` paints a dense solid themed tint with neither material nor blur.

The capability check stays behind Rune's `window_backdrop_supported(WindowBackdrop::Blur)`; the
bar, dock and settings views contain no compositor-specific protocol code. The compositor boundary
is a request, not a guarantee: a compositor may ignore a requested blur/material, and in that case
`auto` is the mode that falls back to opaque, while `compositor` keeps requesting it.

Named profiles live in `~/.config/omynix/apps/omn-settings/effect-profiles.jsonc`, overridable with
`$OMN_SETTINGS_PROFILES`. The file is JSONC at version `1` with `active` (name or `null`), an
optional `base` snapshot while a profile is active, and a `profiles` array of `{ name, effects }`.
Applying a profile captures the current active effects in `base` only on the first apply, then
writes the profile's effects into both component files and sets `active`. Applying a second profile
replaces `active` and keeps the original `base`; manual effect edits remain allowed while one is
active. Unapplying restores `base` to both component files and clears `active`/`base`; it is a
no-op when no profile is active. Profiles contain only effect settings — themes and colours stay in
the component config and palette files. Names are trimmed, non-empty and at most 40 Unicode scalar
values; duplicates are rejected, and deleting the active profile is rejected until unapplied. The
file is written atomically as pretty JSON and watched alongside the component files.

### Languages

The bar's texts live in JSONC catalogs under `~/.config/omynix/apps/omn-bar/lang/`, or the folder
`$OMN_BAR_LANG` names. On the first run the bar writes `en.jsonc` and `es.jsonc` there from the
copies compiled into the binary; it never overwrites a file that already exists. If the folder
cannot be written, the built-in pair still runs and the failure is printed once on stderr.

Every `*.jsonc` file in the folder is read, up to 256 KiB each. A file that is too large, is not
valid JSONC, or has no `meta.code` is ignored with a warning; a valid file with the same code as
an earlier one (alphabetically) is ignored with a warning too. The folder wins over the built-in
catalogs, so a local `en.jsonc` may be edited or replaced. `format_version` is `1` for this build.

```jsonc
{
  "meta": { "code": "pt", "name": "Português", "name_en": "Portuguese", "abbr": "PT",
             "format_version": 1 },
  "date": {
    "days": ["segunda-feira", "…"], "days_short": ["seg", "…"],
    "months": ["janeiro", "…"], "months_short": ["jan", "…"]
  },
  "strings": {
    "sound.title": "Som",
    "wifi.connect_to": "Conectar a {ssid}"
  }
}
```

`date` lists seven day names Monday first and twelve month names January first; the bar draws the
short forms in upper case. `strings` maps stable English ids such as `sound.title` to the text.
`{name}` marks a named placeholder (`{ssid}`, `{percent}`, `{capacity}`); a placeholder the catalog
does not know is left as written. There is no plural handling: a catalog writes each message as
one string. Missing keys fall back to the built-in English and then to the key id itself; a
missing key is printed once.

`auto` reads `LC_ALL`, `LC_MESSAGES`, `LANGUAGE`, then `LANG`, takes the first non-empty value and
matches its language prefix (`es_AR.UTF-8` and `es` both select `es`). If nothing matches, or the
saved code no longer has a catalog, the bar uses `en`. Changing the language in the control card,
or editing `settings.jsonc` while the bar runs, repaints every surface with the new text at once.

Drawing keeps each panel at its size: a long language name or message is cut with an ellipsis
rather than growing the card. The rune text stack draws left-to-right scripts only, so a
right-to-left catalog is not mirrored, and a catalog's alphabet must be covered by the installed
fonts or the missing glyphs show as boxes.

### App names

`~/.config/omynix/apps/omn-bar/apps.jsonc`, or `$OMN_BAR_APPS`. The pill's title goes through an
ordered rule list: the first glob that matches the whole `app_id` wins, `*` stands for any run of
characters, and matching ignores case. A rule sets the name, and `italic` opts that one into the
italic face; every other name stays upright. `icon` names an SVG in the `icons/` folder beside
this file, which the title half paints in its ink before the name.

```jsonc
{
  "rules": [
    { "match": "ai.opencode.desktop", "name": "Opencode Desktop", "icon": "opencode" },
    { "match": "*firefox*", "name": "Firefox", "italic": true }
  ]
}
```

The icon is `icons/opencode.svg` beside `apps.jsonc` here; the `.svg` suffix is optional in the
rule. A missing file prints one warning and the name shows alone.

Put a specific rule before a general one, or the general one claims the id. Without a matching
rule the name is derived from the id: a `.desktop` suffix, the domain-like segments and a generic
last word (`Client`, `Desktop`) drop, `-` and `_` become spaces, and each word keeps its
capitalisation. So `com.mitchellh.ghostty` reads `Ghostty`, `dev.zed.Zed` reads `Zed`, and
`ai.opencode.desktop` reads `Opencode`.

### Items

`~/.config/omynix/apps/omn-bar/items.jsonc`, or `$OMN_BAR_ITEMS`. JSONC: `//` and `/* */`
comments and trailing commas are accepted.

```jsonc
{
  "left": [
    { "builtin": "square-terminal", "on_click": ["rio"] },
    { "builtin": "clock-4", "on_click": ["gnome-clocks"], "tooltip": "Clocks" }
  ],
  "center": [],
  "right": [
    { "svg": "~/icons/battery.svg", "size": 15, "ink": "accent",
      "on_click": ["gnome-power-statistics"] }
  ]
}
```

Each item names a drawing with `builtin` (one compiled into the bar: `square-terminal`, `clock-4`,
`calendar-days`) or `svg` (a path to your own, `~` is your home), and may set:

- `size`: in points, 15 when left out.
- `ink`: the palette colour it takes, `base` (default), `accent`, `variant` or `heading`.
- `on_click`: the program and arguments a click runs.
- `tooltip`: the bubble drawn under the bar while the pointer rests on the item.

A bad item is skipped with one warning and the rest of the region still draws.

## Blur on niri

The bar asks for `ext_background_effect_manager_v1` blur under a translucent tint. niri turns on
xray as soon as a surface blurs (it blurs the wallpaper instead of the windows underneath) and adds
grain over the blur, which reads as static on a bar. A layer rule fixes both:

```kdl
layer-rule {
    match namespace="^omn-bar$"

    background-effect {
        xray false
        noise 0.0
    }
}
```

Compositors without behind-window blur draw the tint alone, a little denser so content stays
readable. `RUNE_SYSTEM_MATERIAL=off` forces that path. The portable `effects` modes build on the
same boundary: `auto` asks for the material/backdrop only when Rune reports it available and falls
back to the dense tint, `compositor` still requests it, `simulated` stays entirely inside Rune's
drawn surface with `backdrop_blur` (it never blurs the desktop), and `opaque` requests nothing.

The settings window uses the same blur, requested per element so it covers only its rounded glass
card, and draws its own tight shadow inside a transparent margin. A global niri window shadow
would add a second, larger halo around the whole window and grain over the blur, so match the
window (after any global window rules) to turn both off:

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

## Fonts

Every text on the bar is set in Inter, looked up on the system. The static `Inter` collection
fontconfig exposes resolves only regular, medium and bold: a request for 300 lands on regular and
a request for 900 lands on bold, so a pair meant to read black against light comes out bold
against regular. When a weight below 400 or above 700 matters, name the variable family first:
`Family::Named("Inter Variable, Inter")`. The variable face carries the full `wght` axis, while
the static family stays last as a fallback; the comma list is a CSS family list, tried in order
before the sans slot. The empty-workspace greeting uses this so `World` draws in a real light
against a real black `Hello`.

## Architecture

`omn-shell` is a Cargo workspace with five members: the shared crates `crates/omn-theme` and
`crates/omn-config`, and the binaries `crates/omn-bar`, `crates/omn-dock` and
`crates/omn-settings-app`. The root manifest holds the shared dependencies, one `[patch]` table and
the shared lints. The shared crates never name a component: `omn-theme` holds the colour type,
JSONC reader and palette; `omn-config` holds the surgical JSONC editor, atomic file helpers,
canonical default texts, the monitor selection value and language catalog metadata. The bar's
code is arranged in layers, and a file may import its own layer or anything below it:

```text
runtime ──▶ bar ──▶ modules ──▶ ui, desktop ──▶ theme, i18n
```

- `runtime` starts the process, the providers, the config watcher and the control socket;
- `bar` is the bar's state, layout, regions and popups;
- `modules` holds each feature's model, parsers, backends, providers, panels and previews;
- `ui` and `desktop` are component-neutral widgets and the compositor/app integration;
- `theme` and `i18n` are the base: the palette, the JSONC reader and the language tables. The
  reader and the palette loader are re-exported from `omn-theme`, so the dock can parse its own
  files with the same code.

The dock is a separate member with its own `dock`/`runtime` split and its own snapshots, and its
own layer check (`crates/omn-dock/tests/layers.rs`). It must not import from `omn-bar`, which is a
binary crate: anything both need lives in `omn-theme` or `omn-config`. The settings window is a
separate binary too, depending only on `omn-config`, `omn-theme` and `rune`; neither component
imports it, and it edits the two config files for them. The layer checks reject `omn_bar`,
`omn_dock` and `omn_settings_app` inside the shared crates.

`crates/omn-bar/tests/architecture.rs` checks every `crate::`/`super::` path under
`crates/omn-bar/src/`, resolves reexports, and fails on a new upward import. A short allowlist
records the couplings that exist today — mostly providers holding the overlays they update, and
the wheel reading the bar height — each with the change that removes it. The full rule, the
allowlist and the known debt (the CPU/RAM wheel is not yet generic,
`network`/`audio`/`battery` still mix service and view code, and six files are over a
thousand lines) are in [`docs/architecture.md`](docs/architecture.md).

## Built with Rune

The root `Cargo.toml` pins `anomalyco/rune` at
`efdfd97e11b2c22120014f495cb4ef3c198f9719` in `[workspace.dependencies]`. Cargo does not inherit
`[patch.crates-io]` from a dependency, so the nine patched crates sit in that same manifest at
the same rev; bump them together. `8fd139591` on `dev` does not compile (a duplicate `Gradient`
re-export in `rune-core`), which is why the pin stops one commit short of it.

## Licence

MIT for the crate. The three icons in `crates/omn-bar/icons/` are Lucide drawings under the ISC
licence; see `crates/omn-bar/icons/LICENSE`.
