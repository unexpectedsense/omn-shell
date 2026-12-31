# Bluetooth Bar Panel Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a Wi‑Fi-style Bluetooth overlay panel to `omn-bar`, opened from the existing Lucide Bluetooth icon, with BlueZ-backed adapters/devices, adapter toggles, connect/pair/trust/remove/info actions, pairing dialogs and keyboard/mouse control.

**Architecture:** A pure `modules/bluetooth/service/` layer owns the model, BlueZ zbus backend, signal parsing and `org.bluez.Agent1`; a process-wide provider thread publishes `PanelData` snapshots to per-display Bluetooth overlays via `OverlayHandle::update_if`. The panel (`panel.rs`, `view/`) mirrors the Wi‑Fi card lifecycle and uses Rune-drawn built-in icons. The bar keeps the temporary `bluetooth` text button untouched; the Bluetooth icon toggles the panel.

**Tech Stack:** Rust 2024, Rune `efdfd97` (`OverlaySpec`, `OverlayHandle::update_if`, `Shape`/`canvas`, `KeyEvent`, `TextEdit`/`text_input`, `ScrollSpec`), zbus 5.19, `async-channel` for agent prompt handoff, existing `omn-bar` theme/palette/panel helpers.

**Spec:** `docs/superpowers/specs/2026-12-27-bluetooth-panel-design.md`

## Global Constraints

- Work on branch `development`. Do not commit or push unless the user explicitly asks; the commit steps below are only when asked.
- Layer rule: `runtime -> bar -> modules -> (ui, desktop) -> (theme, i18n)`. No new architecture exceptions; `modules/*/service/` directories must not import `rune`.
- All D-Bus work stays off the UI thread: UI handlers only mutate state and send in-memory commands. BlueZ calls, signals and Agent1 live in service/provider threads; no polling. Tests never talk to real BlueZ/D-Bus, run `niri`/`mmsg`/`hyprctl`, or change system state.
- Built-in Bluetooth panel icons are drawn in Rust with Rune `Shape`/`canvas` primitives; Lucide is only the geometry/design model. No SVG files/assets and no `stroke_svg` path strings for these icons.
- Existing custom `items.jsonc` SVG items remain supported exactly as today; do not touch that path.
- The temporary text button `bluetooth` (`widgets::bluetooth_button`, `BLUETOOTH_COMMAND`) and its test stay unchanged. Only the Lucide Bluetooth icon (`bluetooth-icon`, accessible name `Bluetooth`, immediately before the WiFi fan) becomes clickable and opens the panel.
- The Bluetooth surface is a layer-shell overlay per display like Wi‑Fi (`omn-bar-bluetooth`, top edge, overlay layer, `FitHeight`, right-edge placement with gap 6); no toplevel window, no `app_id`, no activation socket, no new binary/crate.
- One Bluetooth provider per process; one popup open at a time per bar (Wi‑Fi, control, sound, Bluetooth close each other on the same bar). Panel state is in-memory, not persisted.
- Keep existing bar/Wi‑Fi/sound/control snapshots and geometry byte-identical; only new Bluetooth captures may be added. Feeds/rename identifiers and Rune pin stay unchanged.
- Existing `cargo clippy` network findings are pre-existing; do not add findings in touched files.

## Review Focus

- BlueZ returns no adapters, no devices, or an adapter powered off: panel shows a clear empty/disabled state without panicking; header status pills for off adapters are inert.
- Unnamed discovered devices stay hidden by default, toggle reveals them, and sorting keeps paired devices first (connected before disconnected within paired).
- Pairing prompts arrive while `Device1.Pair` is blocked: the UI stays responsive, the prompt is visible, accept/reject/cancel and BlueZ `Cancel`/`Release` all complete or clear without deadlock.
- Rapid actions (double Connect, Connect then Pair, Remove while connected, adapter change during scan) set/clear pending state and errors without stale updates from an earlier operation.
- Opening Bluetooth closes Wi‑Fi/sound/control on that bar and vice versa; outside click/Esc closes the right layer first (dialog, menu, then panel), and monitor masking/hide closes the panel.

---

### Task 1: Pure Bluetooth model and module split

**Files:**
- Create: `crates/omn-bar/src/modules/bluetooth/mod.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/icon.rs` (move existing `modules/bluetooth.rs` content unchanged, re-export `view`)
- Create: `crates/omn-bar/src/modules/bluetooth/service/mod.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/service/model.rs`
- Delete: `crates/omn-bar/src/modules/bluetooth.rs`
- Test: inline `#[cfg(test)] mod tests` in `service/model.rs`

**Interfaces:**
- Produces:
  ```rust
  pub type AdapterId = String;
  pub type DeviceId = String;
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub enum DeviceKind { Computer, Phone, Modem, Network, Headset, Speakers, Headphones, Audio, Video, GamingInput, Remote, Keyboard, Mouse, Tablet, Printer, Scanner, Camera, Monitor, Wearable, Toy, Unknown }
  impl DeviceKind { pub fn from_class(class: u32) -> Self; pub fn label(self) -> &'static str; }
  #[derive(Clone, Debug, PartialEq)]
  pub struct Adapter { pub id: AdapterId, pub name: String, pub alias: String, pub address: String, pub powered: bool, pub discovering: bool, pub discoverable: bool, pub pairable: bool }
  #[derive(Clone, Debug, PartialEq)]
  pub struct Device { pub id: DeviceId, pub adapter_id: AdapterId, pub name: Option<String>, pub alias: Option<String>, pub address: String, pub kind: DeviceKind, pub connected: bool, pub paired: bool, pub bonded: bool, pub trusted: bool, pub blocked: bool, pub legacy_pairing: bool, pub rssi: Option<i16>, pub battery: Option<u8>, pub uuids: Vec<String>, pub connecting: bool, pub pairing: bool }
  impl Device { pub fn display_name(&self) -> &str; pub fn is_unnamed_discovered(&self) -> bool; }
  pub fn visible_devices(devices: &[Device], show_unnamed: bool) -> Vec<Device>;
  ```
- `display_name`: non-empty `alias`, else non-empty `name`, else `address`. `is_unnamed_discovered`: not paired/bonded/trusted/connected and neither `name` nor `alias` is non-empty. `visible_devices` filters unnamed when `show_unnamed` is false and sorts by `(!paired, !connected, display_name.to_lowercase(), address)`.
- `modules/bluetooth/mod.rs` re-exports the existing icon via `pub use icon::view;`; `bar/view.rs` path `bluetooth::view` keeps compiling unchanged in this task.

- [ ] **Step 1: Write failing model tests**

In `service/model.rs` test: standard Bluetooth Class-of-Device mapping (`0x240418` minor 6 -> `Headphones`, `0x240404` minor 1 -> `Headset`, `0x240414` minor 5 -> `Speakers`, major audio/video minor 1/2 -> `Headset`, 5 -> `Speakers`, 6 -> `Headphones`, 11/12/13 -> `Video`, other audio/video minor -> `Audio`, unknown major -> `Unknown`), display-name fallback alias/name/address, unnamed predicate, `visible_devices` hides unnamed by default, shows them with toggle, and orders paired → connected → name → address.

- [ ] **Step 2: Run failing test**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::service::model::tests`
Expected: FAIL because the module/API does not exist.

- [ ] **Step 3: Move icon and implement model**

Move `modules/bluetooth.rs` to `modules/bluetooth/icon.rs` with no drawing changes; add `mod.rs` and `service/mod.rs`; implement `DeviceKind::from_class` using the Bluetooth base/device class bits, `display_name`, `is_unnamed_discovered`, `visible_devices`.

- [ ] **Step 4: Run tests and architecture**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth` and `nix develop -c cargo test -p omn-bar --test architecture`
Expected: PASS; existing icon/bar tests still compile.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add crates/omn-bar/src/modules/bluetooth
git commit -m "refactor(bluetooth): split the bar icon and add the pure model"
```

### Task 2: BlueZ backend, signals and fake backend

**Files:**
- Create: `crates/omn-bar/src/modules/bluetooth/service/backend.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/service/bluez.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/service/signals.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/service/fake.rs`
- Test: inline tests in `bluez.rs`/`signals.rs`/`fake.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub enum AdapterProperty { Powered, Discoverable, Pairable }
  #[derive(Clone, Copy, Debug, PartialEq, Eq)]
  pub enum DeviceCall { Connect, Disconnect, Pair, CancelPairing }
  #[derive(Clone, Debug, PartialEq)]
  pub enum BackendEvent {
      Adapter(Adapter), AdapterRemoved(AdapterId),
      Device(Device), DeviceRemoved(DeviceId),
      Battery { device: DeviceId, percentage: Option<u8> },
      Error(String),
  }
  #[derive(Clone, Debug, Default, PartialEq)]
  pub struct Snapshot { pub adapters: Vec<Adapter>, pub devices: Vec<Device> }
  pub trait Backend: Send + 'static {
      fn snapshot(&mut self) -> Result<Snapshot, ActionError>;
      fn subscribe(&mut self, events: Sender<BackendEvent>) -> Result<(), ActionError>;
      fn set_adapter_property(&mut self, adapter: &AdapterId, property: AdapterProperty, value: bool) -> Result<(), ActionError>;
      fn start_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError>;
      fn stop_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError>;
      fn device_call(&mut self, device: &DeviceId, call: DeviceCall) -> Result<(), ActionError>;
      fn set_trusted(&mut self, device: &DeviceId, trusted: bool) -> Result<(), ActionError>;
      fn remove_device(&mut self, adapter: &AdapterId, device: &DeviceId) -> Result<(), ActionError>;
  }
  pub struct FakeBackend { /* scripted snapshot, events and action results; test setters */ }
  ```
- `ActionError` is a plain displayable error string wrapper in `model.rs`.
- BlueZ paths/interfaces: system bus `org.bluez`, `/` `ObjectManager.GetManagedObjects`, `org.bluez.Adapter1`/`Device1`/`Battery1`; adapter methods/properties as in the spec; device `Connect`/`Disconnect`/`Pair`/`CancelPairing`; `Properties.Set` for `Trusted`; `Adapter1.RemoveDevice`.
- Signal parser merges `PropertiesChanged` onto cached object properties and parses `InterfacesAdded`/`InterfacesRemoved`; malformed records produce `BackendEvent::Error` and skip the object.

- [ ] **Step 1: Write failing parser/fake tests**

Test pure property-map decoding from synthetic zbus/`OwnedValue` maps or JSON fixtures: adapter flags, device fields, battery `Percentage`, `InterfacesAdded` device, `PropertiesChanged` partial update preserving untouched fields, `InterfacesRemoved` adapter/device, malformed map skipped with error. Test `FakeBackend` scripted snapshot/event/action failure.

- [ ] **Step 2: Run failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::service::bluez` and `...::service::signals` and `...::service::fake`
Expected: FAIL because the backend API does not exist.

- [ ] **Step 3: Implement backend and BlueZ**

Use `zbus::blocking::Connection::system()`, owned proxies, `MatchRule` + `MessageIterator` like `network/provider.rs`, one signal thread sending `BackendEvent`; keep parsing functions pure for tests. Do not add a new crate.

- [ ] **Step 4: Run tests and architecture**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::service` and `... --test architecture`
Expected: PASS; `service/` contains no `rune` imports.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add crates/omn-bar/src/modules/bluetooth/service
git commit -m "feat(bluetooth): add the BlueZ backend and signal parsing"
```

### Task 3: BlueZ Agent1 and pairing prompt protocol

**Files:**
- Modify: root `Cargo.toml` (`async-channel = "2"` in `[workspace.dependencies]`) and `crates/omn-bar/Cargo.toml` (`async-channel.workspace = true`)
- Create: `crates/omn-bar/src/modules/bluetooth/service/agent.rs`
- Modify: `crates/omn-bar/src/modules/bluetooth/service/backend.rs` (agent registration methods) and `fake.rs`
- Test: inline tests in `agent.rs`

**Interfaces:**
- Produces:
  ```rust
  #[derive(Clone, Debug, PartialEq)]
  pub struct AgentPrompt { pub id: u64, pub device: DeviceId, pub kind: AgentPromptKind }
  #[derive(Clone, Debug, PartialEq)]
  pub enum AgentPromptKind {
      RequestPinCode, DisplayPinCode(String), RequestPasskey,
      DisplayPasskey { passkey: u32, entered: u16 },
      ConfirmPasskey(u32), AuthorizePairing,
      AuthorizeService { uuid: String, name: String },
  }
  #[derive(Clone, Debug, PartialEq)]
  pub enum PromptAnswer { Pin(String), Passkey(u32), Accept, Reject, Acknowledge }
  pub struct AgentClient { /* cloneable sender for prompts + answer channel */ }
  pub fn agent_channels() -> (AgentClient, AgentHost);
  ```
- `AgentHost` drives the `org.bluez.Agent1` object via `#[zbus::interface(name = "org.bluez.Agent1")]` async methods; requests send `AgentPrompt` to the provider and await a `PromptAnswer` on the matching reply; display methods push the prompt and return immediately; `Cancel`/`Release` cancel pending waits and clear prompts. Reject/cancel returns BlueZ cancel/reject D-Bus error.
- `AgentManager1`: `RegisterAgent(path, "KeyboardDisplay")`, `RequestDefaultAgent(path)`, `UnregisterAgent(path)` on `/org/bluez`; a dedicated agent connection/path avoids blocking the main bus connection.
- Extend `Backend` with `register_agent(&mut self, agent: AgentHost) -> Result<(), ActionError>` and `unregister_agent(&mut self) -> Result<(), ActionError>`; `FakeBackend` records the calls.

- [ ] **Step 1: Write failing agent tests**

Test prompt routing: request PIN returns the answered PIN; reject returns error; passkey input returns numeric value; confirmation accept/reject; service authorization carries UUID/name; display passkey updates `entered` and returns immediately; cancel/release clears pending. Use async test helpers with bounded timeouts (no real bus).

- [ ] **Step 2: Run failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::service::agent`
Expected: FAIL because agent API does not exist.

- [ ] **Step 3: Implement agent and registration**

Implement `Agent1`/`AgentManager1` with zbus and `async-channel`; keep all waiting off the UI thread; return `org.bluez.Error.Canceled`/`Rejected` appropriately.

- [ ] **Step 4: Run tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::service`
Expected: PASS; no test hangs or touches the system bus.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add Cargo.toml Cargo.lock crates/omn-bar/Cargo.toml crates/omn-bar/src/modules/bluetooth/service
git commit -m "feat(bluetooth): register a BlueZ pairing agent"
```

### Task 4: Panel state, service state, provider thread and panel data

**Files:**
- Create: `crates/omn-bar/src/modules/bluetooth/panel.rs` (state/lifecycle/placement/apply/outside handling; drawing arrives in Task 5)
- Create: `crates/omn-bar/src/modules/bluetooth/service/state.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/service/commands.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/provider.rs`
- Modify: `crates/omn-bar/src/modules/bluetooth/mod.rs`, `service/mod.rs`
- Test: inline tests in `panel.rs`, `state.rs` and `provider.rs`

**Interfaces:**
- Produces:
  ```rust
  pub const PANEL_W: f32 = 270.0;
  pub const MIN_H: f32 = 220.0;
  pub const MAX_H: f32 = 460.0;
  pub const PANEL_GAP: f32 = 6.0;
  pub struct State {
      pub data: PanelData, pub palette: palette::Palette, pub borders: settings::Borders,
      pub commands: provider::Commands, pub open: bool, pub handle: Option<OverlayHandle<State>>,
      pub trigger: [f32; 4], pub pass_through: Vec<[f32; 4]>, pub origin: (f32, f32),
      pub card: [f32; 4], pub max_height: f32, pub selected: Option<DeviceId>,
      pub menu: Option<DeviceId>, pub dialog: Dialog, pub show_unnamed: bool,
  }
  impl State {
      pub fn for_display(palette: palette::Palette, borders: settings::Borders, commands: provider::Commands) -> Self;
      pub fn set_handle(&mut self, handle: OverlayHandle<Self>);
      pub fn apply(&mut self, next: PanelData) -> bool;
      pub fn toggle(&mut self, display_width: f32) -> bool;
      pub fn card_layout(&mut self, rect: [f32; 4]);
  }
  pub fn placement(trigger: [f32; 4], display_width: f32) -> OverlayPlacement;
  pub fn outside_press(state: &mut State, button: PointerButton, tx: &mut Tx);
  pub fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool;
  ```
  `Dialog` starts minimal (`None` in Task 4; Task 6/7 add variants). `toggle`/`shut`/`card_layout`/`panel_hole` follow `network::panel`. `placement` uses the Wi‑Fi formula (`x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP)`, `y = trigger[1] + trigger[3] + PANEL_GAP`).
- `PanelData`, `Command`, `Commands`, `channel()`, `Handle`, `spawn(panels: Vec<OverlayHandle<panel::State>>, backend: Box<dyn Backend>, commands: Commands, rx: Receiver<Command>) -> Handle` as specified in the design; `provider.rs` may reference `panel::State` (outside `service/`). Panel `apply` returns whether visible data changed (provider uses `update_if`).
- `ServiceState` owns adapters/devices/selected adapter/pending flags/error/prompt; `apply_event` updates model and clears `connecting`/`pairing` on success/error; `snapshot` filters devices to selected adapter and returns `PanelData`; operations set `connecting`/`pairing` before dispatch.
- Provider runs blocking backend actions on worker threads, merges `BackendEvent`, `Command`, `AgentPrompt`/reply and action results through one channel; publishes snapshots with `panel.update_if(|s, _| s.apply(next))` only when changed; registers the agent on start and stops/unregisters on `Handle::stop`.

- [ ] **Step 1: Write failing state/provider tests**

Test panel placement/layout/outside hole; state ordering/filtering/selected adapter, toggles updating flags, connect sets `connecting` and clears on `BackendEvent::Device(connected=true)` or error, pair prompt answer roundtrip, duplicate/late result ignored, adapter switch drops old selected devices from visible data, backend unavailable sets `available=false`/error, provider publishes only changed snapshots.

- [ ] **Step 2: Run failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::service::state` and `nix develop -c cargo test -p omn-bar modules::bluetooth::provider`
Expected: FAIL because API does not exist.

- [ ] **Step 3: Implement panel state, service state and provider**

Follow `network::panel` and `network/provider` channel/thread patterns; never block the provider loop on `Pair`/`Connect` calls (spawn short worker threads or equivalent and deliver results back). No polling: block on the merged receiver/inbox.

- [ ] **Step 4: Run tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth`
Expected: PASS.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add crates/omn-bar/src/modules/bluetooth
git commit -m "feat(bluetooth): add the panel state and provider feed"
```

### Task 5: Overlay, view, Rune icons and bar icon wiring

**Files:**
- Modify: `crates/omn-bar/src/modules/bluetooth/panel.rs` (wire view/card layout if needed)
- Create: `crates/omn-bar/src/modules/bluetooth/icons.rs` (all built-in icons via Rune `Shape`/`canvas`; no SVG/`stroke_svg`)
- Create: `crates/omn-bar/src/modules/bluetooth/view/mod.rs`, `view/devices.rs` (header minimal + list)
- Modify: `crates/omn-bar/src/modules/bluetooth/mod.rs`
- Modify: `crates/omn-bar/src/runtime/overlays.rs` (add `bluetooth(...)`; add panels to `BarGroup`)
- Modify: `crates/omn-bar/src/runtime/mod.rs`, `runtime/providers.rs`, `runtime/config_watch.rs`
- Modify: `crates/omn-bar/src/bar/mod.rs`, `bar/view.rs`, `bar/tests.rs`
- Test: inline `icons.rs`, `panel.rs`, `bar/tests.rs`

**Interfaces:**
- `runtime::overlays::bluetooth` creates one overlay per display (`name: "omn-bar-bluetooth"`, top edge, `OverlayInput::All`, `KeyPolicy::OnDemand`, `FitHeight`, `WaylandLayer::Overlay`, `ExclusiveZone::Ignore`, outside id `omn-bar-bluetooth-{name}`, `bluetooth::panel::view`, `panel::outside_press`, `panel::on_key`).
- `bluetooth::panel::view(state, cx) -> El` (via `view::view`) renders the glass card; Task 5 shows title, adapter name, read-only statuses, device list with icons/name/status/battery, unnamed toggle, and empty/unavailable states.
- Bar: add `bluetooth_rect`, `bluetooth_panel`, `Popup::Bluetooth`, `toggle_bluetooth`, `close_bluetooth`, `Setup`/init fields; make `bluetooth::view(colors)` a `.hit().cursor(Pointer).hover(t.hover).role("button").label(BarBluetoothAccessible).key("bluetooth-icon").on_layout(...).on_press(toggle_bluetooth)`; do NOT modify `bluetooth_button`/`BLUETOOTH_COMMAND` or its test. Include Bluetooth in `close_others` and `pass_through` rects.
- `icons.rs` draws Bluetooth/device-kind/battery/close/chevron glyphs with Rune `Shape` lines/polylines/arcs/strokes; no SVG paths or `stroke_svg`; tests assert shapes non-empty and fit slots.

- [ ] **Step 1: Write failing icons/panel/bar tests**

Test icons non-empty and centred in slots; panel renderer shows visible devices, paired first, unnamed hidden/shown, battery shown, empty/unavailable states; `bar/view` exposes `bluetooth-icon` as a button with its accessible label and on-press wiring; `Popup` exclusivity includes Bluetooth with the existing three popups; temporary `bluetooth` button test remains unchanged.

- [ ] **Step 2: Run failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth` and `nix develop -c cargo test -p omn-bar bar::tests`
Expected: FAIL because view/icons/overlay/bar wiring does not exist.

- [ ] **Step 3: Implement view, icons, overlay and wiring**

Mirror `network::panel` lifecycle/view conventions; add Bluetooth panels to `BarGroup::new`, `close_panels`, language/appearance loops and `config_watch`; start provider in `providers::start` with `bluetooth_panels`; add `Handle` stop in `providers::stop`. Do not change existing panel geometry/snapshots.

- [ ] **Step 4: Run tests and architecture**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth`, `... bar::tests`, `... --test architecture`
Expected: PASS; no new architecture exceptions; existing snapshot tests unchanged.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add crates/omn-bar/src/modules/bluetooth crates/omn-bar/src/runtime crates/omn-bar/src/bar
git commit -m "feat(bar): open the Bluetooth overlay from the Bluetooth icon"
```

### Task 6: Header controls, adapter selection and device actions

**Files:**
- Create: `crates/omn-bar/src/modules/bluetooth/view/header.rs`, `view/menu.rs`, `view/dialogs.rs` (info/remove first)
- Modify: `view/mod.rs`, `panel.rs`, `provider.rs`, `service/state.rs`
- Modify: `crates/omn-bar/src/i18n.rs`, `assets/lang/en.jsonc`, `assets/lang/es.jsonc`
- Test: inline `panel.rs`, `view/*`, `provider.rs` tests

**Interfaces:**
- Header: adapter combobox/popover lists adapters from `PanelData`; four pills reflect selected adapter flags; click/`Space`/`Enter` sends `Command::SetPowered/SetDiscoverable/SetPairable/SetScanning`; pills are disabled when powered is off except Powered. `Scanning` reflects `discovering`.
- Device menu: `panel::menu` state (`Option<DeviceId>`), right-click row (`on_secondary_press`) or `Enter` on selected row opens an anchored popover; items Connect/Disconnect, Pair, Trust/Untrust, Info, Remove; letter keys `c/p/t/i/d` act on selected device unless a dialog text field owns input. Pair disabled when already paired; Connect shows `connecting…`; Trust toggle; Remove opens confirm dialog; Info opens info dialog with cached fields/UUIDs; pressing again/outside closes menu.
- `Command` handlers in provider set pending/error, send backend calls, and clear state on property update or action result; errors appear in `PanelData.error` and are dismissible.
- Add catalog `Msg` variants for all new visible strings (English + Spanish); title `Bluetooth`, pills `Powered`, `Scanning`, `Discoverable`, `Pairable`, menu labels, errors, dialog titles/labels.

- [ ] **Step 1: Write failing header/action tests**

Test pill press sends commands and off-adapter disables non-powered pills; adapter selector switches devices; menu labels toggle Connect/Disconnect and Trust/Untrust; `c/p/t/i/d`, right click and Enter route actions; Connect shows connecting then clears on signal; Trust sends correct command; Remove confirm calls backend only on confirm; Info shows fields; backend error appears in banner and clears on dismiss/next success.

- [ ] **Step 2: Run failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth`
Expected: FAIL because header/menu/action wiring does not exist.

- [ ] **Step 3: Implement header, menu, dialogs and i18n**

Reuse `ui::panel`/theme helpers and Rune-drawn chevrons/close/status glyphs; add i18n keys in both catalogs and `Msg::ALL` test coverage. Do not touch the temporary `bluetooth` button.

- [ ] **Step 4: Run tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth` and `... bar::tests`
Expected: PASS.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add crates/omn-bar/src/modules/bluetooth crates/omn-bar/src/i18n.rs crates/omn-bar/assets/lang
git commit -m "feat(bluetooth): add adapter controls and device actions"
```

### Task 7: Pairing dialogs, full keyboard/mouse, previews, snapshots and docs

**Files:**
- Modify: `crates/omn-bar/src/modules/bluetooth/view/dialogs.rs`, `panel.rs`, `view/mod.rs`, `provider.rs`
- Create: `crates/omn-bar/src/modules/bluetooth/previews.rs`
- Modify: `crates/omn-bar/src/bar/previews.rs`, `crates/omn-bar/src/runtime/headless.rs` or existing preview registration points
- Modify: `scripts/verify-snapshots.sh`, `crates/omn-bar/snapshots/SHA256SUMS`, add Bluetooth panel snapshot(s)
- Modify: `README.md`, `docs/architecture.md`, `AGENTS.md` (layout/docs)
- Test: inline `panel.rs` tests and snapshot verification

**Interfaces:**
- Pair menu action sends `Command::Pair`; panel shows modal from `PanelData.prompt`: PIN input (masked/text), PIN display, passkey input (digits 0..=999999), passkey display with `entered`, passkey confirm, pairing confirm, service authorization, and `Cancel`/`Release` clearing prompts; answer sends `Command::AnswerPrompt`; `Esc` rejects/cancels prompt first; focus returns to panel.
- Full keyboard/mouse: `Tab`/`Shift+Tab` focus cycle, arrows/Home/End/PgUp/PgDn list navigation, `Enter`/Space activation, right click menu, wheel scroll, outside click closes; accessible roles/labels for all controls; no key path through a text field acts as a shortcut.
- Preview scenes for Bluetooth panel main/header/menu/dialog states; snapshot command(s) in `verify-snapshots.sh`; README documents panel, shortcuts, BlueZ/agent behavior, and temporary button unchanged. Update `AGENTS.md`/architecture layout for new module.

- [ ] **Step 1: Write failing pairing/keyboard/preview tests**

Test PIN/passkey/confirm/service prompt dialogs render and send exact `PromptAnswer`; Esc rejects then closes; text input accepts digits/letters as specified; keyboard navigation/menu shortcuts and right-click/outside paths; preview scene registration and rendered keys; snapshot script includes new capture.

- [ ] **Step 2: Run failing tests**

Run: `nix develop -c cargo test -p omn-bar modules::bluetooth::panel` and `... bar::tests`
Expected: FAIL because dialogs/previews do not exist.

- [ ] **Step 3: Implement pairing dialogs, previews and docs**

Use `TextEdit`/`text_input` as in `omn-settings-app`, Rune-drawn close/chevron/status icons; add previews/snapshots and README/architecture updates. Keep all existing snapshots unchanged except new Bluetooth captures; verify with `UPDATE=1 scripts/verify-snapshots.sh` and hash diff.

- [ ] **Step 4: Run focused and full tests**

Run:
```sh
nix develop -c cargo test -p omn-bar modules::bluetooth
nix develop -c cargo test -p omn-bar bar::tests
nix develop -c cargo test --workspace
sha256sum -c --quiet crates/omn-bar/snapshots/SHA256SUMS
```
Expected: all pass; no new architecture exceptions; existing hashes unchanged.

- [ ] **Step 5: Commit (only if asked)**

```bash
git add crates/omn-bar/src/modules/bluetooth crates/omn-bar/src/bar crates/omn-bar/src/runtime crates/omn-bar/src/i18n.rs crates/omn-bar/assets/lang crates/omn-bar/snapshots scripts/verify-snapshots.sh README.md docs/architecture.md AGENTS.md
git commit -m "feat(bluetooth): finish pairing dialogs, previews and docs"
```
