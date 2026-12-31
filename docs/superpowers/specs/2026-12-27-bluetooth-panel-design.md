# Bluetooth panel in the bar — design

## Intent

Add a Bluetooth manager surface to `omn-bar` that opens from the Bluetooth icon and behaves like
the existing Wi‑Fi card: one layer-shell overlay per display, anchored under the bar next to its
trigger, closed by `Esc`, an outside click, or opening another bar popup. It uses BlueZ over D‑Bus
through zbus and an `org.bluez.Agent1` for pairing; all D‑Bus work runs off the UI thread.

This is **not** a toplevel window. There is no `WindowSpec`, no `app_id`, no activation socket and
no separate binary. The temporary text `bluetooth` button stays unchanged for now; clicking the
Lucide Bluetooth icon opens the new panel.

## Goals

- Header: adapter selector plus clickable `Powered`, `Scanning`, `Discoverable` and `Pairable`
  indicators.
- Device list with a type icon, name, state, and battery when `org.bluez.Battery1` provides it.
  Paired devices come first; unnamed discovered devices are hidden by default and can be revealed
  with a `Show unnamed (N)` toggle.
- Device menu (right click or `Enter`): Connect/Disconnect (`c`), Pair (`p`), Trust (`t`), Info
  (`i`), Remove (`d`, with confirmation).
- Pairing dialogs for PIN entry/display, passkey entry/display/confirmation, pairing
  authorization and service authorization.
- Full keyboard and pointer operation; `Esc` closes the open dialog/menu first, then the panel.
- Visible errors and a `connecting…` state per device.
- BlueZ updates arrive through `InterfacesAdded`, `InterfacesRemoved` and `PropertiesChanged`, with
  no polling.
- **Icon drawing constraint:** every built-in icon of this panel (the Bluetooth rune, device-type
  icons, status/battery glyphs, chevrons/close/action glyphs) is drawn in Rust with Rune
  `Shape`/`canvas` primitives. Lucide's 24×24 grid and shapes are only a visual/geometric model:
  no SVG files, no embedded SVG assets and no `stroke_svg` path strings. The existing Bluetooth
  icon's `Shape::stroke_with` polyline is the reference approach. Custom items from `items.jsonc`
  keep accepting SVG exactly as before; that path is unchanged.

## Non-goals

- File transfer, media player, audio profiles, WiFi, blocking devices.
- Persisting panel state or the collapsed/expanded choice; the panel and selection are in-memory.
- Removing or changing the temporary `bluetooth` text button.
- A standalone window/process or compositor app id.

## Approaches considered

1. **Bar overlay + provider thread + pure service module (chosen).** Mirrors the Wi‑Fi/sound/control
   cards and the `modules/usage/service` split. The UI gets snapshot updates through
   `OverlayHandle::update_if`; a process-wide provider owns zbus, signals and the agent. No new
   architecture exceptions.
2. **Separate toplevel app.** Rejected after clarification: the user wants a bar-attached surface
   like Wi‑Fi, not a window. It would also require a window id and single-instance socket.
3. **D-Bus directly from panel handlers.** Rejected: blocks the frame/input loop, violates the
   workspace's off-UI-thread rule and makes pairing waits impossible to keep responsive.

## UX and layout

- **Overlay**: `name: "omn-bar-bluetooth"`, top edge, overlay layer, interactive input, on-demand
  keys, `FitHeight`, same right-edge placement formula and 6 pt gap as the Wi‑Fi card. Dimensions
  match the Wi‑Fi card family: `PANEL_W = 270`, `MIN_H = 220`, `MAX_H = 460`, `PANEL_GAP = 6`.
  The card uses the same shared popup border, palette, glass material/backdrop and corner radii.
- **Header**: three-deep hierarchy: title `Bluetooth` with close button; adapter row with a
  combobox/popover adapter selector; four status pills in a wrapping/row layout. Active pills use
  the accent; disabled pills are muted and inert while `Powered` is off. Clicking a pill toggles
  its property, except `Scanning`, which calls `StartDiscovery`/`StopDiscovery`.
- **Device list**: scrollable rows with a 18 pt type icon, display name (alias, else name, else
  address), a small address/type subline and status chips: `Connected`, `Connecting…`, `Paired`,
  `Trusted`, `Pairing…`, battery percentage when present. Row selection is distinct from connection
  state. Paired first; within paired, connected first, then display name and address. Unnamed,
  unpaired, non-connected, non-trusted devices are hidden unless `Show unnamed (N)` is on.
- **Device menu**: anchored popover opened by right click or `Enter` on the selected row. Shows
  Connect/Disconnect, Pair (disabled when already paired), Trust/Untrust, Info, Remove. Letter keys
  `c`, `p`, `t`, `i`, `d` work directly on the selected device when no modal text field owns the
  key.
- **Dialogs**: bounded glass detail page inside the card with no dimmed or black scrim (the user
  rejected a black overlay): a dialog replaces the card body with the same glass fill, border and
  radius, keeps a fixed header and close button, and scrolls its body within the panel's `MAX_H`
  height cap:
  - PIN entry (`RequestPinCode`) with a text field and Pair/Cancel; PIN display (`DisplayPinCode`)
    read-only with Close.
  - Passkey entry (`RequestPasskey`, digits only, 0..=999999); passkey display
    (`DisplayPasskey`, updates `entered` count); passkey confirmation (`RequestConfirmation`).
  - Pairing authorization (`RequestAuthorization`) and service authorization (`AuthorizeService`,
    showing service name/UUID).
  - Remove confirmation and device information (name, alias, address, type/class, adapter,
    connected, paired, bonded, trusted, blocked, legacy pairing, RSSI, battery, UUIDs/services).
- **Feedback**: inline error banner at the top of the card, dismissed by a press or the next
  successful action. `connecting…`/`pairing…` stays visible until a property change or D-Bus error.
- **Empty/error states**: no BlueZ/daemon unavailable, no adapters, adapter powered off, no devices
  matching the filter.
- **Keyboard/mouse**: `Tab`/`Shift+Tab` cycles header controls and list; arrows, `Home`, `End`,
  `PgUp`, `PgDn` move selection; `Enter` opens the menu; `Space` activates a focused header control;
  `Esc` closes menu/dialog, otherwise the panel. Right click opens the device menu; left click
  selects; wheel scrolls the list. All controls are Rune buttons/rows with accessibility names.

## Architecture

### Pure service: `crates/omn-bar/src/modules/bluetooth/service/`

No `rune` imports (enforced by the architecture test). It owns:

- **Model**: `Adapter`, `AdapterId` (D-Bus object path string), `Device`, `DeviceId` (path string),
  `DeviceKind`, `Battery`, `AgentPrompt`/`AgentPromptKind`/`PromptAnswer`, `ActionError`, snapshot
  and pure helpers `display_name`, `is_unnamed_discovered`, `visible_devices(show_unnamed)` and
  `sort_devices`.
- **Backend trait**: a small seam for BlueZ operations and signal subscriptions; `bluetooth-classic`
  and `bluetuith` are reference only, not copied.
- **BlueZ backend**: blocking/async zbus 5.19 over the system bus; `ObjectManager.GetManagedObjects`
  at `/`, `Properties.Get/Set`, adapters `/org/bluez/hciX`, devices
  `/org/bluez/hciX/dev_XX_...`, `Battery1.Percentage`; signals via `MatchRule` +
  `MessageIterator`/object-server subscribers. Parses property maps into model values; malformed
  objects are skipped with an error notice, never panic.
- **Agent**: `org.bluez.Agent1` interface served on a dedicated zbus connection/path, registered
  with `AgentManager1.RegisterAgent(path, "KeyboardDisplay")` and `RequestDefaultAgent(path)`,
  unregistered on shutdown. Input/confirmation methods await UI answers through a channel without
  blocking the UI or the provider's command loop; display methods push a prompt and return
  immediately; `Cancel`/`Release` dismiss prompts.
- **Fake backend**: scripted adapters/devices/signals/action failures for every service/provider
  test. No test talks to real BlueZ or changes system state.

### Provider: `crates/omn-bar/src/modules/bluetooth/provider.rs`

One process-wide thread/channel (`Commands`, `PanelData`) like the network/audio providers. It
drives the backend, keeps the selected adapter, pending operations and current prompt, merges
signal events and agent requests, and publishes snapshots to every Bluetooth panel overlay with
`update_if`. Blocking BlueZ actions that can wait for pairing run on short-lived worker threads (or
equivalent non-blocking dispatch) so `AnswerPrompt` and property signals are never stuck behind a
blocking `Device1.Pair` call. Public functions: `channel()`, `spawn(panels, commands, rx)`,
`Commands::command(Command)`.

### Panel: `crates/omn-bar/src/modules/bluetooth/panel.rs` and `view/`

`panel::State` mirrors the Wi‑Fi card: `open`, `handle`, `trigger`, `pass_through`, `origin`,
`card`, `max_height`, `data: PanelData`, `selected: Option<DeviceId>`, `menu: Option<DeviceId>`,
`dialog: Dialog`, `show_unnamed: bool`, `commands`, `error`, `prompt` input drafts (`TextEdit`).
`toggle`, `shut`, `card_layout`, `apply`, `on_key`, `outside_press` and `view` follow the existing
panel contract; the overlay handle lifecycle is identical to `network::panel`.

### Bar, overlays and runtime integration

- `runtime/overlays.rs`: add `bluetooth(...)` overlay factory; add the Bluetooth panel handles to
  `BarGroup` so monitor masking, hide/show and `ClosePanels` cover them.
- `runtime/mod.rs`: create the Bluetooth channel, overlay per display, pass the panel/commands to
  `Bar::Setup`, subscribe panels to language/appearance repaint hooks, start the provider in
  `providers::start`, stop it on bar exit.
- `runtime/providers.rs`: add the provider spawn/stop arguments.
- `runtime/config_watch.rs`: repaint Bluetooth panels on palette/language/appearance changes.
- `bar/mod.rs`: `bluetooth_rect`, `bluetooth_panel`, `Popup::Bluetooth`, `toggle_bluetooth`,
  `close_bluetooth`, `Setup.bluetooth_panel`; include Bluetooth in `close_others`, `pass_through`
  rects, and `bar::init()` with `None`.
- `bar/view.rs`: keep `bluetooth_button` (temporary text button) exactly as-is. Make
  `bluetooth::view(colors)` the clickable Bluetooth **icon** button with pointer cursor, hover,
  accessible label `Bluetooth`, `.on_layout` and `.on_press(|s| s.toggle_bluetooth())`, keeping
  the existing `"bluetooth-icon"` key and position immediately before the Wi-Fi fan.

## Verification

- Pure tests for model parsing, display names, unnamed filtering, sorting (paired first, connected
  first within paired), battery and unknown device types.
- Signal/property parser tests from synthetic property maps/fixtures, including malformed entries.
- Agent tests: PIN/passkey/confirm/service prompts route through channels, reject/cancel paths,
  display passkey updates, Cancel/Release cleanup.
- Provider tests with the fake backend: initial list, adapter switch, toggles, connect/disconnect
  and `connecting…`, pair/trust/remove/info, errors, signals, duplicate/late results.
- Panel render/interaction tests: header controls click/keys, list ordering/hidden unnamed/battery,
  menu shortcuts `c/p/t/i/d`, right click/Enter, dialogs, `Esc` precedence, one popup at a time,
  bar icon opens/closes, overlay placement/outside hole.
- Existing bar/Wi‑Fi/sound/control snapshots and geometry stay unchanged; the temporary text button
  test stays unchanged. New panel preview/snapshot coverage is added for the Bluetooth card.
- No test executes real BlueZ or changes D-Bus/system state.
