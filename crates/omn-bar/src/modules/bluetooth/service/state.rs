//! The Bluetooth service state: adapters, devices, pending operations, errors
//! and the current pairing prompt.
//!
//! This is a pure state machine with no Rune or D-Bus dependencies. The
//! provider feeds it snapshot/event/action results and publishes its
//! [`PanelData`] snapshots to the panel overlays.

use crate::modules::bluetooth::service::agent::AgentPrompt;
use crate::modules::bluetooth::service::backend::{
    AdapterProperty, BackendEvent, DeviceCall, Snapshot,
};
use crate::modules::bluetooth::service::model::{
    ActionError, Adapter, AdapterId, Device, DeviceId, visible_devices,
};
use crate::modules::bluetooth::service::obex::{
    Transfer, TransferPrompt, TransferStatus,
};

/// The adapter flags before an optimistic change, kept so a failed backend
/// call can restore what the user saw instead of flipping the current value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterFlags {
    pub powered: bool,
    pub discovering: bool,
    pub discoverable: bool,
    pub pairable: bool,
}

/// One backend action prepared by [`ServiceState`] for the provider to run on
/// a worker thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    SetAdapterProperty {
        adapter: AdapterId,
        property: AdapterProperty,
        value: bool,
        previous: AdapterFlags,
    },
    StartDiscovery(AdapterId),
    StopDiscovery(AdapterId),
    DeviceCall {
        device: DeviceId,
        call: DeviceCall,
    },
    SetTrusted {
        device: DeviceId,
        trusted: bool,
    },
    RemoveDevice {
        adapter: AdapterId,
        device: DeviceId,
    },
}

/// Everything the panel draws, rebuilt from the service state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PanelData {
    pub adapters: Vec<Adapter>,
    pub selected_adapter: Option<AdapterId>,
    /// The selected adapter's devices, ordered paired first and filtered to it.
    pub devices: Vec<Device>,
    pub available: bool,
    pub error: Option<String>,
    pub prompt: Option<AgentPrompt>,
    pub transfer_prompt: Option<TransferPrompt>,
    pub transfers: Vec<Transfer>,
}

/// The provider's pure state.
#[derive(Clone, Debug, Default)]
pub struct ServiceState {
    adapters: Vec<Adapter>,
    devices: Vec<Device>,
    selected_adapter: Option<AdapterId>,
    error: Option<String>,
    prompt: Option<AgentPrompt>,
    transfer_prompt: Option<TransferPrompt>,
    transfers: Vec<Transfer>,
    available: bool,
}

impl ServiceState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies the initial or refreshed managed-objects snapshot.
    pub fn apply_snapshot(&mut self, snapshot: Result<Snapshot, ActionError>) {
        match snapshot {
            Ok(snapshot) => {
                self.available = true;
                self.error = None;
                self.prompt = None;
                self.adapters = snapshot.adapters;
                self.devices = snapshot.devices;
                let selected_ok = self
                    .selected_adapter
                    .as_ref()
                    .is_some_and(|id| self.adapters.iter().any(|adapter| &adapter.id == id));
                if !selected_ok {
                    self.selected_adapter = self.adapters.first().map(|adapter| adapter.id.clone());
                }
            }
            Err(err) => self.backend_unavailable(err),
        }
    }

    /// Marks BlueZ unavailable, clearing any stale list and pending prompt.
    pub fn backend_unavailable(&mut self, err: impl ToString) {
        self.available = false;
        self.error = Some(err.to_string());
        self.adapters.clear();
        self.devices.clear();
        self.selected_adapter = None;
        self.prompt = None;
        self.transfer_prompt = None;
    }

    /// Marks a non-fatal error (for example an agent registration failure).
    pub fn set_error(&mut self, message: impl Into<String>) {
        self.error = Some(message.into());
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    /// Applies one asynchronous BlueZ signal event.
    pub fn apply_event(&mut self, event: BackendEvent) {
        match event {
            BackendEvent::Adapter(adapter) => {
                match self
                    .adapters
                    .iter_mut()
                    .find(|existing| existing.id == adapter.id)
                {
                    Some(existing) => *existing = adapter,
                    None => self.adapters.push(adapter),
                }
                if self.selected_adapter.is_none() {
                    self.selected_adapter = self.adapters.first().map(|adapter| adapter.id.clone());
                }
            }
            BackendEvent::AdapterRemoved(id) => {
                let removed_devices: Vec<DeviceId> = self
                    .devices
                    .iter()
                    .filter(|device| device.adapter_id == id)
                    .map(|device| device.id.clone())
                    .collect();
                self.adapters.retain(|adapter| adapter.id != id);
                self.devices.retain(|device| device.adapter_id != id);
                if self
                    .prompt
                    .as_ref()
                    .is_some_and(|prompt| removed_devices.contains(&prompt.device))
                {
                    self.prompt = None;
                }
                if self.selected_adapter.as_deref() == Some(id.as_str()) {
                    self.selected_adapter = self.adapters.first().map(|adapter| adapter.id.clone());
                }
            }
            BackendEvent::Device(device) => {
                let existing = self
                    .devices
                    .iter()
                    .find(|stored| stored.id == device.id)
                    .cloned();
                let mut next = device;
                if let Some(existing) = existing {
                    next.connecting = existing.connecting && !next.connected;
                    next.pairing = existing.pairing && !next.paired;
                    if let Some(slot) =
                        self.devices.iter_mut().find(|stored| stored.id == next.id)
                    {
                        *slot = next;
                    }
                } else {
                    self.devices.push(next);
                }
            }
            BackendEvent::DeviceRemoved(id) => {
                self.devices.retain(|device| device.id != id);
                if self
                    .prompt
                    .as_ref()
                    .is_some_and(|prompt| prompt.device == id)
                {
                    self.prompt = None;
                }
            }
            BackendEvent::Battery { device, percentage } => {
                if let Some(stored) = self.devices.iter_mut().find(|stored| stored.id == device) {
                    stored.battery = percentage;
                }
            }
            BackendEvent::Error(message) => {
                self.error = Some(message);
                for device in &mut self.devices {
                    device.connecting = false;
                    device.pairing = false;
                }
            }
        }
    }

    /// The snapshot handed to the panel overlays.
    pub fn snapshot(&self) -> PanelData {
        let selected = self.selected_adapter.as_deref();
        let devices: Vec<Device> = match selected {
            Some(id) => self
                .devices
                .iter()
                .filter(|device| device.adapter_id == id)
                .cloned()
                .collect(),
            None => Vec::new(),
        };
        PanelData {
            adapters: self.adapters.clone(),
            selected_adapter: self.selected_adapter.clone(),
            devices: visible_devices(&devices, true),
            available: self.available,
            error: self.error.clone(),
            prompt: self.prompt.clone(),
            transfer_prompt: self.transfer_prompt.clone(),
            transfers: self.transfers.clone(),
        }
    }

    /// Selects an existing adapter; switching changes the visible devices.
    pub fn select_adapter(&mut self, id: AdapterId) -> bool {
        if self.adapters.iter().any(|adapter| adapter.id == id) {
            self.selected_adapter = Some(id);
            true
        } else {
            false
        }
    }

    fn selected_mut(&mut self) -> Option<&mut Adapter> {
        let selected = self.selected_adapter.as_deref()?;
        self.adapters
            .iter_mut()
            .find(|adapter| adapter.id == selected)
    }

    pub fn set_adapter_property(
        &mut self,
        property: AdapterProperty,
        value: bool,
    ) -> Option<Action> {
        let adapter_id = self.selected_adapter.clone()?;
        let adapter = self.selected_mut()?;
        let previous = AdapterFlags {
            powered: adapter.powered,
            discovering: adapter.discovering,
            discoverable: adapter.discoverable,
            pairable: adapter.pairable,
        };
        match property {
            AdapterProperty::Powered => {
                adapter.powered = value;
                if !value {
                    adapter.discovering = false;
                }
            }
            AdapterProperty::Discoverable => adapter.discoverable = value,
            AdapterProperty::Pairable => adapter.pairable = value,
        }
        Some(Action::SetAdapterProperty {
            adapter: adapter_id,
            property,
            value,
            previous,
        })
    }

    pub fn set_scanning(&mut self, scanning: bool) -> Option<Action> {
        let adapter_id = self.selected_adapter.clone()?;
        let adapter = self.selected_mut()?;
        adapter.discovering = scanning;
        Some(if scanning {
            Action::StartDiscovery(adapter_id)
        } else {
            Action::StopDiscovery(adapter_id)
        })
    }

    fn device_mut(&mut self, id: &DeviceId) -> Option<&mut Device> {
        self.devices.iter_mut().find(|device| &device.id == id)
    }

    pub fn connect(&mut self, device: &DeviceId) -> Option<Action> {
        let stored = self.device_mut(device)?;
        if stored.connected || stored.connecting {
            return None;
        }
        stored.connecting = true;
        Some(Action::DeviceCall {
            device: device.clone(),
            call: DeviceCall::Connect,
        })
    }

    pub fn disconnect(&mut self, device: &DeviceId) -> Option<Action> {
        let stored = self.device_mut(device)?;
        if !stored.connected {
            return None;
        }
        Some(Action::DeviceCall {
            device: device.clone(),
            call: DeviceCall::Disconnect,
        })
    }

    pub fn pair(&mut self, device: &DeviceId) -> Option<Action> {
        let stored = self.device_mut(device)?;
        if stored.paired || stored.pairing {
            return None;
        }
        stored.pairing = true;
        Some(Action::DeviceCall {
            device: device.clone(),
            call: DeviceCall::Pair,
        })
    }

    pub fn set_trusted(&mut self, device: &DeviceId, trusted: bool) -> Option<Action> {
        let stored = self.device_mut(device)?;
        stored.trusted = trusted;
        Some(Action::SetTrusted {
            device: device.clone(),
            trusted,
        })
    }

    pub fn remove_device(&mut self, device: &DeviceId) -> Option<Action> {
        let stored = self.devices.iter().find(|stored| &stored.id == device)?;
        Some(Action::RemoveDevice {
            adapter: stored.adapter_id.clone(),
            device: device.clone(),
        })
    }

    /// Records a prompt (or a display update) from the BlueZ agent.
    pub fn set_prompt(&mut self, prompt: AgentPrompt) {
        self.prompt = Some(prompt);
    }

    /// Clears the prompt when an answer for its id is accepted; returns whether
    /// it matched (late or duplicate answers are ignored).
    pub fn prompt_answered(&mut self, id: u64) -> bool {
        match &self.prompt {
            Some(prompt) if prompt.id == id => {
                self.prompt = None;
                true
            }
            _ => false,
        }
    }

    /// Clears a prompt canceled/released by BlueZ when the id matches; returns
    /// whether the published prompt changed.
    pub fn prompt_canceled(&mut self, id: u64) -> bool {
        self.prompt_answered(id)
    }

    /// Records an incoming OBEX push request.
    pub fn set_transfer_prompt(&mut self, prompt: TransferPrompt) {
        self.transfer_prompt = Some(prompt);
    }

    /// Takes the pending transfer prompt when answered; returns it for a
    /// matching id so an accepted push can start its progress row.
    pub fn take_transfer_prompt(&mut self, id: u64) -> Option<TransferPrompt> {
        match &self.transfer_prompt {
            Some(prompt) if prompt.id == id => self.transfer_prompt.take(),
            _ => None,
        }
    }

    /// Clears a transfer prompt canceled by obexd/disconnect when the id matches.
    pub fn transfer_prompt_canceled(&mut self, id: u64) -> bool {
        self.take_transfer_prompt(id).is_some()
    }

    /// Creates the progress row for an accepted transfer.
    pub fn transfer_queued(&mut self, prompt: &TransferPrompt) {
        if self.transfers.iter().any(|t| t.transfer == prompt.transfer) {
            return;
        }
        if self.transfers.len() >= 20 {
            self.transfers.remove(0);
        }
        self.transfers.push(Transfer {
            transfer: prompt.transfer.clone(),
            address: prompt.address.clone(),
            filename: prompt.filename.clone(),
            size: prompt.size,
            transferred: 0,
            status: TransferStatus::Queued,
            destination: None,
        });
    }

    /// Applies one Transfer1 progress update, inserting an unseen transfer.
    pub fn transfer_progress(&mut self, next: Transfer) {
        if let Some(existing) = self
            .transfers
            .iter_mut()
            .find(|transfer| transfer.transfer == next.transfer)
        {
            *existing = next;
        } else {
            if self.transfers.len() >= 20 {
                self.transfers.remove(0);
            }
            self.transfers.push(next);
        }
    }

    /// Marks an active transfer as canceled locally.
    pub fn cancel_transfer(&mut self, path: &str) -> bool {
        let Some(transfer) = self
            .transfers
            .iter_mut()
            .find(|transfer| transfer.transfer == path)
        else {
            return false;
        };
        if transfer.status.is_terminal() {
            return false;
        }
        transfer.status = TransferStatus::Canceled;
        true
    }

    /// Removes a finished transfer row.
    pub fn dismiss_transfer(&mut self, path: &str) -> bool {
        let before = self.transfers.len();
        self.transfers.retain(|transfer| transfer.transfer != path);
        before != self.transfers.len()
    }

    /// Clears an error after a backend action succeeded.
    pub fn action_succeeded(&mut self, _action: &Action) {
        self.error = None;
    }

    /// Records a failed backend action, clears its pending flag, reverts its
    /// optimistic change and drops a prompt for the failed pairing.
    pub fn action_failed(&mut self, action: &Action, error: ActionError) {
        self.error = Some(error.to_string());
        match action {
            Action::SetAdapterProperty {
                adapter, previous, ..
            } => {
                if let Some(stored) = self
                    .adapters
                    .iter_mut()
                    .find(|stored| &stored.id == adapter)
                {
                    stored.powered = previous.powered;
                    stored.discovering = previous.discovering;
                    stored.discoverable = previous.discoverable;
                    stored.pairable = previous.pairable;
                }
            }
            Action::StartDiscovery(adapter) => {
                if let Some(stored) = self
                    .adapters
                    .iter_mut()
                    .find(|stored| &stored.id == adapter)
                {
                    stored.discovering = false;
                }
            }
            Action::StopDiscovery(adapter) => {
                if let Some(stored) = self
                    .adapters
                    .iter_mut()
                    .find(|stored| &stored.id == adapter)
                {
                    stored.discovering = true;
                }
            }
            Action::DeviceCall { device, call } => match call {
                DeviceCall::Connect | DeviceCall::Disconnect => {
                    if let Some(stored) = self.device_mut(device) {
                        stored.connecting = false;
                    }
                }
                DeviceCall::Pair => {
                    if let Some(stored) = self.device_mut(device) {
                        stored.pairing = false;
                    }
                    if self
                        .prompt
                        .as_ref()
                        .is_some_and(|prompt| &prompt.device == device)
                    {
                        self.prompt = None;
                    }
                }
            },
            Action::SetTrusted { device, trusted } => {
                if let Some(stored) = self.device_mut(device) {
                    stored.trusted = !trusted;
                }
            }
            Action::RemoveDevice { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::bluetooth::service::agent::{AgentPrompt, AgentPromptKind};
    use crate::modules::bluetooth::service::backend::{
        AdapterProperty, BackendEvent, DeviceCall, Snapshot,
    };
    use crate::modules::bluetooth::service::model::{
        ActionError, Adapter, Device, DeviceKind,
    };

    const ADAPTER0: &str = "/org/bluez/hci0";
    const ADAPTER1: &str = "/org/bluez/hci1";

    fn adapter(id: &str, powered: bool) -> Adapter {
        Adapter {
            id: id.to_owned(),
            name: "host".to_owned(),
            alias: "Host".to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered,
            discovering: false,
            discoverable: false,
            pairable: false,
        }
    }

    fn device(
        id: &str,
        adapter_id: &str,
        name: Option<&str>,
        paired: bool,
        connected: bool,
    ) -> Device {
        Device {
            id: id.to_owned(),
            adapter_id: adapter_id.to_owned(),
            name: name.map(str::to_owned),
            alias: None,
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Headphones,
            connected,
            paired,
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

    fn loaded() -> (ServiceState, Device, Device) {
        let mut state = ServiceState::new();
        let alpha = device(
            "/org/bluez/hci0/dev_01",
            ADAPTER0,
            Some("Alpha"),
            true,
            false,
        );
        let zulu = device(
            "/org/bluez/hci0/dev_02",
            ADAPTER0,
            Some("Zulu"),
            false,
            false,
        );
        let other = device(
            "/org/bluez/hci1/dev_03",
            ADAPTER1,
            Some("Other"),
            false,
            false,
        );
        state.apply_snapshot(Ok(Snapshot {
            adapters: vec![adapter(ADAPTER0, true), adapter(ADAPTER1, false)],
            devices: vec![zulu.clone(), alpha.clone(), other],
        }));
        (state, alpha, zulu)
    }

    #[test]
    fn snapshot_filters_to_the_selected_adapter_and_orders_paired_first() {
        let (mut state, alpha, zulu) = loaded();
        let data = state.snapshot();
        assert!(data.available);
        assert_eq!(data.selected_adapter.as_deref(), Some(ADAPTER0));
        assert_eq!(data.adapters.len(), 2);
        let ids: Vec<&str> = data.devices.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec![alpha.id.as_str(), zulu.id.as_str()]);

        assert!(state.select_adapter(ADAPTER1.to_owned()));
        let data = state.snapshot();
        assert_eq!(data.selected_adapter.as_deref(), Some(ADAPTER1));
        let ids: Vec<&str> = data.devices.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["/org/bluez/hci1/dev_03"]);

        assert!(!state.select_adapter("/org/bluez/hci9".to_owned()));
        assert_eq!(state.snapshot().selected_adapter.as_deref(), Some(ADAPTER1));

        state.apply_event(BackendEvent::AdapterRemoved(ADAPTER1.to_owned()));
        let data = state.snapshot();
        assert_eq!(data.selected_adapter.as_deref(), Some(ADAPTER0));
        assert_eq!(data.adapters.len(), 1);
        assert!(data.devices.iter().all(|d| d.adapter_id == ADAPTER0));
    }

    #[test]
    fn toggles_update_adapter_flags_and_return_the_backend_action() {
        let mut state = ServiceState::new();
        state.apply_snapshot(Ok(Snapshot {
            adapters: vec![adapter(ADAPTER0, false)],
            devices: vec![],
        }));
        let initial = AdapterFlags {
            powered: false,
            discovering: false,
            discoverable: false,
            pairable: false,
        };

        assert_eq!(
            state.set_adapter_property(AdapterProperty::Powered, true),
            Some(Action::SetAdapterProperty {
                adapter: ADAPTER0.to_owned(),
                property: AdapterProperty::Powered,
                value: true,
                previous: initial.clone(),
            })
        );
        assert!(state.snapshot().adapters[0].powered);

        assert_eq!(
            state.set_adapter_property(AdapterProperty::Discoverable, true),
            Some(Action::SetAdapterProperty {
                adapter: ADAPTER0.to_owned(),
                property: AdapterProperty::Discoverable,
                value: true,
                previous: AdapterFlags {
                    powered: true,
                    discovering: false,
                    discoverable: false,
                    pairable: false,
                },
            })
        );
        assert!(state.snapshot().adapters[0].discoverable);

        assert_eq!(
            state.set_adapter_property(AdapterProperty::Pairable, true),
            Some(Action::SetAdapterProperty {
                adapter: ADAPTER0.to_owned(),
                property: AdapterProperty::Pairable,
                value: true,
                previous: AdapterFlags {
                    powered: true,
                    discovering: false,
                    discoverable: true,
                    pairable: false,
                },
            })
        );
        assert!(state.snapshot().adapters[0].pairable);

        assert_eq!(
            state.set_scanning(true),
            Some(Action::StartDiscovery(ADAPTER0.to_owned()))
        );
        assert!(state.snapshot().adapters[0].discovering);
        assert_eq!(
            state.set_scanning(false),
            Some(Action::StopDiscovery(ADAPTER0.to_owned()))
        );
        assert!(!state.snapshot().adapters[0].discovering);

        let mut empty = ServiceState::new();
        assert_eq!(
            empty.set_adapter_property(AdapterProperty::Powered, true),
            None
        );
        assert_eq!(empty.set_scanning(true), None);
    }

    #[test]
    fn connect_sets_connecting_and_clears_on_connected_event_or_error() {
        let (mut state, _alpha, zulu) = loaded();
        assert_eq!(
            state.connect(&zulu.id),
            Some(Action::DeviceCall {
                device: zulu.id.clone(),
                call: DeviceCall::Connect,
            })
        );
        let data = state.snapshot();
        assert!(
            data.devices
                .iter()
                .find(|d| d.id == zulu.id)
                .is_some_and(|d| d.connecting)
        );

        let mut connected = zulu.clone();
        connected.connected = true;
        state.apply_event(BackendEvent::Device(connected.clone()));
        let data = state.snapshot();
        let stored = data.devices.iter().find(|d| d.id == zulu.id).unwrap();
        assert!(stored.connected);
        assert!(!stored.connecting);
        assert_eq!(state.connect(&connected.id), None, "already connected");

        let other = device(
            "/org/bluez/hci0/dev_04",
            ADAPTER0,
            Some("Mouse"),
            false,
            false,
        );
        state.apply_event(BackendEvent::Device(other.clone()));
        assert!(state.connect(&other.id).is_some());
        assert!(state.snapshot().devices.iter().any(|d| d.connecting));
        state.apply_event(BackendEvent::Error(
            "org.bluez.Error.Failed: down".to_owned(),
        ));
        let data = state.snapshot();
        assert!(
            data.error
                .as_deref()
                .is_some_and(|message| message.contains("down"))
        );
        assert!(data.devices.iter().all(|d| !d.connecting && !d.pairing));
    }

    #[test]
    fn pair_sets_pairing_and_prompt_roundtrips() {
        let (mut state, _alpha, zulu) = loaded();
        assert_eq!(
            state.pair(&zulu.id),
            Some(Action::DeviceCall {
                device: zulu.id.clone(),
                call: DeviceCall::Pair,
            })
        );
        assert!(
            state
                .snapshot()
                .devices
                .iter()
                .find(|d| d.id == zulu.id)
                .is_some_and(|d| d.pairing)
        );
        assert_eq!(state.pair(&zulu.id), None, "already pairing");

        let mut paired = zulu.clone();
        paired.paired = true;
        state.apply_event(BackendEvent::Device(paired));
        let data = state.snapshot();
        let stored = data.devices.iter().find(|d| d.id == zulu.id).unwrap();
        assert!(stored.paired);
        assert!(!stored.pairing);

        let prompt = AgentPrompt {
            id: 5,
            device: zulu.id.clone(),
            kind: AgentPromptKind::RequestPinCode,
        };
        state.set_prompt(prompt.clone());
        assert_eq!(state.snapshot().prompt.as_ref(), Some(&prompt));
        assert!(!state.prompt_answered(4));
        assert!(state.snapshot().prompt.is_some());
        assert!(state.prompt_answered(5));
        assert!(state.snapshot().prompt.is_none());
        assert!(!state.prompt_answered(5), "a duplicate answer is ignored");
        state.set_prompt(prompt.clone());
        assert!(!state.prompt_canceled(4), "a stale cancellation is ignored");
        assert!(state.snapshot().prompt.is_some());
        assert!(state.prompt_canceled(5));
        assert!(state.snapshot().prompt.is_none());

        let display = AgentPrompt {
            id: 6,
            device: zulu.id.clone(),
            kind: AgentPromptKind::DisplayPasskey {
                passkey: 123456,
                entered: 0,
            },
        };
        state.set_prompt(display);
        let updated = AgentPrompt {
            id: 6,
            device: zulu.id.clone(),
            kind: AgentPromptKind::DisplayPasskey {
                passkey: 123456,
                entered: 3,
            },
        };
        state.set_prompt(updated.clone());
        assert_eq!(state.snapshot().prompt, Some(updated));

        state.apply_event(BackendEvent::DeviceRemoved(zulu.id.clone()));
        assert!(state.snapshot().prompt.is_none(), "removal clears its prompt");
    }

    #[test]
    fn trust_and_remove_dispatch_and_failures_clear_pending_state() {
        let (mut state, _alpha, zulu) = loaded();
        let trust = Action::SetTrusted {
            device: zulu.id.clone(),
            trusted: true,
        };
        assert_eq!(state.set_trusted(&zulu.id, true), Some(trust.clone()));
        assert!(
            state
                .snapshot()
                .devices
                .iter()
                .any(|d| d.id == zulu.id && d.trusted)
        );
        state.action_failed(&trust, ActionError::new("nope"));
        let data = state.snapshot();
        assert_eq!(data.error.as_deref(), Some("nope"));
        assert!(
            !data
                .devices
                .iter()
                .find(|d| d.id == zulu.id)
                .is_some_and(|d| d.trusted),
            "a failed trust reverts the optimistic flag"
        );
        state.action_succeeded(&trust);
        assert!(state.snapshot().error.is_none());

        let remove = state.remove_device(&zulu.id).unwrap();
        assert_eq!(
            remove,
            Action::RemoveDevice {
                adapter: ADAPTER0.to_owned(),
                device: zulu.id.clone(),
            }
        );
        state.apply_event(BackendEvent::DeviceRemoved(zulu.id.clone()));
        assert!(state.snapshot().devices.iter().all(|d| d.id != zulu.id));
    }

    #[test]
    fn action_failure_clears_the_targeted_pending_flag_and_prompt() {
        let (mut state, alpha, zulu) = loaded();
        let pair_action = state.pair(&zulu.id).unwrap();
        let prompt = AgentPrompt {
            id: 9,
            device: zulu.id.clone(),
            kind: AgentPromptKind::RequestPasskey,
        };
        state.set_prompt(prompt);
        state.action_failed(&pair_action, ActionError::new("canceled"));
        let data = state.snapshot();
        let stored = data.devices.iter().find(|d| d.id == zulu.id).unwrap();
        assert!(!stored.pairing);
        assert!(data.prompt.is_none());
        assert_eq!(data.error.as_deref(), Some("canceled"));
        assert!(
            data.devices.iter().any(|d| d.id == alpha.id),
            "unrelated devices remain"
        );
    }

    #[test]
    fn backend_unavailable_sets_available_false_and_error() {
        let (mut state, _alpha, _zulu) = loaded();
        assert!(state.snapshot().available);
        state.apply_snapshot(Err(ActionError::new(
            "org.freedesktop.DBus.Error.ServiceUnknown",
        )));
        let data = state.snapshot();
        assert!(!data.available);
        assert!(
            data.error
                .as_deref()
                .is_some_and(|message| message.contains("ServiceUnknown"))
        );
        assert!(data.adapters.is_empty());
        assert!(data.devices.is_empty());
        assert!(data.selected_adapter.is_none());
        assert!(data.prompt.is_none());
        state.dismiss_error();
        assert!(state.snapshot().error.is_none());

        let (mut recovered, _alpha, _zulu) = loaded();
        recovered.backend_unavailable("gone");
        assert!(!recovered.snapshot().available);
        assert_eq!(recovered.snapshot().error.as_deref(), Some("gone"));
    }

    #[test]
    fn failed_power_off_restores_prior_powered_and_discovering_flags() {
        let mut state = ServiceState::new();
        let mut on = adapter(ADAPTER0, true);
        on.discovering = true;
        state.apply_snapshot(Ok(Snapshot {
            adapters: vec![on],
            devices: vec![],
        }));

        let action = state
            .set_adapter_property(AdapterProperty::Powered, false)
            .expect("powered action");
        let before = state.snapshot();
        assert!(!before.adapters[0].powered);
        assert!(!before.adapters[0].discovering, "power-off clears discovering");

        state.action_failed(&action, ActionError::new("power off failed"));
        let after = state.snapshot();
        assert!(after.adapters[0].powered, "powered restores to its prior value");
        assert!(
            after.adapters[0].discovering,
            "discovering is restored instead of staying cleared"
        );
        assert_eq!(after.error.as_deref(), Some("power off failed"));
    }

    #[test]
    fn no_selected_adapter_means_no_devices_are_returned() {
        let mut state = ServiceState::new();
        state.apply_snapshot(Ok(Snapshot {
            adapters: vec![],
            devices: vec![device(
                "/org/bluez/hci0/dev_01",
                ADAPTER0,
                Some("Orphan"),
                false,
                false,
            )],
        }));
        assert!(state.snapshot().selected_adapter.is_none());
        assert!(
            state.snapshot().devices.is_empty(),
            "devices are strictly filtered to the selected adapter, never shown unfiltered"
        );
    }

    fn transfer_prompt(id: u64) -> TransferPrompt {
        TransferPrompt {
            id,
            transfer: "/org/bluez/obex/server/session0/transfer0".to_owned(),
            address: "50:2F:BB:15:96:DD".to_owned(),
            filename: "photo.jpg".to_owned(),
            size: Some(100),
        }
    }

    #[test]
    fn obex_prompts_accept_progress_cancel_and_dismiss() {
        let mut state = ServiceState::new();
        let prompt = transfer_prompt(1);
        state.set_transfer_prompt(prompt.clone());
        assert_eq!(state.snapshot().transfer_prompt, Some(prompt.clone()));
        assert_eq!(state.take_transfer_prompt(99), None, "only the matching id is taken");
        assert_eq!(state.take_transfer_prompt(1), Some(prompt.clone()));
        assert!(state.snapshot().transfer_prompt.is_none());

        state.transfer_queued(&prompt);
        let data = state.snapshot();
        assert_eq!(data.transfers.len(), 1);
        assert_eq!(data.transfers[0].status, TransferStatus::Queued);

        let active = Transfer {
            transfer: prompt.transfer.clone(),
            address: prompt.address.clone(),
            filename: prompt.filename.clone(),
            size: Some(100),
            transferred: 50,
            status: TransferStatus::Active,
            destination: None,
        };
        state.transfer_progress(active.clone());
        assert_eq!(state.snapshot().transfers[0], active);
        assert!(state.cancel_transfer(&prompt.transfer));
        assert_eq!(state.snapshot().transfers[0].status, TransferStatus::Canceled);
        assert!(!state.cancel_transfer(&prompt.transfer), "terminal rows are not canceled again");
        assert!(state.dismiss_transfer(&prompt.transfer));
        assert!(!state.dismiss_transfer(&prompt.transfer));
        assert!(state.snapshot().transfers.is_empty());
    }

    #[test]
    fn canceled_obex_request_clears_only_its_prompt() {
        let mut state = ServiceState::new();
        state.set_transfer_prompt(transfer_prompt(3));
        assert!(!state.transfer_prompt_canceled(4));
        assert!(state.snapshot().transfer_prompt.is_some());
        assert!(state.transfer_prompt_canceled(3));
        assert!(state.snapshot().transfer_prompt.is_none());
    }
}
