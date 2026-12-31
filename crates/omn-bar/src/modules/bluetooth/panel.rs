//! The Bluetooth panel state, lifecycle and placement.
//!
//! The provider owns the data; this module owns the UI-only state that survives
//! an update: the selected/menu device, the unnamed-devices toggle, the local
//! dialog state and the last measured card rect.

use std::collections::BTreeMap;

use crate::i18n::Msg;
use crate::modules::bluetooth::provider::{self, PanelData};
use crate::modules::bluetooth::service::agent::{AgentPromptKind, PromptAnswer};
use crate::modules::bluetooth::service::model::{Adapter, Device, DeviceId, visible_devices};
use crate::theme::palette;
use crate::theme::settings;
use rune::{
    Cx, El, Key, KeyEvent, OutsideArea, OverlayHandle, OverlayPlacement, PointerButton, TextEdit,
    Tx,
};

/// The card's width, its height bounds and the gap under the bar module.
pub const PANEL_W: f32 = 270.0;
pub const MIN_H: f32 = 220.0;
pub const MAX_H: f32 = 460.0;
pub const PANEL_GAP: f32 = 6.0;

/// The prompt kind the panel is currently showing, reduced to an equality-friendly tag.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    RequestPinCode,
    DisplayPinCode,
    RequestPasskey,
    DisplayPasskey,
    ConfirmPasskey,
    AuthorizePairing,
    AuthorizeService,
}

impl PromptKind {
    /// Maps an agent prompt kind to the panel's dialog tag.
    pub fn of(kind: &AgentPromptKind) -> Self {
        match kind {
            AgentPromptKind::RequestPinCode => PromptKind::RequestPinCode,
            AgentPromptKind::DisplayPinCode(_) => PromptKind::DisplayPinCode,
            AgentPromptKind::RequestPasskey => PromptKind::RequestPasskey,
            AgentPromptKind::DisplayPasskey { .. } => PromptKind::DisplayPasskey,
            AgentPromptKind::ConfirmPasskey(_) => PromptKind::ConfirmPasskey,
            AgentPromptKind::AuthorizePairing => PromptKind::AuthorizePairing,
            AgentPromptKind::AuthorizeService { .. } => PromptKind::AuthorizeService,
        }
    }

    /// Whether BlueZ only displays a code/count and expects an acknowledgement.
    pub fn is_display(self) -> bool {
        matches!(self, PromptKind::DisplayPinCode | PromptKind::DisplayPasskey)
    }
}

/// A modal dialog inside the panel: the local info/remove dialogs and the agent
/// pairing prompt while one is pending in [`PanelData::prompt`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Dialog {
    #[default]
    None,
    Info(DeviceId),
    Remove(DeviceId),
    Prompt(PromptKind),
    Transfer(u64),
}

impl Dialog {
    /// The device this dialog is about, when one is open.
    pub fn device(&self) -> Option<&DeviceId> {
        match self {
            Dialog::None | Dialog::Prompt(_) | Dialog::Transfer(_) => None,
            Dialog::Info(id) | Dialog::Remove(id) => Some(id),
        }
    }
}

/// The dialog currently taking input: the agent prompt wins while one is pending.
pub fn active_dialog(state: &State) -> Dialog {
    if let Some(prompt) = &state.data.prompt {
        return Dialog::Prompt(PromptKind::of(&prompt.kind));
    }
    if let Some(transfer) = &state.data.transfer_prompt {
        return Dialog::Transfer(transfer.id);
    }
    state.dialog.clone()
}

fn visible_id(devices: &[Device], show_unnamed: bool, id: &str) -> bool {
    devices
        .iter()
        .any(|device| device.id == id && (show_unnamed || !device.is_unnamed_discovered()))
}

/// One row of the device context menu, in display order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    Connect,
    Pair,
    Trust,
    Info,
    Remove,
}

impl MenuItem {
    pub const ALL: [MenuItem; 5] = [
        MenuItem::Connect,
        MenuItem::Pair,
        MenuItem::Trust,
        MenuItem::Info,
        MenuItem::Remove,
    ];

    /// The visible label, following the device's current connected/trusted state.
    pub fn label(self, device: &Device) -> Msg {
        match self {
            MenuItem::Connect if device.connected => Msg::BluetoothDisconnect,
            MenuItem::Connect => Msg::BluetoothConnect,
            MenuItem::Pair => Msg::BluetoothPair,
            MenuItem::Trust if device.trusted => Msg::BluetoothUntrust,
            MenuItem::Trust => Msg::BluetoothTrust,
            MenuItem::Info => Msg::BluetoothInfo,
            MenuItem::Remove => Msg::BluetoothRemove,
        }
    }

    /// Whether the action is available for this device.
    pub fn enabled(self, device: &Device) -> bool {
        match self {
            MenuItem::Connect => device.connected || !device.connecting,
            MenuItem::Pair => !device.paired && !device.pairing,
            MenuItem::Trust | MenuItem::Info | MenuItem::Remove => true,
        }
    }

    /// The element key the menu renders this item under.
    pub fn key(self) -> &'static str {
        match self {
            MenuItem::Connect => "bluetooth-menu-connect",
            MenuItem::Pair => "bluetooth-menu-pair",
            MenuItem::Trust => "bluetooth-menu-trust",
            MenuItem::Info => "bluetooth-menu-info",
            MenuItem::Remove => "bluetooth-menu-remove",
        }
    }
}

/// The panel's own state, one per display.
pub struct State {
    pub data: PanelData,
    pub palette: palette::Palette,
    /// The shared popup border weight, set by the control card's switch.
    pub borders: settings::Borders,
    pub commands: provider::Commands,
    pub open: bool,
    pub handle: Option<OverlayHandle<State>>,
    pub trigger: [f32; 4],
    /// Bar rects that must keep receiving clicks while the card is open, such as
    /// the other popup's icon; the bar decides what each one does.
    pub pass_through: Vec<[f32; 4]>,
    pub origin: (f32, f32),
    /// The last card rect the layout reported, so reopening starts with the right hole.
    pub card: [f32; 4],
    /// The tallest card this display allows; a remembered rect is clamped to it on open.
    pub max_height: f32,
    pub selected: Option<DeviceId>,
    pub menu: Option<DeviceId>,
    /// Which menu row the keyboard points at; follows focus and arrow keys.
    pub menu_highlight: usize,
    pub dialog: Dialog,
    pub adapter_open: bool,
    pub show_unnamed: bool,
    /// Draft text for a `RequestPinCode` pairing prompt.
    pub pin: TextEdit,
    /// Draft digits for a `RequestPasskey` pairing prompt.
    pub passkey: TextEdit,
    /// Last laid-out rect per visible device row, used to size the anchored menu expansion.
    pub device_rects: BTreeMap<DeviceId, [f32; 4]>,
    /// Last laid-out root-relative bottom of the device list / unnamed toggle, used as the
    /// card's unclamped content bottom (the overlay's min height clamps the card rect itself).
    pub list_bottom: f32,
    pub toggle_bottom: f32,
    /// The spacer height applied for the open menu in the last layout (zero when closed).
    pub menu_space: f32,
    /// The laid-out height of the open menu; zero until its first report, when the
    /// estimated `menu::MENU_H` stands in.
    pub menu_height: f32,
    /// This display's logical width, used when an incoming transfer opens the panel.
    pub display_width: f32,
}

impl State {
    /// A closed panel for one display; the overlay handle arrives when it is created.
    pub fn for_display(
        palette: palette::Palette,
        borders: settings::Borders,
        commands: provider::Commands,
    ) -> Self {
        State {
            data: PanelData::default(),
            palette,
            borders,
            commands,
            open: false,
            handle: None,
            trigger: [0.0; 4],
            pass_through: Vec::new(),
            origin: (0.0, 0.0),
            card: [0.0, 0.0, PANEL_W, MAX_H],
            max_height: MAX_H,
            selected: None,
            menu: None,
            menu_highlight: 0,
            dialog: Dialog::None,
            adapter_open: false,
            show_unnamed: false,
            pin: TextEdit::new(""),
            passkey: TextEdit::new(""),
            device_rects: BTreeMap::new(),
            list_bottom: 0.0,
            toggle_bottom: 0.0,
            menu_space: 0.0,
            menu_height: 0.0,
            display_width: 1280.0,
        }
    }

    /// Installs the overlay handle once `App::overlay` has created it.
    pub fn set_handle(&mut self, handle: OverlayHandle<Self>) {
        self.handle = Some(handle);
    }

    /// Replaces the provider data and reports whether visible data changed.
    pub fn apply(&mut self, next: PanelData) -> bool {
        if self.data == next {
            return false;
        }
        let show_unnamed = self.show_unnamed;
        let visible = |id: &str| visible_id(&next.devices, show_unnamed, id);
        if let Some(selected) = &self.selected
            && !visible(selected)
        {
            self.selected = None;
        }
        if let Some(menu) = &self.menu
            && !visible(menu)
        {
            self.menu = None;
        }
        if let Some(dialog_id) = self.dialog.device().cloned()
            && !visible(&dialog_id)
        {
            self.dialog = Dialog::None;
        }
        if self.adapter_open && next.adapters.is_empty() {
            self.adapter_open = false;
        }
        let prompt_changed = match (&self.data.prompt, &next.prompt) {
            (Some(old), Some(new)) => {
                old.id != new.id || PromptKind::of(&old.kind) != PromptKind::of(&new.kind)
            }
            (None, None) => false,
            _ => true,
        };
        let new_transfer = next.transfer_prompt.is_some() && self.data.transfer_prompt.is_none();
        self.data = next;
        if prompt_changed {
            self.pin.clear();
            self.passkey.clear();
        }
        if new_transfer && !self.open && self.handle.is_some() {
            self.open_panel(self.display_width);
        }
        if let Some(menu_id) = self.menu.clone()
            && let Some(target) = self
                .data
                .devices
                .iter()
                .find(|device| device.id == menu_id)
                .cloned()
        {
            self.menu_highlight = valid_highlight(self.menu_highlight, &target);
        }
        true
    }

    /// Shows or hides unnamed discovered devices, clearing any selection, menu or
    /// dialog whose target becomes hidden.
    pub fn set_show_unnamed(&mut self, show: bool) {
        if self.show_unnamed == show {
            return;
        }
        self.show_unnamed = show;
        let devices = &self.data.devices;
        let visible = |id: &str| visible_id(devices, show, id);
        if let Some(selected) = &self.selected
            && !visible(selected)
        {
            self.selected = None;
        }
        if let Some(menu) = &self.menu
            && !visible(menu)
        {
            self.menu = None;
        }
        if let Some(dialog_id) = self.dialog.device().cloned()
            && !visible(&dialog_id)
        {
            self.dialog = Dialog::None;
        }
    }

    /// Opens under the trigger, or closes if already open; returns whether it is now open.
    pub fn toggle(&mut self, display_width: f32) -> bool {
        if self.open {
            shut(self);
            return false;
        }
        self.open_panel(display_width);
        true
    }

    fn open_panel(&mut self, display_width: f32) {
        self.display_width = display_width;
        self.open = true;
        self.selected = None;
        self.menu = None;
        self.menu_highlight = 0;
        self.menu_space = 0.0;
        self.dialog = Dialog::None;
        self.adapter_open = false;
        self.show_unnamed = false;
        self.pin.clear();
        self.passkey.clear();
        // A card remembered from another layout must not poke past what this display allows.
        self.card[3] = self.card[3].clamp(MIN_H, self.max_height.max(MIN_H));
        let placed = placement(self.trigger, display_width);
        if let OverlayPlacement::Rect { x, y, .. } = placed {
            self.origin = (x, y);
        }
        if let Some(handle) = &self.handle {
            handle.set_placement(Some(placed));
            handle.show();
            handle.request_keys();
            // The first frame may report a taller card; start from the last measured one so a
            // reopen does not leave the lower half under the outside catcher. On the very first
            // open this starts at the maximum, which over-covers: a too-large hole only lets a
            // click through, while a too-small one closes the panel.
            handle.set_outside(Some(self.panel_hole()));
        }
    }

    /// Keeps the outside catcher's card hole in step with the laid-out card, and records the
    /// closed card rect even while hidden so the first open starts with its measured hole.
    pub fn card_layout(&mut self, rect: [f32; 4]) {
        self.card = rect;
        if self.menu.is_none() {
            self.menu_space = 0.0;
        }
        if !self.open {
            return;
        }
        if let Some(handle) = &self.handle {
            handle.set_outside(Some(self.panel_hole()));
        }
    }

    /// Records one visible row's layout rect for the menu's expansion calculation.
    pub fn record_device_rect(&mut self, id: DeviceId, rect: [f32; 4]) {
        self.device_rects.insert(id, rect);
    }

    /// Records the list's root-relative bottom, free of the overlay's minimum card height.
    pub fn record_list_bottom(&mut self, bottom: f32) {
        self.list_bottom = bottom;
    }

    /// Records the unnamed toggle's root-relative bottom.
    pub fn record_toggle_bottom(&mut self, bottom: f32) {
        self.toggle_bottom = bottom;
    }

    /// Records the spacer height rendered for the open menu.
    pub fn record_menu_space(&mut self, height: f32) {
        self.menu_space = height;
    }

    /// Records the open menu's real laid-out height so the card expands to fit it exactly.
    pub fn record_menu_height(&mut self, height: f32) {
        if (self.menu_height - height).abs() > 0.05 {
            self.menu_height = height;
        }
    }

    /// The click-through holes: the bar module, any rects the card must not swallow, and the
    /// card as it was last laid out.
    fn panel_hole(&self) -> OutsideArea {
        let mut pass_through = Vec::with_capacity(self.pass_through.len() + 1);
        pass_through.push(self.trigger);
        pass_through.extend_from_slice(&self.pass_through);
        crate::ui::panel::outside_area(self.origin, self.card, &pass_through)
    }
}

/// Where the card opens: against the display's right edge, six points in.
pub fn placement(trigger: [f32; 4], display_width: f32) -> OverlayPlacement {
    let x = (display_width - PANEL_W - PANEL_GAP).max(PANEL_GAP);
    let y = trigger[1] + trigger[3] + PANEL_GAP;
    OverlayPlacement::Rect {
        x,
        y,
        width: PANEL_W,
        height: MIN_H,
    }
}

/// The shared close path; `false` means there was no overlay to hide.
fn shut(state: &mut State) -> bool {
    if !state.open {
        return true;
    }
    state.open = false;
    state.selected = None;
    state.menu = None;
    state.menu_highlight = 0;
    state.dialog = Dialog::None;
    state.adapter_open = false;
    state.show_unnamed = false;
    state.pin.clear();
    state.passkey.clear();
    match &state.handle {
        Some(handle) => {
            handle.release_keys();
            handle.set_outside(None);
            handle.hide();
            true
        }
        None => false,
    }
}

/// A press outside the card and the trigger dismisses the panel.
pub fn outside_press(state: &mut State, button: PointerButton, tx: &mut Tx) {
    if button == PointerButton::Primary {
        close(state, tx);
    }
}

/// Closes once, or the preview window when there is no overlay.
pub fn close(state: &mut State, tx: &mut Tx) {
    if !shut(state) {
        tx.close_window();
    }
}

/// Renders the Bluetooth card; the overlay and headless preview share this view.
pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    crate::modules::bluetooth::view::view(state, cx)
}

/// The selected adapter, falling back to the first when the selection is stale.
pub fn selected_adapter(state: &State) -> Option<&Adapter> {
    state
        .data
        .adapters
        .iter()
        .find(|adapter| state.data.selected_adapter.as_deref() == Some(adapter.id.as_str()))
        .or_else(|| state.data.adapters.first())
}

/// One device in the current snapshot.
pub fn device<'a>(state: &'a State, id: &str) -> Option<&'a Device> {
    state.data.devices.iter().find(|device| device.id == id)
}

/// Toggles or sets the unnamed-devices visibility and reconciles hidden targets.
pub fn show_unnamed(state: &mut State, show: bool) {
    state.set_show_unnamed(show);
}

/// Left-click selection; a press on empty chrome leaves the selection alone.
pub fn select_device(state: &mut State, id: &str) {
    if device(state, id).is_some() {
        state.selected = Some(id.to_owned());
        state.menu = None;
        state.adapter_open = false;
    }
}

/// Toggles the selected adapter's power.
pub fn toggle_powered(state: &mut State) {
    if let Some(adapter) = selected_adapter(state) {
        let next = !adapter.powered;
        state.commands.command(provider::Command::SetPowered(next));
    }
}

/// Toggles discovery on the powered selected adapter.
pub fn toggle_scanning(state: &mut State) {
    if let Some(adapter) = selected_adapter(state)
        && adapter.powered
    {
        let next = !adapter.discovering;
        state.commands.command(provider::Command::SetScanning(next));
    }
}

/// Toggles discoverability on the powered selected adapter.
pub fn toggle_discoverable(state: &mut State) {
    if let Some(adapter) = selected_adapter(state)
        && adapter.powered
    {
        let next = !adapter.discoverable;
        state.commands.command(provider::Command::SetDiscoverable(next));
    }
}

/// Toggles pairability on the powered selected adapter.
pub fn toggle_pairable(state: &mut State) {
    if let Some(adapter) = selected_adapter(state)
        && adapter.powered
    {
        let next = !adapter.pairable;
        state.commands.command(provider::Command::SetPairable(next));
    }
}

/// Opens or closes the adapter popover selector.
pub fn toggle_adapter_popover(state: &mut State) {
    state.adapter_open = !state.adapter_open;
    if state.adapter_open {
        state.menu = None;
        state.dialog = Dialog::None;
    }
}

/// Chooses an adapter and closes the selector; the provider filters the device list.
pub fn select_adapter(state: &mut State, id: &str) {
    state.adapter_open = false;
    state.menu = None;
    state.commands
        .command(provider::Command::SelectAdapter(id.to_owned()));
}

/// Opens the device context menu and selects its target.
pub fn open_menu(state: &mut State, id: &str) {
    let Some(target) = device(state, id) else {
        return;
    };
    let first = MenuItem::ALL
        .iter()
        .position(|item| item.enabled(target))
        .unwrap_or(0);
    state.selected = Some(id.to_owned());
    state.menu = Some(id.to_owned());
    state.menu_highlight = first;
    state.menu_space = 0.0;
    state.menu_height = 0.0;
    state.dialog = Dialog::None;
    state.adapter_open = false;
}

/// Right-click / Enter on the row: open it, or close it when it is already open.
pub fn toggle_menu(state: &mut State, id: &str) {
    if state.menu.as_deref() == Some(id) {
        state.menu = None;
        state.menu_space = 0.0;
        state.menu_height = 0.0;
    } else {
        open_menu(state, id);
    }
}

/// Closes the device context menu.
pub fn close_menu(state: &mut State) {
    state.menu = None;
    state.menu_space = 0.0;
    state.menu_height = 0.0;
}

/// Runs one menu action and closes the menu; the dialog actions open their dialog.
pub fn activate_menu(state: &mut State, id: &str, item: MenuItem) {
    state.menu = None;
    state.menu_space = 0.0;
    state.menu_height = 0.0;
    let Some(target) = device(state, id).cloned() else {
        return;
    };
    if !item.enabled(&target) {
        return;
    }
    match item {
        MenuItem::Connect if target.connected => {
            state
                .commands
                .command(provider::Command::Disconnect(id.to_owned()));
        }
        MenuItem::Connect => {
            state
                .commands
                .command(provider::Command::Connect(id.to_owned()));
        }
        MenuItem::Pair => {
            state
                .commands
                .command(provider::Command::Pair(id.to_owned()));
        }
        MenuItem::Trust => {
            state.commands.command(provider::Command::SetTrusted {
                device: id.to_owned(),
                trusted: !target.trusted,
            });
        }
        MenuItem::Info => open_info(state, id),
        MenuItem::Remove => open_remove_confirm(state, id),
    }
}

/// Applies a letter shortcut to the selected device; `false` when the key is not ours.
pub fn run_shortcut(state: &mut State, key: char) -> bool {
    let Some(id) = state.selected.clone() else {
        return false;
    };
    let item = match key.to_ascii_lowercase() {
        'c' => MenuItem::Connect,
        'p' => MenuItem::Pair,
        't' => MenuItem::Trust,
        'i' => MenuItem::Info,
        'd' => MenuItem::Remove,
        _ => return false,
    };
    activate_menu(state, &id, item);
    true
}

/// Opens the device information dialog for `id`.
pub fn open_info(state: &mut State, id: &str) {
    if device(state, id).is_some() {
        state.selected = Some(id.to_owned());
        state.menu = None;
        state.adapter_open = false;
        state.dialog = Dialog::Info(id.to_owned());
    }
}

/// Opens the remove confirmation for `id`; only its confirm button removes the device.
pub fn open_remove_confirm(state: &mut State, id: &str) {
    if device(state, id).is_some() {
        state.selected = Some(id.to_owned());
        state.menu = None;
        state.adapter_open = false;
        state.dialog = Dialog::Remove(id.to_owned());
    }
}

/// Closes any open dialog without side effects.
pub fn close_dialog(state: &mut State) {
    state.dialog = Dialog::None;
}

/// Confirms the open remove dialog and sends the backend removal.
pub fn confirm_remove(state: &mut State) {
    let Dialog::Remove(id) = state.dialog.clone() else {
        return;
    };
    state.dialog = Dialog::None;
    state
        .commands
        .command(provider::Command::RemoveDevice(id));
}

/// Dismisses the error banner locally and tells the provider to clear it.
pub fn dismiss_error(state: &mut State) {
    state.data.error = None;
    state.commands.command(provider::Command::DismissError);
}

/// Sends one answer for the current prompt, then clears it locally so the
/// dialog closes and focus can return to the panel before the provider replies.
pub fn answer_prompt(state: &mut State, answer: PromptAnswer) {
    let Some(prompt) = state.data.prompt.clone() else {
        return;
    };
    state
        .commands
        .command(provider::Command::AnswerPrompt {
            id: prompt.id,
            answer,
        });
    state.data.prompt = None;
    state.pin.clear();
    state.passkey.clear();
}

/// Keeps only ASCII letters/digits in a PIN draft, capped at 16 characters.
pub fn filter_pin(state: &mut State) {
    let clean: String = state
        .pin
        .text
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .take(16)
        .collect();
    if clean != state.pin.text {
        state.pin.replace_text(clean);
    }
}

/// Keeps only ASCII digits in a passkey draft, capped at six digits.
pub fn filter_passkey(state: &mut State) {
    let clean: String = state
        .passkey
        .text
        .chars()
        .filter(|ch| ch.is_ascii_digit())
        .take(6)
        .collect();
    if clean != state.passkey.text {
        state.passkey.replace_text(clean);
    }
}

/// The value a numeric passkey field currently spells, when it is valid.
pub fn passkey_value(state: &State) -> Option<u32> {
    let text = state.passkey.text.trim();
    if text.is_empty() {
        return None;
    }
    text.parse::<u32>().ok().filter(|value| *value <= 999_999)
}

/// Answers a PIN request with the typed PIN; empty PINs send nothing.
pub fn submit_pin(state: &mut State) {
    let Some(prompt) = state.data.prompt.as_ref() else {
        return;
    };
    if !matches!(prompt.kind, AgentPromptKind::RequestPinCode) {
        return;
    }
    let pin = state.pin.text.clone();
    if !pin.is_empty() {
        answer_prompt(state, PromptAnswer::Pin(pin));
    }
}

/// Answers a passkey request with the parsed number in 0..=999999.
pub fn submit_passkey(state: &mut State) {
    let Some(prompt) = state.data.prompt.as_ref() else {
        return;
    };
    if !matches!(prompt.kind, AgentPromptKind::RequestPasskey) {
        return;
    }
    if let Some(value) = passkey_value(state) {
        answer_prompt(state, PromptAnswer::Passkey(value));
    }
}

/// Accepts a confirmation or authorization prompt.
pub fn accept_prompt(state: &mut State) {
    let Some(prompt) = state.data.prompt.as_ref() else {
        return;
    };
    if matches!(
        prompt.kind,
        AgentPromptKind::ConfirmPasskey(_)
            | AgentPromptKind::AuthorizePairing
            | AgentPromptKind::AuthorizeService { .. }
    ) {
        answer_prompt(state, PromptAnswer::Accept);
    }
}

/// Rejects a request, confirmation or authorization prompt; a display prompt
/// is acknowledged instead of rejected.
pub fn reject_prompt(state: &mut State) {
    let Some(prompt) = state.data.prompt.as_ref() else {
        return;
    };
    let answer = if PromptKind::of(&prompt.kind).is_display() {
        PromptAnswer::Acknowledge
    } else {
        PromptAnswer::Reject
    };
    answer_prompt(state, answer);
}

/// Dismisses a display prompt by acknowledging it.
pub fn dismiss_prompt(state: &mut State) {
    let Some(prompt) = state.data.prompt.as_ref() else {
        return;
    };
    if PromptKind::of(&prompt.kind).is_display() {
        answer_prompt(state, PromptAnswer::Acknowledge);
    }
}

/// The device name for an OBEX session address, falling back to the address.
pub fn transfer_sender(state: &State, address: &str) -> String {
    state
        .data
        .devices
        .iter()
        .find(|device| device.address.eq_ignore_ascii_case(address))
        .map(|device| device.display_name().to_owned())
        .unwrap_or_else(|| address.to_owned())
}

/// Human-readable byte size for the transfer prompt/progress rows.
pub fn format_size(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    let value = bytes as f64;
    if value >= GB {
        format!("{:.1} GB", value / GB)
    } else if value >= MB {
        format!("{:.1} MB", value / MB)
    } else if value >= KB {
        format!("{:.1} KB", value / KB)
    } else {
        format!("{bytes} B")
    }
}

fn answer_transfer(state: &mut State, accept: bool) {
    let Some(prompt) = state.data.transfer_prompt.clone() else {
        return;
    };
    state
        .commands
        .command(provider::Command::AnswerTransfer {
            id: prompt.id,
            accept,
        });
    state.data.transfer_prompt = None;
}

/// Accepts the incoming file push.
pub fn accept_transfer(state: &mut State) {
    answer_transfer(state, true);
}

/// Rejects the incoming file push.
pub fn reject_transfer(state: &mut State) {
    answer_transfer(state, false);
}

/// Cancels an active transfer.
pub fn cancel_transfer(state: &mut State, transfer: &str) {
    state
        .commands
        .command(provider::Command::CancelTransfer(transfer.to_owned()));
}

/// Dismisses a finished transfer row.
pub fn dismiss_transfer(state: &mut State, transfer: &str) {
    state
        .commands
        .command(provider::Command::DismissTransfer(transfer.to_owned()));
}

/// The folder to open for a saved transfer: its parent directory.
pub fn location_directory(path: &str) -> Option<&std::path::Path> {
    std::path::Path::new(path).parent()
}

/// Builds the direct opener command: program, its arguments, then the folder last.
pub fn open_command(
    opener: (String, Vec<String>),
    directory: &std::path::Path,
) -> Result<std::process::Command, String> {
    let (program, args) = opener;
    if program.trim().is_empty() {
        return Err("opener program is empty".to_owned());
    }
    let mut command = std::process::Command::new(program);
    command.args(args).arg(directory);
    Ok(command)
}

/// Runs `spawn` with the direct opener command, naming the folder and OS error on failure.
pub fn launch_open<F>(
    opener: (String, Vec<String>),
    directory: &std::path::Path,
    spawn: F,
) -> Result<(), String>
where
    F: FnOnce(std::process::Command) -> std::io::Result<()>,
{
    let command = open_command(opener, directory)?;
    spawn(command).map_err(|err| format!("{}: {err}", directory.display()))
}

/// Opens the saved file's folder with the configured opener.
pub fn open_file_location(state: &State, path: &str) {
    let Some(directory) = location_directory(path) else {
        return;
    };
    let opener = state.borders.opener_command();
    if let Err(err) = launch_open(opener, directory, |mut command| {
        let mut child = command.spawn()?;
        std::thread::spawn(move || {
            let _ = child.wait();
        });
        Ok(())
    }) {
        eprintln!("omn-bar: bluetooth: open location {err}");
    }
}

/// Cancels the current pairing prompt (Esc and the dialog's close button):
/// rejects a request and acknowledges a display prompt.
pub fn cancel_prompt(state: &mut State) {
    reject_prompt(state);
}

/// Returns keyboard focus to the panel after a dialog closes.
pub fn focus_panel(state: &State, tx: &mut Tx) {
    let selected_visible = state.selected.as_ref().is_some_and(|id| {
        visible_devices(&state.data.devices, state.show_unnamed)
            .iter()
            .any(|device| &device.id == id)
    });
    let key = if selected_visible {
        format!("device-{}", state.selected.as_deref().unwrap_or_default())
    } else {
        "bluetooth-close".to_owned()
    };
    tx.focus(key, true);
}

/// Picks a highlight index that points at an enabled menu item.
fn valid_highlight(index: usize, target: &crate::modules::bluetooth::service::model::Device) -> usize {
    let count = MenuItem::ALL.len();
    let start = index.min(count - 1);
    if MenuItem::ALL[start].enabled(target) {
        return start;
    }
    for offset in 0..count {
        let next = (start + offset) % count;
        if MenuItem::ALL[next].enabled(target) {
            return next;
        }
    }
    start
}

/// Focuses the menu row the highlight currently points at.
pub fn focus_menu_highlight(state: &State, tx: &mut Tx) {
    if state.menu.is_none() {
        return;
    }
    let index = state.menu_highlight.min(MenuItem::ALL.len() - 1);
    tx.focus(MenuItem::ALL[index].key(), true);
}

fn move_menu_highlight(state: &mut State, delta: i32, tx: &mut Tx) {
    let Some(id) = state.menu.clone() else {
        return;
    };
    let Some(target) = device(state, &id).cloned() else {
        return;
    };
    let count = MenuItem::ALL.len();
    let mut index = state.menu_highlight.min(count - 1) as i32;
    for _ in 0..count {
        index = (index + delta).rem_euclid(count as i32);
        if MenuItem::ALL[index as usize].enabled(&target) {
            state.menu_highlight = index as usize;
            tx.focus(MenuItem::ALL[index as usize].key(), true);
            return;
        }
    }
}

fn activate_highlighted_menu(state: &mut State) -> bool {
    let Some(id) = state.menu.clone() else {
        return false;
    };
    let Some(target) = device(state, &id).cloned() else {
        return true;
    };
    let index = state.menu_highlight.min(MenuItem::ALL.len() - 1);
    let item = MenuItem::ALL[index];
    if item.enabled(&target) {
        activate_menu(state, &id, item);
    }
    true
}

/// Moves the selection to a visible device index, focusing its row so arrow
/// navigation keeps working and the list scrolls it into view.
fn select_device_at(state: &mut State, index: usize, tx: &mut Tx) -> bool {
    let visible = visible_devices(&state.data.devices, state.show_unnamed);
    let Some(target) = visible.get(index) else {
        return false;
    };
    let id = target.id.clone();
    state.selected = Some(id.clone());
    state.menu = None;
    state.adapter_open = false;
    tx.focus(format!("device-{id}"), true);
    true
}

/// Moves the device selection by `delta` rows (clamped at the ends).
fn move_device_selection(state: &mut State, delta: i32, tx: &mut Tx) -> bool {
    let visible = visible_devices(&state.data.devices, state.show_unnamed);
    if visible.is_empty() {
        return false;
    }
    let current = state
        .selected
        .as_ref()
        .and_then(|selected| visible.iter().position(|device| &device.id == selected));
    let last = visible.len().saturating_sub(1) as i32;
    let next = match (current, delta) {
        (Some(index), d) => (index as i32 + d).clamp(0, last),
        (None, d) if d < 0 => last,
        (None, _) => 0,
    };
    select_device_at(state, next as usize, tx)
}

/// Moves the device selection to the first or last visible row.
fn jump_device_selection(state: &mut State, last: bool, tx: &mut Tx) -> bool {
    let visible = visible_devices(&state.data.devices, state.show_unnamed);
    let Some(index) = visible.len().checked_sub(1) else {
        return false;
    };
    select_device_at(state, if last { index } else { 0 }, tx)
}

/// The panel's keys: Escape closes the dialog, adapter list, menu, then the panel;
/// Enter opens the selected row's menu; arrows, Home/End and Page Up/Down move
/// selection; letters act on the selected device while no dialog or menu owns the
/// key path.
pub fn on_key(state: &mut State, event: &KeyEvent, tx: &mut Tx) -> bool {
    let dialog = active_dialog(state);
    if event.key == Key::Escape {
        if dialog != Dialog::None {
            match dialog {
                Dialog::Prompt(_) => cancel_prompt(state),
                Dialog::Transfer(_) => reject_transfer(state),
                _ => state.dialog = Dialog::None,
            }
            focus_panel(state, tx);
            return true;
        }
        if state.adapter_open {
            state.adapter_open = false;
            return true;
        }
        if state.menu.take().is_some() {
            return true;
        }
        let _ = shut(state);
        return true;
    }
    if dialog != Dialog::None {
        // Modal gating is deliberately stricter than only text inputs: every
        // open dialog owns the key path, so shortcuts and list navigation never
        // leak behind a dialog while its buttons or scroll body handle keys.
        return false;
    }
    if state.adapter_open {
        return false;
    }
    if state.menu.is_some() {
        match event.key {
            Key::Down => {
                move_menu_highlight(state, 1, tx);
                return true;
            }
            Key::Up => {
                move_menu_highlight(state, -1, tx);
                return true;
            }
            Key::Enter => return activate_highlighted_menu(state),
            Key::Text(ref text) if text == " " => return activate_highlighted_menu(state),
            _ => return false,
        }
    }
    match &event.key {
        Key::Up => move_device_selection(state, -1, tx),
        Key::Down => move_device_selection(state, 1, tx),
        Key::PageUp => move_device_selection(state, -5, tx),
        Key::PageDown => move_device_selection(state, 5, tx),
        Key::Home => jump_device_selection(state, false, tx),
        Key::End => jump_device_selection(state, true, tx),
        Key::Enter => {
            if let Some(id) = state.selected.clone() {
                open_menu(state, &id);
                focus_menu_highlight(state, tx);
                return true;
            }
            false
        }
        Key::Text(text) => {
            if event.mods.cmd || event.mods.ctrl || event.mods.alt || event.mods.logo {
                return false;
            }
            let mut chars = text.chars();
            let (Some(ch), None) = (chars.next(), chars.next()) else {
                return false;
            };
            run_shortcut(state, ch)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use rune::{Key, KeyEvent, Mods, PointerButton, Tx};

    use super::*;
    use crate::modules::bluetooth::service::model::{Adapter, Device, DeviceKind};
    use crate::theme::{palette, settings};

    fn device(id: &str) -> Device {
        Device {
            id: id.to_owned(),
            adapter_id: "/org/bluez/hci0".to_owned(),
            name: Some(id.to_owned()),
            alias: None,
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Unknown,
            connected: false,
            paired: false,
            bonded: false,
            trusted: false,
            blocked: false,
            legacy_pairing: false,
            rssi: None,
            battery: None,
            uuids: Vec::new(),
            connecting: false,
            pairing: false,
        }
    }

    fn state() -> State {
        State::for_display(
            palette::Palette::default(),
            settings::Borders::detached(true),
            provider::Commands::detached(),
        )
    }

    #[test]
    fn placement_sits_six_points_inside_the_right_edge() {
        let trigger = [900.0, 0.0, 24.0, 33.0];
        assert_eq!(
            placement(trigger, 1280.0),
            OverlayPlacement::Rect {
                x: 1004.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
        assert_eq!(
            placement([10.0, 0.0, 20.0, 33.0], 200.0),
            OverlayPlacement::Rect {
                x: 6.0,
                y: 39.0,
                width: PANEL_W,
                height: MIN_H
            }
        );
    }

    #[test]
    fn toggling_opens_under_the_trigger_and_closes_again() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 24.0, 33.0];
        assert!(state.toggle(1280.0));
        assert!(state.open);
        assert_eq!(state.origin, (1004.0, 39.0));
        assert_eq!(state.card, [0.0, 0.0, PANEL_W, MAX_H]);
        assert!(!state.toggle(1280.0));
        assert!(!state.open);
    }

    #[test]
    fn the_hole_keeps_a_pass_through_icon_clickable() {
        let mut state = state();
        state.trigger = [900.0, 0.0, 24.0, 26.0];
        state.pass_through = vec![[1250.0, 0.0, 26.0, 24.0]];
        state.open = true;
        let holes = state.panel_hole().holes;
        assert_eq!(holes.len(), 3, "trigger, sibling icon, then card");
        assert_eq!(holes[0], [900.0, 0.0, 24.0, 26.0]);
        assert_eq!(holes[1], [1250.0, 0.0, 26.0, 24.0]);
        assert_eq!(holes[2], [0.0, 0.0, PANEL_W, MAX_H]);
    }

    #[test]
    fn reopening_keeps_the_last_measured_card_hole() {
        let mut state = state();
        state.origin = (1041.3, 35.0);
        state.card = [0.0, 0.0, PANEL_W, MAX_H];

        // A layout while open records the real card height.
        state.open = true;
        state.card_layout([0.0, 0.0, PANEL_W, 360.0]);
        assert_eq!(state.card, [0.0, 0.0, PANEL_W, 360.0]);
        assert_eq!(
            state.panel_hole().holes[1],
            [1041.3, 35.0, PANEL_W, 360.0],
            "the hole follows the laid-out card, not the minimum"
        );

        // Reopening starts from the measured height instead of falling back to `MIN_H`.
        state.open = false;
        state.trigger = [1292.2, 3.0, 24.0, 26.0];
        state.toggle(1366.0);
        let hole = state.panel_hole().holes[1];
        assert!((hole[0] - 1090.0).abs() < 0.01);
        assert_eq!(hole[1], 35.0);
        assert_eq!(hole[2], PANEL_W);
        assert_eq!(
            hole[3], 360.0,
            "a reopen keeps the measured card so the lower half stays clickable"
        );
    }

    #[test]
    fn the_first_open_starts_with_a_maximum_size_hole() {
        let mut state = state();
        state.trigger = [1292.2, 3.0, 24.0, 26.0];
        state.toggle(1366.0);
        let hole = state.panel_hole().holes[1];
        assert_eq!(
            hole[3], MAX_H,
            "over-covering is safer until the card reports its height"
        );
    }

    #[test]
    fn a_reopened_hole_is_clamped_to_the_display_cap() {
        let mut state = state();
        state.max_height = 300.0;
        state.card = [0.0, 0.0, PANEL_W, 900.0];
        state.toggle(1366.0);
        assert_eq!(
            state.card[3], 300.0,
            "a taller card remembered from another layout must not over-cover past the cap"
        );
    }

    #[test]
    fn apply_reports_visible_changes_and_reconciles_selection_and_menu() {
        let mut state = state();
        let mut data = PanelData::default();
        data.devices = vec![device("a"), device("b")];
        assert!(state.apply(data.clone()));
        assert!(!state.apply(data.clone()), "an equal snapshot repaints nothing");

        state.selected = Some("a".to_owned());
        state.menu = Some("a".to_owned());
        let mut next = data;
        next.devices.retain(|device| device.id != "a");
        assert!(state.apply(next));
        assert!(state.selected.is_none(), "a vanished selection is cleared");
        assert!(state.menu.is_none(), "a vanished menu target is cleared");
    }

    #[test]
    fn outside_primary_press_closes_and_secondary_does_not() {
        let mut state = state();
        state.open = true;
        let mut tx = Tx::default();
        outside_press(&mut state, PointerButton::Secondary, &mut tx);
        assert!(state.open, "a secondary press outside is inert");
        outside_press(&mut state, PointerButton::Primary, &mut tx);
        assert!(!state.open);
    }

    #[test]
    fn escape_closes_the_menu_before_the_panel() {
        let mut state = state();
        state.open = true;
        state.menu = Some("a".to_owned());
        let event = KeyEvent {
            key: Key::Escape,
            mods: Mods::default(),
        };
        let mut tx = Tx::default();
        assert!(on_key(&mut state, &event, &mut tx));
        assert!(state.menu.is_none());
        assert!(state.open);
        assert!(on_key(&mut state, &event, &mut tx));
        assert!(!state.open);
    }

    fn adapter(powered: bool) -> Adapter {
        Adapter {
            id: "/org/bluez/hci0".to_owned(),
            name: "host".to_owned(),
            alias: "My Adapter".to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered,
            discovering: true,
            discoverable: false,
            pairable: true,
        }
    }

    fn named_device(id: &str, name: &str, paired: bool, connected: bool) -> Device {
        let mut device = device(id);
        device.name = Some(name.to_owned());
        device.alias = None;
        device.paired = paired;
        device.connected = connected;
        device.kind = DeviceKind::Headphones;
        device
    }

    fn unnamed_device(id: &str, address: &str) -> Device {
        let mut device = device(id);
        device.name = None;
        device.alias = None;
        device.address = address.to_owned();
        device.kind = DeviceKind::Unknown;
        device
    }

    fn loaded_state(devices: Vec<Device>) -> State {
        let mut state = state();
        state.data.available = true;
        state.data.adapters = vec![adapter(true)];
        state.data.selected_adapter = Some("/org/bluez/hci0".to_owned());
        state.data.devices = devices;
        state
    }

    fn render(state: State) -> rune::Runtime<State> {
        let mut rt = rune::Runtime::new(
            state,
            view,
            (PANEL_W, MAX_H + 80.0),
            rune::Env::new(true, 1.0),
        );
        rt.on_key = Some(on_key);
        rt.frame(0.0);
        rt
    }

    /// A controller channel and a state wired to it, for press/command tests.
    fn state_with_commands(devices: Vec<Device>) -> (State, std::sync::mpsc::Receiver<provider::Command>) {
        let (commands, rx) = provider::channel();
        let mut state = loaded_state(devices);
        state.commands = commands;
        (state, rx)
    }

    #[test]
    fn transfer_dialog_accept_and_reject_send_answers_and_escape_rejects() {
        let (mut state, rx) = state_with_commands(vec![named_device("moto", "moto g24 power", true, true)]);
        state.data.transfers.clear();
        state.data.transfer_prompt = Some(crate::modules::bluetooth::service::obex::TransferPrompt {
            id: 4,
            transfer: "/org/bluez/obex/server/session0/transfer0".to_owned(),
            address: "11:22:33:44:55:66".to_owned(),
            filename: "IMG_1.jpg".to_owned(),
            size: Some(2048),
        });
        let mut rt = render(state);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Incoming file"), "{tree}");
        assert!(tree.contains("IMG_1.jpg"), "{tree}");
        assert!(tree.contains("2.0 KB"), "{tree}");
        click_key(&mut rt, "bluetooth-transfer-accept");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerTransfer {
                id: 4,
                accept: true
            }
        );
        assert!(rt.state.data.transfer_prompt.is_none());

        let (mut state, rx) = state_with_commands(vec![named_device("moto", "moto g24 power", true, true)]);
        state.data.transfer_prompt = Some(crate::modules::bluetooth::service::obex::TransferPrompt {
            id: 5,
            transfer: "/org/bluez/obex/server/session0/transfer1".to_owned(),
            address: "11:22:33:44:55:66".to_owned(),
            filename: "photo.jpg".to_owned(),
            size: None,
        });
        let mut rt = render(state);
        rt.key(key_event(Key::Escape));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerTransfer {
                id: 5,
                accept: false
            }
        );
    }

    #[test]
    fn transfer_rows_render_progress_and_route_cancel_and_dismiss() {
        let (mut state, rx) = state_with_commands(vec![named_device("moto", "moto g24 power", true, true)]);
        state.data.transfers = vec![crate::modules::bluetooth::service::obex::Transfer {
            transfer: "/org/bluez/obex/server/session0/transfer0".to_owned(),
            address: "11:22:33:44:55:66".to_owned(),
            filename: "photo.jpg".to_owned(),
            size: Some(100),
            transferred: 50,
            status: crate::modules::bluetooth::service::obex::TransferStatus::Active,
            destination: None,
        }];
        let mut rt = render(state);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("photo.jpg"), "{tree}");
        assert!(tree.contains("50%"), "{tree}");
        assert!(rt.presented("bluetooth-transfers").is_some());
        click_key(&mut rt, "bluetooth-transfer-action-0");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::CancelTransfer(
                "/org/bluez/obex/server/session0/transfer0".to_owned()
            )
        );

        let (mut state, rx) = state_with_commands(vec![]);
        state.data.transfers = vec![crate::modules::bluetooth::service::obex::Transfer {
            transfer: "/org/bluez/obex/server/session0/transfer1".to_owned(),
            address: "11:22:33:44:55:66".to_owned(),
            filename: "done.jpg".to_owned(),
            size: Some(100),
            transferred: 100,
            status: crate::modules::bluetooth::service::obex::TransferStatus::Complete,
            destination: Some("/home/nixunx/Downloads/done.jpg".to_owned()),
        }];
        let mut rt = render(state);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Saved"), "{tree}");
        assert!(tree.contains("Open file location"), "{tree}");
        assert!(
            rt.presented("bluetooth-transfer-open-0").is_some(),
            "completed rows expose a discreet open-location button"
        );
        click_key(&mut rt, "bluetooth-transfer-action-0");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::DismissTransfer(
                "/org/bluez/obex/server/session0/transfer1".to_owned()
            )
        );
    }

    #[test]
    fn format_size_and_sender_resolution_cover_units_and_fallback() {
        assert_eq!(format_size(0), "0 B");
        assert_eq!(format_size(1024), "1.0 KB");
        assert_eq!(format_size(2 * 1024 * 1024), "2.0 MB");
        assert_eq!(format_size(3 * 1024 * 1024 * 1024), "3.0 GB");
        let state = loaded_state(vec![{
            let mut device = named_device("moto", "moto g24 power", true, true);
            device.address = "50:2F:BB:15:96:DD".to_owned();
            device
        }]);
        assert_eq!(transfer_sender(&state, "50:2f:bb:15:96:dd"), "moto g24 power");
        assert_eq!(transfer_sender(&state, "AA:BB:CC:DD:EE:FF"), "AA:BB:CC:DD:EE:FF");
        assert_eq!(
            location_directory("/home/nixunx/Downloads/photo.jpg"),
            Some(std::path::Path::new("/home/nixunx/Downloads"))
        );
        assert_eq!(location_directory("photo.jpg"), Some(std::path::Path::new("")));
    }

    #[test]
    fn opening_a_location_builds_a_direct_command_with_the_folder_last() {
        let command = open_command(
            ("nautilus".to_owned(), vec!["--new-window".to_owned()]),
            std::path::Path::new("/tmp/x"),
        )
        .expect("command");
        assert_eq!(command.get_program(), "nautilus");
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                std::ffi::OsStr::new("--new-window"),
                std::ffi::OsStr::new("/tmp/x")
            ]
        );
        assert_ne!(command.get_program(), "xdg-open");
    }

    #[test]
    fn launching_an_opener_reports_the_directory_and_os_error() {
        let err = launch_open(
            ("nautilus".to_owned(), Vec::new()),
            std::path::Path::new("/tmp/x"),
            |_| {
                Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "denied",
                ))
            },
        )
        .expect_err("spawn failure is reported");
        assert!(err.contains("/tmp/x"), "{err}");
        assert!(err.contains("denied"), "{err}");
    }

    #[test]
    fn the_panel_shows_adapters_statuses_and_devices_paired_first_with_battery() {
        let mut connecting = named_device("charlie", "Charlie", false, false);
        connecting.connecting = true;
        let mut zulu = named_device("zulu", "Zulu", false, true);
        zulu.trusted = true;
        zulu.battery = Some(85);
        let state = loaded_state(vec![
            connecting,
            zulu,
            named_device("alpha", "Alpha", true, false),
        ]);
        let rt = render(state);
        let alpha = rt
            .presented("device-alpha")
            .expect("the paired device renders")
            .0;
        let charlie = rt
            .presented("device-charlie")
            .expect("the connecting device renders")
            .0;
        let zulu = rt
            .presented("device-zulu")
            .expect("the connected device renders")
            .0;
        assert!(alpha[1] < zulu[1], "paired devices sort before paired-first ties");
        assert!(zulu[1] < charlie[1], "a connected device sorts before a connecting one");
        let texts = rt.accessibility_json().to_string();
        for needle in [
            "Bluetooth",
            "My Adapter",
            "Powered",
            "Scanning",
            "Discoverable",
            "Pairable",
            "Alpha",
            "Zulu",
            "Charlie",
            "Connected",
            "Connecting…",
            "Paired",
            "Trusted",
            "85%",
        ] {
            assert!(texts.contains(needle), "missing {needle:?} in {texts}");
        }
    }

    #[test]
    fn unnamed_devices_are_hidden_until_the_toggle_is_pressed() {
        let devices = vec![
            named_device("alpha", "Alpha", false, false),
            unnamed_device("mystery", "AA:BB:CC:DD:EE:FF"),
        ];
        let mut rt = render(loaded_state(devices.clone()));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Show unnamed (1)"), "{tree}");
        assert!(rt.presented("device-alpha").is_some());
        assert!(
            rt.presented("device-mystery").is_none(),
            "an unnamed discovered device is hidden by default"
        );
        assert!(!tree.contains("AA:BB:CC:DD:EE:FF"), "the address is hidden too");

        let rect = rt
            .presented("bluetooth-unnamed")
            .expect("the unnamed toggle renders")
            .0;
        let x = rect[0] + rect[2] / 2.0;
        let y = rect[1] + rect[3] / 2.0;
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert!(rt.state.show_unnamed, "the press turns the toggle on");
        assert!(
            rt.presented("device-mystery").is_some(),
            "the revealed unnamed device renders"
        );
        assert!(rt.accessibility_json().to_string().contains("AA:BB:CC:DD:EE:FF"));
    }

    #[test]
    fn the_panel_shows_empty_unavailable_missing_adapter_and_powered_off_states() {
        let empty = render(loaded_state(Vec::new()));
        assert!(
            empty.accessibility_json().to_string().contains("No Bluetooth devices"),
            "the empty list names its state"
        );

        let mut unavailable = state();
        unavailable.data.available = false;
        let unavailable = render(unavailable);
        assert!(
            unavailable
                .accessibility_json()
                .to_string()
                .contains("Bluetooth unavailable"),
            "a missing BlueZ daemon is named"
        );

        let mut no_adapter = state();
        no_adapter.data.available = true;
        let no_adapter = render(no_adapter);
        assert!(
            no_adapter
                .accessibility_json()
                .to_string()
                .contains("No Bluetooth adapter"),
            "an empty adapter list is named"
        );

        let mut off = loaded_state(vec![named_device("alpha", "Alpha", true, false)]);
        off.data.adapters[0].powered = false;
        let off = render(off);
        let tree = off.accessibility_json().to_string();
        assert!(tree.contains("Bluetooth is off"), "{tree}");
        assert!(
            off.presented("device-alpha").is_none(),
            "a powered-off adapter hides its device list"
        );
    }

    fn click_key(rt: &mut rune::Runtime<State>, key: &str) {
        let rect = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0;
        let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn secondary_click_key(rt: &mut rune::Runtime<State>, key: &str) {
        let rect = rt
            .presented(key)
            .unwrap_or_else(|| panic!("missing {key}"))
            .0;
        let (x, y) = (rect[0] + rect[2] / 2.0, rect[1] + rect[3] / 2.0);
        rt.pointer_move(x, y);
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    fn a11y_node<'a>(
        node: &'a serde_json::Value,
        key: &str,
    ) -> Option<&'a serde_json::Value> {
        if node.get("key").and_then(|value| value.as_str()) == Some(key) {
            return Some(node);
        }
        node.get("children")?
            .as_array()?
            .iter()
            .find_map(|child| a11y_node(child, key))
    }

    fn key_event(key: Key) -> KeyEvent {
        KeyEvent {
            key,
            mods: Mods::default(),
        }
    }

    fn loaded_with(
        commands: provider::Commands,
        adapters: Vec<Adapter>,
        devices: Vec<Device>,
    ) -> State {
        let mut state = state();
        state.commands = commands;
        state.data.available = true;
        state.data.selected_adapter = adapters.first().map(|adapter| adapter.id.clone());
        state.data.adapters = adapters;
        state.data.devices = devices;
        state
    }

    #[test]
    fn header_pills_send_commands_and_are_disabled_when_powered_off() {
        let (commands, rx) = provider::channel();
        let mut on_adapter = adapter(true);
        on_adapter.discovering = true;
        on_adapter.discoverable = false;
        on_adapter.pairable = true;
        let mut rt = render(loaded_with(
            commands,
            vec![on_adapter],
            vec![named_device("alpha", "Alpha", true, false)],
        ));

        click_key(&mut rt, "bluetooth-pill-powered");
        assert_eq!(rx.try_recv().unwrap(), provider::Command::SetPowered(false));
        click_key(&mut rt, "bluetooth-pill-scanning");
        assert_eq!(rx.try_recv().unwrap(), provider::Command::SetScanning(false));
        click_key(&mut rt, "bluetooth-pill-discoverable");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SetDiscoverable(true)
        );
        click_key(&mut rt, "bluetooth-pill-pairable");
        assert_eq!(rx.try_recv().unwrap(), provider::Command::SetPairable(false));

        let (commands, rx) = provider::channel();
        let mut off_adapter = adapter(false);
        off_adapter.discovering = true;
        let mut rt = render(loaded_with(commands, vec![off_adapter], Vec::new()));
        let tree = rt.accessibility_json();
        for key in [
            "bluetooth-pill-scanning",
            "bluetooth-pill-discoverable",
            "bluetooth-pill-pairable",
        ] {
            let node = a11y_node(&tree, key).unwrap_or_else(|| panic!("{key} missing"));
            assert!(
                node["states"].as_array().is_some_and(|states| {
                    states.iter().any(|state| state == "disabled")
                }),
                "{key} should be disabled: {node}"
            );
            assert!(
                node["actions"]
                    .as_array()
                    .is_none_or(|actions| actions.is_empty()),
                "{key} should expose no action while off: {node}"
            );
        }

        click_key(&mut rt, "bluetooth-pill-powered");
        assert_eq!(rx.try_recv().unwrap(), provider::Command::SetPowered(true));
        click_key(&mut rt, "bluetooth-pill-scanning");
        click_key(&mut rt, "bluetooth-pill-discoverable");
        click_key(&mut rt, "bluetooth-pill-pairable");
        assert!(
            rx.try_recv().is_err(),
            "disabled pills send no command while powered off"
        );
    }

    #[test]
    fn adapter_selector_lists_adapters_and_switches_devices() {
        let (commands, rx) = provider::channel();
        let first = adapter(true);
        let mut second = adapter(true);
        second.id = "/org/bluez/hci1".to_owned();
        second.alias = "Second Adapter".to_owned();
        let mut other = named_device("other", "Other", false, false);
        other.adapter_id = "/org/bluez/hci1".to_owned();
        let mut rt = render(loaded_with(
            commands,
            vec![first, second],
            vec![named_device("alpha", "Alpha", true, false)],
        ));

        click_key(&mut rt, "bluetooth-adapter");
        assert!(rt.state.adapter_open, "pressing the selector opens its list");
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("My Adapter"), "{tree}");
        assert!(tree.contains("Second Adapter"), "{tree}");
        click_key(&mut rt, "bluetooth-adapter-option-1");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SelectAdapter("/org/bluez/hci1".to_owned())
        );
        assert!(!rt.state.adapter_open, "choosing closes the adapter list");

        rt.update(|state, _| {
            let mut next = state.data.clone();
            next.selected_adapter = Some("/org/bluez/hci1".to_owned());
            next.devices = vec![other];
            state.apply(next);
        });
        rt.frame(1.0 / 60.0);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Other"), "{tree}");
        assert!(!tree.contains("device-alpha"), "{tree}");
        assert!(
            rt.presented("device-other").is_some(),
            "the newly selected adapter's device renders"
        );
    }

    #[test]
    fn header_controls_activate_with_keyboard_space_and_enter() {
        let (commands, rx) = provider::channel();
        let mut on_adapter = adapter(true);
        on_adapter.discoverable = false;
        let mut rt = render(loaded_with(commands, vec![on_adapter], Vec::new()));

        rt.update(|_, tx| tx.focus("bluetooth-pill-powered", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text(" ".to_owned())));
        rt.frame(1.0 / 60.0);
        assert_eq!(rx.try_recv().unwrap(), provider::Command::SetPowered(false));

        rt.update(|_, tx| tx.focus("bluetooth-pill-discoverable", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SetDiscoverable(true)
        );

        rt.update(|_, tx| tx.focus("bluetooth-adapter", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text(" ".to_owned())));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.adapter_open, "Space opens the adapter selector");
        rt.update(|_, tx| tx.focus("bluetooth-adapter-option-0", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SelectAdapter("/org/bluez/hci0".to_owned())
        );
    }

    #[test]
    fn the_device_menu_stays_inside_the_card_surface() {
        let two = vec![
            named_device("alpha", "Alpha", true, true),
            named_device("beta", "Beta", true, false),
        ];
        let many: Vec<Device> = (0..12)
            .map(|index| named_device(&format!("d{index}"), &format!("Device {index}"), false, false))
            .collect();
        for (devices, target, exact) in [
            (vec![named_device("alpha", "Alpha", true, true)], "alpha", true),
            (two.clone(), "alpha", true),
            (two, "beta", true),
            (many, "d11", false),
        ] {
            let mut state = loaded_state(devices);
            state.selected = Some(target.to_owned());
            let mut rt = rune::Runtime::new(
                state,
                |state: &State, cx: &mut rune::Cx<State>| {
                    rune::col()
                        .w_full()
                        .h_full()
                        .items_center()
                        .justify_start()
                        .padding(16.0)
                        .child(view(state, cx))
                },
                (320.0, 540.0),
                rune::Env::new(true, 1.0),
            );
            // Lay out once while hidden so the closed card is already measured, as in the live
            // overlay before the first open; opening must still have a fresh base height.
            for _ in 0..3 {
                rt.frame(1.0 / 60.0);
            }
            assert!(rt.state.list_bottom > 0.0, "hidden layout records the list bottom");
            rt.update(|state, _| state.open = true);
            for _ in 0..3 {
                rt.frame(1.0 / 60.0);
            }
            rt.update(|state, _| state.menu = Some(target.to_owned()));
            for _ in 0..90 {
                rt.frame(1.0 / 60.0);
            }
            let card = rt.presented("bluetooth-card").expect("card").0;
            let menu = rt.presented("bluetooth-menu").expect("menu").0;
            assert!(
                card[3] <= MAX_H + 0.01,
                "card respects the overlay cap: {card:?}"
            );
            assert!(
                menu[1] + menu[3] <= card[1] + card[3] + 0.01,
                "menu must stay inside the card surface: menu {menu:?}, card {card:?}"
            );
            if exact {
                let gap = card[1] + card[3] - (menu[1] + menu[3]);
                assert!(
                    (gap - crate::modules::bluetooth::view::CARD_PAD).abs() <= 1.0,
                    "short card leaves the standard bottom padding under the menu: menu {menu:?}, card {card:?}"
                );
            }
        }
    }

    #[test]
    fn menu_labels_toggle_connect_and_trust_states() {
        let mut state = loaded_state(vec![named_device("alpha", "Alpha", false, false)]);
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        let rt = render(state);
        let tree = rt.accessibility_json().to_string();
        for needle in ["Connect", "Pair", "Trust", "Info", "Remove"] {
            assert!(tree.contains(needle), "missing {needle:?} in {tree}");
        }
        assert!(!tree.contains("Disconnect"), "{tree}");
        assert!(!tree.contains("Untrust"), "{tree}");
        let tree = rt.accessibility_json();
        let pair = a11y_node(&tree, "bluetooth-menu-pair").unwrap();
        assert!(
            !pair["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "disabled")),
            "Pair stays enabled for an unpaired device"
        );

        let mut state = loaded_state(vec![{
            let mut device = named_device("alpha", "Alpha", true, true);
            device.trusted = true;
            device
        }]);
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        let rt = render(state);
        let tree = rt.accessibility_json();
        let text = tree.to_string();
        assert!(text.contains("Disconnect"), "{text}");
        assert!(text.contains("Untrust"), "{text}");
        let pair = a11y_node(&tree, "bluetooth-menu-pair").unwrap();
        assert!(
            pair["states"]
                .as_array()
                .is_some_and(|states| states.iter().any(|state| state == "disabled")),
            "Pair is disabled once paired: {pair}"
        );
    }

    #[test]
    fn menu_item_press_sends_action_and_closes_menu() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", false, false)],
        );
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        let mut rt = render(state);
        click_key(&mut rt, "bluetooth-menu-connect");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Connect("alpha".to_owned())
        );
        assert!(rt.state.menu.is_none(), "an action closes the menu");
    }

    #[test]
    fn right_click_opens_and_again_closes_the_device_menu() {
        let state = loaded_state(vec![named_device("alpha", "Alpha", false, false)]);
        let mut rt = render(state);
        secondary_click_key(&mut rt, "device-alpha");
        assert_eq!(rt.state.menu.as_deref(), Some("alpha"));
        assert_eq!(rt.state.selected.as_deref(), Some("alpha"));
        secondary_click_key(&mut rt, "device-alpha");
        assert!(rt.state.menu.is_none());
    }

    #[test]
    fn clicking_outside_the_menu_closes_it() {
        let mut state = loaded_state(vec![named_device("alpha", "Alpha", false, false)]);
        state.menu = Some("alpha".to_owned());
        let mut rt = render(state);
        let card = rt.presented("bluetooth-card").expect("card").0;
        let (x, y) = (card[0] + 2.0, card[1] + 2.0);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.menu.is_none(), "an outside press dismisses the menu");
    }

    #[test]
    fn enter_opens_menu_and_arrows_activate_the_highlighted_item() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", false, false)],
        );
        state.selected = Some("alpha".to_owned());
        let mut tx = Tx::default();
        assert!(on_key(&mut state, &key_event(Key::Enter), &mut tx));
        assert_eq!(state.menu.as_deref(), Some("alpha"));
        assert!(on_key(&mut state, &key_event(Key::Down), &mut tx));
        assert_eq!(state.menu_highlight, 1);
        assert!(on_key(&mut state, &key_event(Key::Enter), &mut tx));
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Pair("alpha".to_owned())
        );
        assert!(state.menu.is_none());
    }

    #[test]
    fn letter_shortcuts_route_selected_device_and_yield_to_dialogs() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", false, false)],
        );
        state.selected = Some("alpha".to_owned());
        let mut tx = Tx::default();
        let press = |state: &mut State, ch: &str, tx: &mut Tx| {
            on_key(state, &key_event(Key::Text(ch.to_owned())), tx)
        };
        assert!(press(&mut state, "c", &mut tx));
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Connect("alpha".to_owned())
        );
        assert!(press(&mut state, "p", &mut tx));
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Pair("alpha".to_owned())
        );
        assert!(press(&mut state, "t", &mut tx));
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SetTrusted {
                device: "alpha".to_owned(),
                trusted: true,
            }
        );
        assert!(press(&mut state, "i", &mut tx));
        assert_eq!(state.dialog, Dialog::Info("alpha".to_owned()));
        assert!(rx.try_recv().is_err());
        assert!(
            !press(&mut state, "c", &mut tx),
            "a dialog owns the key path; shortcuts must not hijack it"
        );
        assert!(rx.try_recv().is_err());

        state.dialog = Dialog::None;
        assert!(press(&mut state, "d", &mut tx));
        assert_eq!(state.dialog, Dialog::Remove("alpha".to_owned()));
        assert!(
            rx.try_recv().is_err(),
            "Remove opens its confirmation first"
        );

        let event = key_event(Key::Text("x".to_owned()));
        assert!(!on_key(&mut state, &event, &mut tx));
    }

    #[test]
    fn shortcuts_need_a_selected_device() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", false, false)],
        );
        let mut tx = Tx::default();
        assert!(!on_key(
            &mut state,
            &key_event(Key::Text("c".to_owned())),
            &mut tx
        ));
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn remove_confirmation_only_calls_backend_on_confirm() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", true, false)],
        );
        state.dialog = Dialog::Remove("alpha".to_owned());
        let mut rt = render(state);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Remove device"), "{tree}");
        assert!(tree.contains("Remove Alpha?"), "{tree}");

        click_key(&mut rt, "bluetooth-remove-cancel");
        assert_eq!(rt.state.dialog, Dialog::None);
        assert!(
            rx.try_recv().is_err(),
            "cancelling the confirmation sends nothing"
        );

        rt.update(|state, _| state.dialog = Dialog::Remove("alpha".to_owned()));
        rt.frame(1.0 / 60.0);
        click_key(&mut rt, "bluetooth-remove-confirm");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::RemoveDevice("alpha".to_owned())
        );
        assert_eq!(rt.state.dialog, Dialog::None);
    }

    #[test]
    fn info_dialog_shows_cached_fields_and_services() {
        let mut alpha = named_device("alpha", "Alpha Headphones", true, true);
        alpha.alias = Some("My Headphones".to_owned());
        alpha.address = "11:22:33:44:55:66".to_owned();
        alpha.kind = DeviceKind::Headphones;
        alpha.bonded = true;
        alpha.trusted = true;
        alpha.blocked = false;
        alpha.legacy_pairing = true;
        alpha.rssi = Some(-60);
        alpha.battery = Some(85);
        alpha.uuids = vec![
            "0000110b-0000-1000-8000-00805f9b34fb".to_owned(),
            "0000110e-0000-1000-8000-00805f9b34fb".to_owned(),
        ];
        let mut state = loaded_state(vec![alpha]);
        state.dialog = Dialog::Info("alpha".to_owned());
        let mut rt = render(state);
        let tree = rt.accessibility_json().to_string();
        for needle in [
            "Device info",
            "Name",
            "Alias",
            "Address",
            "Type",
            "Adapter",
            "Connected",
            "Paired",
            "Bonded",
            "Trusted",
            "Blocked",
            "Legacy pairing",
            "RSSI",
            "Battery",
            "UUIDs",
            "My Headphones",
            "11:22:33:44:55:66",
            "Headphones",
            "My Adapter",
            "-60 dBm",
            "85%",
            "Yes",
            "No",
            "0000110b-0000-1000-8000-00805f9b34fb",
            "0000110e-0000-1000-8000-00805f9b34fb",
        ] {
            assert!(tree.contains(needle), "missing {needle:?} in {tree}");
        }
        click_key(&mut rt, "bluetooth-dialog-close");
        assert_eq!(rt.state.dialog, Dialog::None);
    }

    #[test]
    fn error_banner_appears_and_dismisses() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", true, false)],
        );
        state.data.error = Some("org.bluez.Error.Failed: boom".to_owned());
        let mut rt = render(state);
        let tree = rt.accessibility_json();
        let text = tree.to_string();
        assert!(text.contains("org.bluez.Error.Failed: boom"), "{text}");
        let banner = a11y_node(&tree, "bluetooth-error").unwrap();
        assert_eq!(banner["role"].as_str(), Some("alert"));

        click_key(&mut rt, "bluetooth-error-dismiss");
        assert!(rt.state.data.error.is_none());
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::DismissError
        );
        assert!(
            !rt.accessibility_json()
                .to_string()
                .contains("org.bluez.Error.Failed: boom"),
            "the dismissed banner is gone"
        );

        rt.update(|state, _| state.data.error = Some("next failure".to_owned()));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.accessibility_json()
                .to_string()
                .contains("next failure")
        );
        rt.update(|state, _| {
            let next = PanelData {
                error: None,
                ..state.data.clone()
            };
            state.apply(next);
        });
        rt.frame(1.0 / 60.0);
        assert!(
            !rt.accessibility_json().to_string().contains("next failure"),
            "a later successful snapshot clears the banner"
        );
    }

    #[test]
    fn connecting_status_clears_when_the_device_connects() {
        let mut connecting = named_device("alpha", "Alpha", false, false);
        connecting.connecting = true;
        let mut rt = render(loaded_state(vec![connecting]));
        assert!(
            rt.accessibility_json()
                .to_string()
                .contains("Connecting…"),
            "the pending row shows connecting"
        );
        rt.update(|state, _| {
            let next = PanelData {
                devices: vec![named_device("alpha", "Alpha", false, true)],
                ..state.data.clone()
            };
            state.apply(next);
        });
        rt.frame(1.0 / 60.0);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Connected"), "{tree}");
        assert!(!tree.contains("Connecting…"), "the signal cleared it: {tree}");
    }

    #[test]
    fn long_list_with_error_banner_stays_within_the_card_cap() {
        let devices: Vec<Device> = (0..30)
            .map(|index| named_device(&format!("d{index}"), &format!("Device {index}"), false, false))
            .collect();
        let rt_without = render(loaded_state(devices.clone()));
        let mut with_error = loaded_state(devices);
        with_error.data.error = Some("org.bluez.Error.Failed: boom".to_owned());
        let rt_with = render(with_error);

        let list_without = rt_without.presented("bluetooth-devices").unwrap().0;
        let list_with = rt_with.presented("bluetooth-devices").unwrap().0;
        let border = crate::modules::bluetooth::view::border_width(&rt_with.state);
        let bottom =
            list_with[1] + list_with[3] + crate::modules::bluetooth::view::CARD_PAD + border;
        assert!(
            bottom <= MAX_H + 0.5,
            "long list + error banner content bottom {bottom} exceeds the cap {MAX_H}"
        );
        let bottom_without =
            list_without[1] + list_without[3] + crate::modules::bluetooth::view::CARD_PAD + border;
        assert!(
            bottom_without <= MAX_H + 0.5,
            "long list without banner content bottom {bottom_without} exceeds the cap {MAX_H}"
        );
        let shrink = list_without[3] - list_with[3];
        assert!(
            (shrink - (28.0 + 6.0)).abs() < 0.5,
            "the error banner and its extra card gap come out of the list: {shrink}"
        );
    }

    #[test]
    fn escape_closes_a_dialog_before_the_panel() {
        let mut state = state();
        state.open = true;
        state.dialog = Dialog::Info("alpha".to_owned());
        let mut tx = Tx::default();
        let event = key_event(Key::Escape);
        assert!(on_key(&mut state, &event, &mut tx));
        assert_eq!(state.dialog, Dialog::None);
        assert!(state.open, "the panel stays open behind the dismissed dialog");
    }

    fn prompt(kind: AgentPromptKind) -> AgentPrompt {
        AgentPrompt {
            id: 7,
            device: "alpha".to_owned(),
            kind,
        }
    }

    fn with_prompt(
        commands: provider::Commands,
        devices: Vec<Device>,
        kind: AgentPromptKind,
    ) -> State {
        let mut state = loaded_with(commands, vec![adapter(true)], devices);
        state.selected = Some("alpha".to_owned());
        state.data.prompt = Some(prompt(kind));
        state
    }

    use crate::modules::bluetooth::service::agent::{AgentPrompt, AgentPromptKind, PromptAnswer};

    #[test]
    fn pin_prompt_renders_accepts_letters_and_digits_and_sends_pin_answer() {
        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::RequestPinCode,
        ));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Enter PIN"), "{tree}");
        assert!(tree.contains("Alpha"), "{tree}");
        assert!(rt.presented("bluetooth-pin-input").is_some());

        rt.update(|_, tx| tx.focus("bluetooth-pin-input", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text("12".to_owned())));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text("ab".to_owned())));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.pin.text, "12ab");
        click_key(&mut rt, "bluetooth-prompt-submit");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Pin("12ab".to_owned()),
            }
        );
        assert!(rt.state.data.prompt.is_none());
    }

    #[test]
    fn passkey_prompt_accepts_only_six_digits_and_sends_numeric_answer() {
        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::RequestPasskey,
        ));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Enter passkey"), "{tree}");
        assert!(rt.presented("bluetooth-passkey-input").is_some());

        rt.update(|_, tx| tx.focus("bluetooth-passkey-input", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text("12ab34567".to_owned())));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.passkey.text, "123456");
        click_key(&mut rt, "bluetooth-prompt-submit");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Passkey(123456),
            }
        );
    }

    #[test]
    fn display_prompts_show_codes_counts_and_acknowledge() {
        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::DisplayPinCode("0421".to_owned()),
        ));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("PIN code"), "{tree}");
        assert!(tree.contains("0421"), "{tree}");
        click_key(&mut rt, "bluetooth-prompt-ack");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Acknowledge,
            }
        );

        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::DisplayPasskey {
                passkey: 123456,
                entered: 2,
            },
        ));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("123456"), "{tree}");
        assert!(tree.contains('2'), "the entered count shows: {tree}");
        rt.update(|state, _| {
            let mut next = state.data.clone();
            next.prompt = Some(AgentPrompt {
                id: 7,
                device: "alpha".to_owned(),
                kind: AgentPromptKind::DisplayPasskey {
                    passkey: 123456,
                    entered: 4,
                },
            });
            state.apply(next);
        });
        rt.frame(1.0 / 60.0);
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Entered 4"), "{tree}");
        click_key(&mut rt, "bluetooth-prompt-ack");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Acknowledge,
            }
        );
    }

    #[test]
    fn confirm_and_authorize_prompts_send_exact_accept_and_reject() {
        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::ConfirmPasskey(654321),
        ));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Confirm passkey"), "{tree}");
        assert!(tree.contains("654321"), "{tree}");
        click_key(&mut rt, "bluetooth-prompt-accept");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Accept,
            }
        );

        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::AuthorizePairing,
        ));
        assert!(
            rt.accessibility_json()
                .to_string()
                .contains("Authorize pairing")
        );
        click_key(&mut rt, "bluetooth-prompt-reject");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Reject,
            }
        );

        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::AuthorizeService {
                uuid: "0000110b-0000-1000-8000-00805f9b34fb".to_owned(),
                name: "Audio Sink".to_owned(),
            },
        ));
        let tree = rt.accessibility_json().to_string();
        assert!(tree.contains("Authorize service"), "{tree}");
        assert!(tree.contains("Audio Sink"), "{tree}");
        assert!(tree.contains("0000110b-0000-1000-8000-00805f9b34fb"), "{tree}");
        click_key(&mut rt, "bluetooth-prompt-accept");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Accept,
            }
        );
    }

    #[test]
    fn escape_rejects_a_prompt_first_and_returns_focus_to_the_panel() {
        let (commands, rx) = provider::channel();
        let mut state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![named_device("alpha", "Alpha", false, false)],
        );
        state.open = true;
        state.selected = Some("alpha".to_owned());
        let mut rt = render(state);
        rt.update(|_, tx| tx.focus("device-alpha", true));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.presented_focus_key(), Some("device-alpha"));
        rt.update(|state, _| {
            state.data.prompt = Some(prompt(AgentPromptKind::RequestPinCode));
        });
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.presented_focus_key(), Some("bluetooth-pin-input"));
        rt.key(key_event(Key::Escape));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Reject,
            }
        );
        assert!(rt.state.data.prompt.is_none());
        assert!(rt.state.open, "the panel stays open behind the dismissed prompt");
        assert_eq!(
            rt.presented_focus_key(),
            Some("device-alpha"),
            "focus returns to the panel"
        );
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Escape));
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.open, "Escape without a prompt closes the panel");
    }

    #[test]
    fn prompt_drafts_reset_when_the_prompt_is_cleared_or_replaced() {
        let (commands, rx) = provider::channel();
        let mut state = with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::RequestPinCode,
        );
        state.pin.text = "1234".to_owned();
        let mut next = state.data.clone();
        next.prompt = Some(AgentPrompt {
            id: 8,
            device: "alpha".to_owned(),
            kind: AgentPromptKind::RequestPasskey,
        });
        assert!(state.apply(next));
        assert!(state.pin.text.is_empty(), "a new prompt clears the old draft");
        state.passkey.text = "42".to_owned();
        let mut released = state.data.clone();
        released.prompt = None;
        assert!(state.apply(released));
        assert!(state.passkey.text.is_empty(), "a released prompt clears drafts");
        assert_eq!(active_dialog(&state), Dialog::None);
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn text_input_dialogs_own_typing_and_block_device_shortcuts() {
        let (commands, rx) = provider::channel();
        let mut state = with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::RequestPinCode,
        );
        let mut tx = Tx::default();
        for ch in ["c", "p", "t", "i", "d"] {
            assert!(
                !on_key(&mut state, &key_event(Key::Text(ch.to_owned())), &mut tx),
                "{ch} must not escape the pairing prompt"
            );
        }
        assert!(rx.try_recv().is_err());

        state.data.prompt = None;
        assert!(on_key(
            &mut state,
            &key_event(Key::Text("c".to_owned())),
            &mut tx
        ));
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Connect("alpha".to_owned())
        );
    }

    #[test]
    fn arrows_home_end_and_page_keys_move_device_selection() {
        let devices: Vec<Device> = (0..8)
            .map(|index| named_device(&format!("d{index}"), &format!("Device {index}"), false, false))
            .collect();
        let mut state = loaded_state(devices);
        let mut tx = Tx::default();
        let press = |state: &mut State, key: Key, tx: &mut Tx| on_key(state, &key_event(key), tx);
        assert!(press(&mut state, Key::Down, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d0"));
        assert!(press(&mut state, Key::Down, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d1"));
        assert!(press(&mut state, Key::Up, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d0"));
        assert!(press(&mut state, Key::End, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d7"));
        assert!(press(&mut state, Key::Home, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d0"));
        assert!(press(&mut state, Key::PageDown, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d5"));
        assert!(press(&mut state, Key::PageUp, &mut tx));
        assert_eq!(state.selected.as_deref(), Some("d0"));
    }

    #[test]
    fn tab_focus_cycle_reaches_devices_and_enter_space_activate_rows() {
        let (commands, rx) = provider::channel();
        let state = loaded_with(
            commands,
            vec![adapter(true)],
            vec![
                named_device("alpha", "Alpha", false, false),
                named_device("beta", "Beta", false, false),
            ],
        );
        let mut rt = render(state);
        rt.key(key_event(Key::Tab));
        rt.frame(1.0 / 60.0);
        let first = rt.presented_focus_key().expect("Tab focuses the first control").to_owned();
        let mut seen = vec![first.clone()];
        for _ in 0..20 {
            rt.key(key_event(Key::Tab));
            rt.frame(1.0 / 60.0);
            let key = rt.presented_focus_key().expect("Tab keeps focus").to_owned();
            if key == first {
                break;
            }
            seen.push(key);
        }
        assert!(seen.iter().any(|key| key == "device-alpha"), "{seen:?}");
        assert!(seen.iter().any(|key| key == "device-beta"), "{seen:?}");
        assert!(seen.iter().any(|key| key == "bluetooth-adapter"), "{seen:?}");
        let before = rt.presented_focus_key().unwrap().to_owned();
        let shift_tab = KeyEvent {
            key: Key::Tab,
            mods: Mods {
                shift: true,
                ..Mods::default()
            },
        };
        rt.key(shift_tab);
        rt.frame(1.0 / 60.0);
        assert_ne!(rt.presented_focus_key(), Some(before.as_str()));
        let tree = rt.accessibility_json();
        for key in ["device-alpha", "device-beta"] {
            let node = a11y_node(&tree, key).unwrap_or_else(|| panic!("{key} missing"));
            assert_eq!(node["role"].as_str(), Some("button"));
        }

        rt.update(|_, tx| tx.focus("device-alpha", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text(" ".to_owned())));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.selected.as_deref(), Some("alpha"));
        assert_eq!(rt.presented_focus_key(), Some("device-alpha"));
        rt.key(key_event(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.menu.as_deref(), Some("alpha"));
        assert!(rt.state.selected.as_deref() == Some("alpha"));
        assert!(rx.try_recv().is_err());

        rt.key(key_event(Key::Down));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.menu_highlight, 1);
        rt.key(key_event(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Pair("alpha".to_owned())
        );
    }

    #[test]
    fn space_activates_the_focused_unnamed_toggle_and_prompt_ack() {
        let devices = vec![
            named_device("alpha", "Alpha", false, false),
            unnamed_device("mystery", "AA:BB:CC:DD:EE:FF"),
        ];
        let mut rt = render(loaded_state(devices));
        rt.update(|_, tx| tx.focus("bluetooth-unnamed", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text(" ".to_owned())));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.show_unnamed, "Space activates the focused switch");

        let (commands, rx) = provider::channel();
        let mut rt = render(with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::DisplayPinCode("1234".to_owned()),
        ));
        rt.update(|_, tx| tx.focus("bluetooth-prompt-ack", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text(" ".to_owned())));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Acknowledge,
            }
        );
    }

    #[test]
    fn wheel_scrolls_the_device_list() {
        let devices: Vec<Device> = (0..24)
            .map(|index| named_device(&format!("d{index:02}"), &format!("Device {index:02}"), false, false))
            .collect();
        let mut rt = render(loaded_state(devices));
        let list = rt.presented("bluetooth-devices").expect("device list").0;
        let before = rt.presented("device-d00").expect("first row").0[1];
        let (x, y) = (list[0] + list[2] / 2.0, list[1] + list[3] / 2.0);
        rt.wheel(x, y, -240.0);
        rt.frame(1.0 / 60.0);
        rt.frame(1.0 / 60.0);
        let after = rt.presented("device-d00").expect("first row").0[1];
        assert!(after < before, "wheel down scrolls the list: {before} -> {after}");
    }

    #[test]
    fn menu_highlight_moves_off_a_disabled_item_after_a_data_update() {
        let mut state = loaded_state(vec![named_device("alpha", "Alpha", false, false)]);
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        state.menu_highlight = 1;
        assert!(MenuItem::ALL[1].enabled(&device("alpha")));
        let mut next = state.data.clone();
        next.devices = vec![named_device("alpha", "Alpha", true, false)];
        assert!(state.apply(next));
        let target = crate::modules::bluetooth::panel::device(&state, "alpha").unwrap();
        assert!(
            MenuItem::ALL[state.menu_highlight].enabled(target),
            "highlight {} is disabled after the device paired",
            state.menu_highlight
        );
    }

    #[test]
    fn prompt_can_be_answered_from_any_open_panel() {
        let (commands, rx) = provider::channel();
        let mut first = with_prompt(
            commands.clone(),
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::ConfirmPasskey(123456),
        );
        let mut second = with_prompt(
            commands,
            vec![named_device("alpha", "Alpha", false, false)],
            AgentPromptKind::ConfirmPasskey(123456),
        );
        let mut rt1 = render(std::mem::replace(&mut first, state()));
        let mut rt2 = render(std::mem::replace(&mut second, state()));
        assert!(rt1.presented("bluetooth-dialog").is_some());
        assert!(rt2.presented("bluetooth-dialog").is_some());
        click_key(&mut rt1, "bluetooth-prompt-accept");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::AnswerPrompt {
                id: 7,
                answer: PromptAnswer::Accept,
            }
        );
        rt1.update(|state, _| state.data.prompt = None);
        rt2.update(|state, _| state.data.prompt = None);
        rt1.frame(1.0 / 60.0);
        rt1.frame(1.0 / 60.0);
        rt2.frame(1.0 / 60.0);
        rt2.frame(1.0 / 60.0);
        assert!(rt1.presented("bluetooth-dialog").is_none());
        assert!(rt2.presented("bluetooth-dialog").is_none());
    }

    #[test]
    fn menu_arrow_keys_move_focus_with_the_highlight() {
        let state = loaded_state(vec![named_device("alpha", "Alpha", false, false)]);
        let mut rt = render(state);
        rt.update(|_, tx| tx.focus("device-alpha", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.menu.as_deref(), Some("alpha"));
        assert_eq!(
            rt.presented_focus_key(),
            Some("bluetooth-menu-connect"),
            "opening the menu focuses its highlighted first item"
        );

        rt.key(key_event(Key::Down));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.menu_highlight, 1);
        assert_eq!(
            rt.presented_focus_key(),
            Some("bluetooth-menu-pair"),
            "the arrow key moves actual focus with the highlight"
        );

        rt.key(key_event(Key::Up));
        rt.frame(1.0 / 60.0);
        assert_eq!(rt.state.menu_highlight, 0);
        assert_eq!(rt.presented_focus_key(), Some("bluetooth-menu-connect"));
    }

    #[test]
    fn turning_off_show_unnamed_clears_hidden_selection_menu_and_dialog() {
        let devices = vec![
            named_device("alpha", "Alpha", false, false),
            unnamed_device("mystery", "AA:BB:CC:DD:EE:FF"),
        ];
        let mut state = loaded_state(devices.clone());
        state.set_show_unnamed(true);
        state.selected = Some("mystery".to_owned());
        state.menu = Some("mystery".to_owned());
        state.set_show_unnamed(false);
        assert!(state.selected.is_none());
        assert!(state.menu.is_none());

        state.set_show_unnamed(true);
        state.selected = Some("mystery".to_owned());
        state.dialog = Dialog::Info("mystery".to_owned());
        state.set_show_unnamed(false);
        assert!(state.selected.is_none());
        assert_eq!(state.dialog, Dialog::None);

        // A named device stays selected when unnamed devices are hidden.
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        state.set_show_unnamed(true);
        state.set_show_unnamed(false);
        assert_eq!(state.selected.as_deref(), Some("alpha"));
        assert_eq!(state.menu.as_deref(), Some("alpha"));
    }

    #[test]
    fn show_unnamed_off_via_runtime_clears_hidden_selection() {
        let devices = vec![
            named_device("alpha", "Alpha", false, false),
            unnamed_device("mystery", "AA:BB:CC:DD:EE:FF"),
        ];
        let mut state = loaded_state(devices);
        state.show_unnamed = true;
        state.selected = Some("mystery".to_owned());
        let mut rt = render(state);
        assert!(rt.presented("device-mystery").is_some());
        click_key(&mut rt, "bluetooth-unnamed");
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.show_unnamed);
        assert!(
            rt.state.selected.is_none(),
            "turning unnamed devices off clears a hidden selection"
        );
        let tree = rt.accessibility_json().to_string();
        assert!(!tree.contains("device-mystery"), "{tree}");
        assert!(!tree.contains("AA:BB:CC:DD:EE:FF"), "{tree}");
    }

    #[test]
    fn menu_dispatches_disconnect_and_untrust() {
        let (commands, rx) = provider::channel();
        let mut target = named_device("alpha", "Alpha", true, true);
        target.trusted = true;
        let mut state = loaded_with(commands, vec![adapter(true)], vec![target]);
        state.selected = Some("alpha".to_owned());
        state.menu = Some("alpha".to_owned());
        let mut rt = render(state);
        click_key(&mut rt, "bluetooth-menu-connect");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::Disconnect("alpha".to_owned())
        );

        rt.update(|state, _| state.menu = Some("alpha".to_owned()));
        rt.frame(1.0 / 60.0);
        click_key(&mut rt, "bluetooth-menu-trust");
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SetTrusted {
                device: "alpha".to_owned(),
                trusted: false,
            }
        );
    }

    #[test]
    fn keyboard_only_adapter_picker_opens_focuses_and_selects() {
        let (commands, rx) = provider::channel();
        let first = adapter(true);
        let mut second = adapter(true);
        second.id = "/org/bluez/hci1".to_owned();
        second.alias = "Second Adapter".to_owned();
        let mut rt = render(loaded_with(commands, vec![first, second], Vec::new()));
        rt.update(|_, tx| tx.focus("bluetooth-adapter", true));
        rt.frame(1.0 / 60.0);
        rt.key(key_event(Key::Text(" ".to_owned())));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.adapter_open);
        assert_eq!(
            rt.presented_focus_key(),
            Some("bluetooth-adapter-option-0"),
            "opening the picker focuses the chosen adapter"
        );
        rt.key(key_event(Key::Enter));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            rx.try_recv().unwrap(),
            provider::Command::SelectAdapter("/org/bluez/hci0".to_owned())
        );
        assert!(!rt.state.adapter_open);
    }

    #[test]
    fn unavailable_panel_shows_the_backend_error_reason() {
        let mut state = state();
        state.data.available = false;
        state.data.error = Some("org.freedesktop.DBus.Error.ServiceUnknown".to_owned());
        let rt = render(state);
        let tree = rt.accessibility_json();
        let text = tree.to_string();
        assert!(text.contains("Bluetooth unavailable"), "{text}");
        assert!(
            text.contains("org.freedesktop.DBus.Error.ServiceUnknown"),
            "the backend reason is visible: {text}"
        );
        let banner = a11y_node(&tree, "bluetooth-error").expect("error banner");
        assert_eq!(banner["role"].as_str(), Some("alert"));
    }
}
