//! The scripted fake backend used by service and provider tests.
//!
//! `FakeBackend` owns an `Arc<Mutex<..>>` so a `FakeHandle` can keep injecting
//! events and inspecting calls after the backend has been boxed into a provider.

use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

use crate::modules::bluetooth::service::agent::AgentHost;
use crate::modules::bluetooth::service::backend::{
    AdapterProperty, Backend, BackendEvent, DeviceCall, Snapshot,
};
use crate::modules::bluetooth::service::model::{ActionError, AdapterId, DeviceId};
use crate::modules::bluetooth::service::obex::ObexHost;

/// One call recorded by the fake, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FakeCall {
    Subscribe,
    SetAdapterProperty {
        adapter: AdapterId,
        property: AdapterProperty,
        value: bool,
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
    RegisterAgent,
    UnregisterAgent,
    RegisterObexAgent,
    UnregisterObexAgent,
}

#[derive(Default)]
struct FakeInner {
    snapshot: Snapshot,
    snapshot_error: Option<ActionError>,
    subscribe_error: Option<ActionError>,
    events: Vec<BackendEvent>,
    sender: Option<Sender<BackendEvent>>,
    action_error: Option<ActionError>,
    calls: Vec<FakeCall>,
}

impl FakeInner {
    fn record(&mut self, call: FakeCall) -> Result<(), ActionError> {
        self.calls.push(call);
        match &self.action_error {
            Some(err) => Err(err.clone()),
            None => Ok(()),
        }
    }
}

/// A cloneable handle to a `FakeBackend`'s script and call log.
#[derive(Clone)]
pub struct FakeHandle {
    inner: Arc<Mutex<FakeInner>>,
}

impl FakeHandle {
    fn lock(&self) -> MutexGuard<'_, FakeInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.lock().calls.clone()
    }

    /// Queues an event for the next subscriber, or sends it immediately when subscribed.
    pub fn send_event(&self, event: BackendEvent) {
        let mut inner = self.lock();
        if let Some(sender) = &inner.sender {
            let _sent = sender.send(event);
        } else {
            inner.events.push(event);
        }
    }

    pub fn set_action_error(&self, message: impl Into<String>) {
        self.lock().action_error = Some(ActionError::new(message));
    }

    pub fn clear_action_failure(&self) {
        self.lock().action_error = None;
    }
}

/// A scripted `Backend` for tests; no test talks to real BlueZ.
#[derive(Clone)]
pub struct FakeBackend {
    inner: Arc<Mutex<FakeInner>>,
}

impl Default for FakeBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl FakeBackend {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(FakeInner::default())),
        }
    }

    pub fn with_snapshot(snapshot: Snapshot) -> Self {
        Self {
            inner: Arc::new(Mutex::new(FakeInner {
                snapshot,
                ..FakeInner::default()
            })),
        }
    }

    pub fn handle(&self) -> FakeHandle {
        FakeHandle {
            inner: self.inner.clone(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, FakeInner> {
        self.inner
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    pub fn set_snapshot(&mut self, snapshot: Snapshot) {
        self.lock().snapshot = snapshot;
    }

    pub fn set_events(&mut self, events: Vec<BackendEvent>) {
        self.lock().events = events;
    }

    pub fn fail_snapshot(&mut self, message: impl Into<String>) {
        self.lock().snapshot_error = Some(ActionError::new(message));
    }

    pub fn clear_snapshot_failure(&mut self) {
        self.lock().snapshot_error = None;
    }

    pub fn fail_subscribe(&mut self, message: impl Into<String>) {
        self.lock().subscribe_error = Some(ActionError::new(message));
    }

    pub fn fail_actions(&mut self, message: impl Into<String>) {
        self.lock().action_error = Some(ActionError::new(message));
    }

    pub fn clear_action_failure(&mut self) {
        self.lock().action_error = None;
    }

    pub fn calls(&self) -> Vec<FakeCall> {
        self.lock().calls.clone()
    }
}

impl Backend for FakeBackend {
    fn subscribe(&mut self, events: Sender<BackendEvent>) -> Result<Snapshot, ActionError> {
        let mut inner = self.lock();
        inner.calls.push(FakeCall::Subscribe);
        if let Some(err) = &inner.subscribe_error {
            return Err(err.clone());
        }
        if let Some(err) = &inner.snapshot_error {
            return Err(err.clone());
        }
        inner.sender = Some(events.clone());
        let snapshot = inner.snapshot.clone();
        let queued: Vec<BackendEvent> = inner.events.drain(..).collect();
        drop(inner);
        for event in queued {
            let _sent = events.send(event);
        }
        Ok(snapshot)
    }

    fn set_adapter_property(
        &mut self,
        adapter: &AdapterId,
        property: AdapterProperty,
        value: bool,
    ) -> Result<(), ActionError> {
        self.lock().record(FakeCall::SetAdapterProperty {
            adapter: adapter.clone(),
            property,
            value,
        })
    }

    fn start_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError> {
        self.lock()
            .record(FakeCall::StartDiscovery(adapter.clone()))
    }

    fn stop_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError> {
        self.lock().record(FakeCall::StopDiscovery(adapter.clone()))
    }

    fn device_call(&mut self, device: &DeviceId, call: DeviceCall) -> Result<(), ActionError> {
        self.lock().record(FakeCall::DeviceCall {
            device: device.clone(),
            call,
        })
    }

    fn set_trusted(&mut self, device: &DeviceId, trusted: bool) -> Result<(), ActionError> {
        self.lock().record(FakeCall::SetTrusted {
            device: device.clone(),
            trusted,
        })
    }

    fn remove_device(&mut self, adapter: &AdapterId, device: &DeviceId) -> Result<(), ActionError> {
        self.lock().record(FakeCall::RemoveDevice {
            adapter: adapter.clone(),
            device: device.clone(),
        })
    }

    fn register_agent(&mut self, _agent: AgentHost) -> Result<(), ActionError> {
        self.lock().record(FakeCall::RegisterAgent)
    }

    fn unregister_agent(&mut self) -> Result<(), ActionError> {
        self.lock().record(FakeCall::UnregisterAgent)
    }

    fn register_obex_agent(&mut self, _host: ObexHost) -> Result<(), ActionError> {
        self.lock().record(FakeCall::RegisterObexAgent)
    }

    fn unregister_obex_agent(&mut self) -> Result<(), ActionError> {
        self.lock().record(FakeCall::UnregisterObexAgent)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::modules::bluetooth::service::backend::*;
    use crate::modules::bluetooth::service::model::*;

    fn adapter() -> Adapter {
        Adapter {
            id: "/org/bluez/hci0".to_owned(),
            name: "host".to_owned(),
            alias: "Host".to_owned(),
            address: "AA:BB:CC:DD:EE:FF".to_owned(),
            powered: true,
            discovering: false,
            discoverable: true,
            pairable: false,
        }
    }

    fn device() -> Device {
        Device {
            id: "/org/bluez/hci0/dev_11".to_owned(),
            adapter_id: "/org/bluez/hci0".to_owned(),
            name: Some("Headphones".to_owned()),
            alias: None,
            address: "11:22:33:44:55:66".to_owned(),
            kind: DeviceKind::Headphones,
            connected: false,
            paired: true,
            bonded: false,
            trusted: false,
            blocked: false,
            legacy_pairing: false,
            rssi: None,
            battery: Some(80),
            uuids: Vec::new(),
            connecting: false,
            pairing: false,
        }
    }

    #[test]
    fn subscribe_returns_the_scripted_snapshot_and_can_fail() {
        let mut fake = FakeBackend::new();
        let (tx, _rx) = mpsc::channel();
        assert_eq!(fake.subscribe(tx).unwrap(), Snapshot::default());

        let snapshot = Snapshot {
            adapters: vec![adapter()],
            devices: vec![device()],
        };
        fake.set_snapshot(snapshot.clone());
        let (tx, _rx) = mpsc::channel();
        assert_eq!(fake.subscribe(tx).unwrap(), snapshot);

        fake.fail_snapshot("system bus unavailable");
        let (tx, _rx) = mpsc::channel();
        let err = fake.subscribe(tx).unwrap_err();
        assert_eq!(err.to_string(), "system bus unavailable");

        fake.clear_snapshot_failure();
        let (tx, _rx) = mpsc::channel();
        assert_eq!(fake.subscribe(tx).unwrap(), snapshot);
        assert_eq!(
            fake.calls(),
            vec![
                FakeCall::Subscribe,
                FakeCall::Subscribe,
                FakeCall::Subscribe,
                FakeCall::Subscribe,
            ]
        );
    }

    #[test]
    fn subscribe_delivers_scripted_and_live_events() {
        let mut fake = FakeBackend::new();
        let handle = fake.handle();
        let scripted = BackendEvent::Adapter(adapter());
        fake.set_events(vec![scripted.clone()]);

        let (tx, rx) = mpsc::channel();
        let snapshot = fake.subscribe(tx).unwrap();
        assert_eq!(snapshot, Snapshot::default());
        assert_eq!(rx.try_recv().unwrap(), scripted);

        let live = BackendEvent::DeviceRemoved("/org/bluez/hci0/dev_11".to_owned());
        handle.send_event(live.clone());
        assert_eq!(rx.try_recv().unwrap(), live);

        assert_eq!(fake.calls(), vec![FakeCall::Subscribe]);
    }

    #[test]
    fn subscribe_failure_is_scripted() {
        let mut fake = FakeBackend::new();
        fake.fail_subscribe("no match rule");
        let (tx, _rx) = mpsc::channel();
        let err = fake.subscribe(tx).unwrap_err();
        assert_eq!(err.to_string(), "no match rule");
        assert_eq!(fake.calls(), vec![FakeCall::Subscribe]);
    }

    #[test]
    fn actions_record_calls_and_return_configured_failure() {
        let mut fake = FakeBackend::new();
        let handle = fake.handle();
        let adapter_id = "/org/bluez/hci0".to_owned();
        let device_id = "/org/bluez/hci0/dev_11".to_owned();

        fake.set_adapter_property(&adapter_id, AdapterProperty::Powered, true)
            .unwrap();
        fake.start_discovery(&adapter_id).unwrap();
        fake.stop_discovery(&adapter_id).unwrap();
        fake.device_call(&device_id, DeviceCall::Connect).unwrap();
        fake.set_trusted(&device_id, true).unwrap();
        fake.remove_device(&adapter_id, &device_id).unwrap();

        fake.fail_actions("org.bluez.Error.Failed: nope");
        let err = fake
            .set_adapter_property(&adapter_id, AdapterProperty::Pairable, false)
            .unwrap_err();
        assert_eq!(err.to_string(), "org.bluez.Error.Failed: nope");
        assert!(fake.start_discovery(&adapter_id).is_err());

        handle.clear_action_failure();
        fake.stop_discovery(&adapter_id).unwrap();

        assert!(fake.calls().contains(&FakeCall::SetAdapterProperty {
            adapter: adapter_id.clone(),
            property: AdapterProperty::Powered,
            value: true,
        }));
        assert!(fake.calls().contains(&FakeCall::DeviceCall {
            device: device_id.clone(),
            call: DeviceCall::Connect,
        }));
        assert!(fake.calls().contains(&FakeCall::SetTrusted {
            device: device_id.clone(),
            trusted: true,
        }));
        assert!(fake.calls().contains(&FakeCall::RemoveDevice {
            adapter: adapter_id.clone(),
            device: device_id,
        }));
    }
}
