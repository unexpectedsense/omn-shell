//! The Bluetooth backend seam and its plain event/action types.
//!
//! The backend runs off the UI thread: it owns every D-Bus call, while the
//! provider consumes snapshots, events and action results. Tests drive the fake
//! backend instead of talking to BlueZ.

use std::sync::mpsc::Sender;

use crate::modules::bluetooth::service::agent::AgentHost;
use crate::modules::bluetooth::service::model::{
    ActionError, Adapter, AdapterId, Device, DeviceId,
};
use crate::modules::bluetooth::service::obex::ObexHost;

/// One writable `org.bluez.Adapter1` boolean property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AdapterProperty {
    Powered,
    Discoverable,
    Pairable,
}

/// One method call on `org.bluez.Device1`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceCall {
    Connect,
    Disconnect,
    Pair,
}

/// An asynchronous BlueZ change forwarded to the provider.
#[derive(Clone, Debug, PartialEq)]
pub enum BackendEvent {
    Adapter(Adapter),
    AdapterRemoved(AdapterId),
    Device(Device),
    DeviceRemoved(DeviceId),
    Battery {
        device: DeviceId,
        percentage: Option<u8>,
    },
    Error(String),
}

/// The initial managed-objects state read at start-up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub adapters: Vec<Adapter>,
    pub devices: Vec<Device>,
}

/// The seam between the provider and BlueZ (or a fake in tests).
pub trait Backend: Send + 'static {
    /// Installs signal delivery and returns the initial managed-objects
    /// snapshot read after the match rule is live, so the snapshot and the
    /// signal cache come from the same fetch with no lost-change window.
    fn subscribe(&mut self, events: Sender<BackendEvent>) -> Result<Snapshot, ActionError>;
    fn set_adapter_property(
        &mut self,
        adapter: &AdapterId,
        property: AdapterProperty,
        value: bool,
    ) -> Result<(), ActionError>;
    fn start_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError>;
    fn stop_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError>;
    fn device_call(&mut self, device: &DeviceId, call: DeviceCall) -> Result<(), ActionError>;
    fn set_trusted(&mut self, device: &DeviceId, trusted: bool) -> Result<(), ActionError>;
    fn remove_device(&mut self, adapter: &AdapterId, device: &DeviceId) -> Result<(), ActionError>;
    fn register_agent(&mut self, agent: AgentHost) -> Result<(), ActionError>;
    fn unregister_agent(&mut self) -> Result<(), ActionError>;
    fn register_obex_agent(&mut self, host: ObexHost) -> Result<(), ActionError>;
    fn unregister_obex_agent(&mut self) -> Result<(), ActionError>;
}
