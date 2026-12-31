//! Pure BlueZ property-map decoding and the blocking zbus backend.
//!
//! The decoding functions are pure so tests can drive synthetic `OwnedValue`
//! maps; `Bluez` wires them to the system bus, one owned proxy per call and one
//! signal thread forwarding `BackendEvent`s.

use std::collections::HashMap;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, MutexGuard};

use zbus::MatchRule;
use zbus::blocking::{Connection, MessageIterator, Proxy};
use zbus::message::Type;
use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue};

use crate::modules::bluetooth::service::agent::{
    AGENT_CAPABILITY, AGENT_MANAGER_IFACE, AGENT_MANAGER_PATH, AGENT_PATH, AgentHost,
};
use crate::modules::bluetooth::service::obex::{
    OBEX_AGENT_PATH, OBEX_MANAGER_IFACE, OBEX_MANAGER_PATH, OBEX_SERVICE, ObexHost,
};
use crate::modules::bluetooth::service::backend::{
    AdapterProperty, Backend, BackendEvent, DeviceCall, Snapshot,
};
use crate::modules::bluetooth::service::model::{
    ActionError, Adapter, AdapterId, Device, DeviceId, DeviceKind,
};
use crate::modules::bluetooth::service::signals::SignalState;

pub(crate) const BLUEZ_NAME: &str = "org.bluez";
pub(crate) const ROOT_PATH: &str = "/";
pub(crate) const OBJECT_MANAGER_IFACE: &str = "org.freedesktop.DBus.ObjectManager";
pub(crate) const ADAPTER_IFACE: &str = "org.bluez.Adapter1";
pub(crate) const DEVICE_IFACE: &str = "org.bluez.Device1";
pub(crate) const BATTERY_IFACE: &str = "org.bluez.Battery1";

pub(crate) type PropertyMap = HashMap<String, OwnedValue>;
pub(crate) type InterfaceMap = HashMap<String, PropertyMap>;
pub(crate) type ManagedObjects = HashMap<OwnedObjectPath, InterfaceMap>;

fn to_error(err: impl std::fmt::Display) -> ActionError {
    ActionError::new(err.to_string())
}

pub(crate) fn validate_object_path(path: &str) -> Result<(), ActionError> {
    if path.starts_with("/org/bluez/") && path.len() > "/org/bluez/".len() {
        Ok(())
    } else {
        Err(ActionError::new(format!(
            "invalid BlueZ object path: {path}"
        )))
    }
}

fn validate_adapter_path(path: &str) -> Result<(), ActionError> {
    validate_object_path(path)?;
    if path.contains("/dev_") {
        return Err(ActionError::new(format!(
            "not a BlueZ adapter path: {path}"
        )));
    }
    Ok(())
}

pub(crate) fn adapter_id_of(path: &str) -> Result<AdapterId, ActionError> {
    validate_object_path(path)?;
    let Some((parent, leaf)) = path.rsplit_once('/') else {
        return Err(ActionError::new(format!("not a BlueZ device path: {path}")));
    };
    if !leaf.starts_with("dev_") || !parent.starts_with("/org/bluez/") {
        return Err(ActionError::new(format!("not a BlueZ device path: {path}")));
    }
    Ok(parent.to_owned())
}

fn clone_value(props: &PropertyMap, key: &str) -> Result<Option<OwnedValue>, ActionError> {
    match props.get(key) {
        Some(value) => value
            .try_clone()
            .map(Some)
            .map_err(|err| ActionError::new(format!("{key}: {err}"))),
        None => Ok(None),
    }
}

fn opt_string(props: &PropertyMap, key: &str) -> Result<Option<String>, ActionError> {
    let Some(value) = clone_value(props, key)? else {
        return Ok(None);
    };
    String::try_from(value)
        .map(Some)
        .map_err(|err| ActionError::new(format!("{key}: {err}")))
}

fn required_string(props: &PropertyMap, key: &str, object: &str) -> Result<String, ActionError> {
    opt_string(props, key)?.ok_or_else(|| ActionError::new(format!("{object}: missing {key}")))
}

fn opt_bool(props: &PropertyMap, key: &str) -> Result<Option<bool>, ActionError> {
    let Some(value) = clone_value(props, key)? else {
        return Ok(None);
    };
    bool::try_from(value)
        .map(Some)
        .map_err(|err| ActionError::new(format!("{key}: {err}")))
}

fn opt_u32(props: &PropertyMap, key: &str) -> Result<Option<u32>, ActionError> {
    let Some(value) = clone_value(props, key)? else {
        return Ok(None);
    };
    u32::try_from(value)
        .map(Some)
        .map_err(|err| ActionError::new(format!("{key}: {err}")))
}

fn opt_i16(props: &PropertyMap, key: &str) -> Result<Option<i16>, ActionError> {
    let Some(value) = clone_value(props, key)? else {
        return Ok(None);
    };
    i16::try_from(value)
        .map(Some)
        .map_err(|err| ActionError::new(format!("{key}: {err}")))
}

fn opt_strings(props: &PropertyMap, key: &str) -> Result<Option<Vec<String>>, ActionError> {
    let Some(value) = clone_value(props, key)? else {
        return Ok(None);
    };
    Vec::<String>::try_from(value)
        .map(Some)
        .map_err(|err| ActionError::new(format!("{key}: {err}")))
}

/// Decode one `org.bluez.Adapter1` property map.
pub(crate) fn parse_adapter(path: &str, props: &PropertyMap) -> Result<Adapter, ActionError> {
    validate_adapter_path(path)?;
    Ok(Adapter {
        id: path.to_owned(),
        name: opt_string(props, "Name")?.unwrap_or_default(),
        alias: opt_string(props, "Alias")?.unwrap_or_default(),
        address: required_string(props, "Address", path)?,
        powered: opt_bool(props, "Powered")?.unwrap_or(false),
        discovering: opt_bool(props, "Discovering")?.unwrap_or(false),
        discoverable: opt_bool(props, "Discoverable")?.unwrap_or(false),
        pairable: opt_bool(props, "Pairable")?.unwrap_or(false),
    })
}

/// Decode one `org.bluez.Device1` property map, with the battery percentage
/// read from the sibling `org.bluez.Battery1` interface when present.
pub(crate) fn parse_device(
    path: &str,
    props: &PropertyMap,
    battery: Option<u8>,
) -> Result<Device, ActionError> {
    let adapter_id = adapter_id_of(path)?;
    let class = opt_u32(props, "Class")?.unwrap_or(0);
    Ok(Device {
        id: path.to_owned(),
        adapter_id,
        name: opt_string(props, "Name")?,
        alias: opt_string(props, "Alias")?,
        address: required_string(props, "Address", path)?,
        kind: DeviceKind::from_class(class),
        connected: opt_bool(props, "Connected")?.unwrap_or(false),
        paired: opt_bool(props, "Paired")?.unwrap_or(false),
        bonded: opt_bool(props, "Bonded")?.unwrap_or(false),
        trusted: opt_bool(props, "Trusted")?.unwrap_or(false),
        blocked: opt_bool(props, "Blocked")?.unwrap_or(false),
        legacy_pairing: opt_bool(props, "LegacyPairing")?.unwrap_or(false),
        rssi: opt_i16(props, "RSSI")?,
        battery,
        uuids: opt_strings(props, "UUIDs")?.unwrap_or_default(),
        connecting: false,
        pairing: false,
    })
}

/// Decode `org.bluez.Battery1.Percentage`; a missing property is `None`.
pub(crate) fn parse_battery(props: &PropertyMap) -> Result<Option<u8>, ActionError> {
    let Some(value) = clone_value(props, "Percentage")? else {
        return Ok(None);
    };
    let percentage =
        u8::try_from(value).map_err(|err| ActionError::new(format!("Percentage: {err}")))?;
    if percentage > 100 {
        return Err(ActionError::new(format!(
            "Percentage out of range: {percentage}"
        )));
    }
    Ok(Some(percentage))
}

/// Decode `ObjectManager.GetManagedObjects`; malformed objects are skipped and
/// reported as error strings so the backend never panics on odd BlueZ output.
pub(crate) fn decode_managed_objects(managed: &ManagedObjects) -> (Snapshot, Vec<String>) {
    let mut adapters = Vec::new();
    let mut devices = Vec::new();
    let mut errors = Vec::new();

    for (object_path, interfaces) in managed {
        let path = object_path.as_str();
        let mut rejected = false;

        if let Some(props) = interfaces.get(ADAPTER_IFACE) {
            match parse_adapter(path, props) {
                Ok(adapter) => adapters.push(adapter),
                Err(err) => {
                    errors.push(format!("{path}: {err}"));
                    rejected = true;
                }
            }
        }

        if !rejected && let Some(props) = interfaces.get(DEVICE_IFACE) {
            // Battery1 is optional: a malformed percentage is recorded as an
            // error notice, but the device itself is still kept with no battery.
            let battery = match interfaces.get(BATTERY_IFACE) {
                Some(battery_props) => match parse_battery(battery_props) {
                    Ok(percentage) => percentage,
                    Err(err) => {
                        errors.push(format!("{path}: {err}"));
                        None
                    }
                },
                None => None,
            };
            match parse_device(path, props, battery) {
                Ok(device) => devices.push(device),
                Err(err) => errors.push(format!("{path}: {err}")),
            }
        }
    }

    adapters.sort_by(|left, right| left.id.cmp(&right.id));
    devices.sort_by(|left, right| left.id.cmp(&right.id));
    (Snapshot { adapters, devices }, errors)
}

struct RunningAgent {
    conn: Connection,
    host: AgentHost,
}

struct RunningObexAgent {
    conn: Connection,
    host: ObexHost,
}

/// The blocking BlueZ backend over the system bus.
pub struct Bluez {
    conn: Connection,
    cache: Arc<Mutex<SignalState>>,
    agent: Option<RunningAgent>,
    obex_agent: Option<RunningObexAgent>,
}

fn lock_cache(cache: &Mutex<SignalState>) -> MutexGuard<'_, SignalState> {
    cache.lock().unwrap_or_else(|poison| poison.into_inner())
}

/// Applies one `PropertiesChanged` payload to the shared cache. A message with
/// no header object path is malformed and reported instead of dropped.
fn apply_properties_changed(
    cache: &Mutex<SignalState>,
    path: Option<&str>,
    interface: &str,
    changed: PropertyMap,
    invalidated: &[String],
) -> Vec<BackendEvent> {
    let Some(path) = path else {
        return vec![BackendEvent::Error(
            "malformed PropertiesChanged: missing object path".to_owned(),
        )];
    };
    lock_cache(cache).properties_changed(path, interface, changed, invalidated)
}

impl Bluez {
    /// Opens the system-bus connection; BlueZ itself is checked by `snapshot`.
    pub fn open() -> Result<Bluez, ActionError> {
        let conn = Connection::system().map_err(to_error)?;
        Ok(Bluez {
            conn,
            cache: Arc::new(Mutex::new(SignalState::new())),
            agent: None,
            obex_agent: None,
        })
    }

    fn managed_objects(&self) -> Result<ManagedObjects, ActionError> {
        let manager = self.proxy(ROOT_PATH, OBJECT_MANAGER_IFACE)?;
        let managed: ManagedObjects = manager.call("GetManagedObjects", &()).map_err(to_error)?;
        Ok(managed)
    }

    fn proxy(&self, path: &str, interface: &'static str) -> Result<Proxy<'static>, ActionError> {
        let path = ObjectPath::try_from(path).map_err(to_error)?.to_owned();
        Proxy::new_owned(self.conn.clone(), BLUEZ_NAME, path, interface).map_err(to_error)
    }

    fn adapter_proxy(&self, adapter: &str) -> Result<Proxy<'static>, ActionError> {
        validate_adapter_path(adapter)?;
        self.proxy(adapter, ADAPTER_IFACE)
    }

    fn device_proxy(&self, device: &str) -> Result<Proxy<'static>, ActionError> {
        adapter_id_of(device)?;
        self.proxy(device, DEVICE_IFACE)
    }
}

impl Backend for Bluez {
    fn subscribe(&mut self, events: Sender<BackendEvent>) -> Result<Snapshot, ActionError> {
        // The match rule and iterator are live before the one managed-objects
        // fetch, so no change can fall between the snapshot and the
        // subscription. Any events queued during seeding are consumed by the
        // forwarding thread afterwards.
        let rule = MatchRule::builder()
            .msg_type(Type::Signal)
            .sender(BLUEZ_NAME)
            .map_err(|err| ActionError::new(format!("invalid BlueZ match rule: {err}")))?
            .build();
        let iterator = MessageIterator::for_match_rule(rule, &self.conn, None)
            .map_err(|err| ActionError::new(format!("BlueZ signal subscription: {err}")))?;

        let managed = self.managed_objects()?;
        lock_cache(&self.cache).seed(&managed);
        let (snapshot, errors) = decode_managed_objects(&managed);
        for error in errors {
            eprintln!("omn-bar: bluetooth: {error}");
            let _sent = events.send(BackendEvent::Error(error));
        }

        let cache = self.cache.clone();
        std::thread::spawn(move || {
            for message in iterator.flatten() {
                let member = message
                    .header()
                    .member()
                    .map(|member| member.as_str().to_owned())
                    .unwrap_or_default();
                let outgoing = match member.as_str() {
                    "InterfacesAdded" => {
                        match message
                            .body()
                            .deserialize::<(OwnedObjectPath, InterfaceMap)>()
                        {
                            Ok((path, interfaces)) => {
                                lock_cache(&cache).interfaces_added(path.as_str(), interfaces)
                            }
                            Err(err) => vec![BackendEvent::Error(format!(
                                "malformed InterfacesAdded: {err}"
                            ))],
                        }
                    }
                    "InterfacesRemoved" => {
                        match message
                            .body()
                            .deserialize::<(OwnedObjectPath, Vec<String>)>()
                        {
                            Ok((path, interfaces)) => {
                                lock_cache(&cache).interfaces_removed(path.as_str(), &interfaces)
                            }
                            Err(err) => vec![BackendEvent::Error(format!(
                                "malformed InterfacesRemoved: {err}"
                            ))],
                        }
                    }
                    "PropertiesChanged" => {
                        let path = message.header().path().map(|path| path.to_string());
                        match message
                            .body()
                            .deserialize::<(String, PropertyMap, Vec<String>)>()
                        {
                            Ok((interface, changed, invalidated)) => apply_properties_changed(
                                &cache,
                                path.as_deref(),
                                &interface,
                                changed,
                                &invalidated,
                            ),
                            Err(err) => vec![BackendEvent::Error(format!(
                                "malformed PropertiesChanged: {err}"
                            ))],
                        }
                    }
                    _ => continue,
                };
                // The cache lock is released before any channel send.
                for event in outgoing {
                    if events.send(event).is_err() {
                        return;
                    }
                }
            }
        });
        Ok(snapshot)
    }

    fn set_adapter_property(
        &mut self,
        adapter: &AdapterId,
        property: AdapterProperty,
        value: bool,
    ) -> Result<(), ActionError> {
        let proxy = self.adapter_proxy(adapter)?;
        match property {
            AdapterProperty::Powered => proxy.set_property("Powered", value).map_err(to_error),
            AdapterProperty::Discoverable => {
                proxy.set_property("Discoverable", value).map_err(to_error)
            }
            AdapterProperty::Pairable => proxy.set_property("Pairable", value).map_err(to_error),
        }
    }

    fn start_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError> {
        let proxy = self.adapter_proxy(adapter)?;
        let _: () = proxy.call("StartDiscovery", &()).map_err(to_error)?;
        Ok(())
    }

    fn stop_discovery(&mut self, adapter: &AdapterId) -> Result<(), ActionError> {
        let proxy = self.adapter_proxy(adapter)?;
        let _: () = proxy.call("StopDiscovery", &()).map_err(to_error)?;
        Ok(())
    }

    fn device_call(&mut self, device: &DeviceId, call: DeviceCall) -> Result<(), ActionError> {
        let proxy = self.device_proxy(device)?;
        let method = match call {
            DeviceCall::Connect => "Connect",
            DeviceCall::Disconnect => "Disconnect",
            DeviceCall::Pair => "Pair",
        };
        let _: () = proxy.call(method, &()).map_err(to_error)?;
        Ok(())
    }

    fn set_trusted(&mut self, device: &DeviceId, trusted: bool) -> Result<(), ActionError> {
        let proxy = self.device_proxy(device)?;
        proxy.set_property("Trusted", trusted).map_err(to_error)
    }

    fn remove_device(&mut self, adapter: &AdapterId, device: &DeviceId) -> Result<(), ActionError> {
        let proxy = self.adapter_proxy(adapter)?;
        let target = ObjectPath::try_from(device.as_str()).map_err(to_error)?;
        let _: () = proxy.call("RemoveDevice", &(target,)).map_err(to_error)?;
        Ok(())
    }

    fn register_agent(&mut self, agent: AgentHost) -> Result<(), ActionError> {
        if self.agent.is_some() {
            self.unregister_agent()?;
        }
        // The agent gets its own connection and internal executor so BlueZ
        // method calls waiting on a user answer never occupy the main bus.
        let conn = zbus::blocking::connection::Builder::system()
            .map_err(to_error)?
            .serve_at(AGENT_PATH, agent.clone())
            .map_err(to_error)?
            .build()
            .map_err(to_error)?;
        let manager_path = ObjectPath::try_from(AGENT_MANAGER_PATH)
            .map_err(to_error)?
            .to_owned();
        let manager = Proxy::new_owned(conn.clone(), BLUEZ_NAME, manager_path, AGENT_MANAGER_IFACE)
            .map_err(to_error)?;
        let path = ObjectPath::try_from(AGENT_PATH).map_err(to_error)?;
        let _: () = manager
            .call("RegisterAgent", &(path, AGENT_CAPABILITY))
            .map_err(to_error)?;
        let path = ObjectPath::try_from(AGENT_PATH).map_err(to_error)?;
        let request_default: zbus::Result<()> = manager.call("RequestDefaultAgent", &(path,));
        if let Err(err) = request_default {
            if let Ok(path) = ObjectPath::try_from(AGENT_PATH) {
                let cleanup: zbus::Result<()> = manager.call("UnregisterAgent", &(path,));
                if let Err(cleanup_err) = cleanup {
                    eprintln!(
                        "omn-bar: bluetooth: agent cleanup after default request failed: {cleanup_err}"
                    );
                }
            }
            return Err(to_error(err));
        }
        self.agent = Some(RunningAgent { conn, host: agent });
        Ok(())
    }

    fn unregister_agent(&mut self) -> Result<(), ActionError> {
        let Some(running) = self.agent.take() else {
            return Ok(());
        };
        running.host.cancel_all();
        let manager_path = ObjectPath::try_from(AGENT_MANAGER_PATH)
            .map_err(to_error)?
            .to_owned();
        let manager = Proxy::new_owned(
            running.conn.clone(),
            BLUEZ_NAME,
            manager_path,
            AGENT_MANAGER_IFACE,
        )
        .map_err(to_error)?;
        let path = ObjectPath::try_from(AGENT_PATH).map_err(to_error)?;
        let result: zbus::Result<()> = manager.call("UnregisterAgent", &(path,));
        drop(running);
        result.map_err(to_error)
    }

    fn register_obex_agent(&mut self, host: ObexHost) -> Result<(), ActionError> {
        if self.obex_agent.is_some() {
            self.unregister_obex_agent()?;
        }
        // A second connection on the session bus serves Agent1 and is the one
        // that owns the registered agent, as obexd only lets that peer cancel
        // or answer its transfers.
        let conn = zbus::blocking::connection::Builder::session()
            .map_err(to_error)?
            .serve_at(OBEX_AGENT_PATH, host.clone())
            .map_err(to_error)?
            .build()
            .map_err(to_error)?;
        host.set_connection(conn.clone());
        let manager_path = ObjectPath::try_from(OBEX_MANAGER_PATH)
            .map_err(to_error)?
            .to_owned();
        let manager = Proxy::new_owned(
            conn.clone(),
            OBEX_SERVICE,
            manager_path,
            OBEX_MANAGER_IFACE,
        )
        .map_err(to_error)?;
        let path = ObjectPath::try_from(OBEX_AGENT_PATH).map_err(to_error)?;
        let _: () = manager
            .call("RegisterAgent", &(path,))
            .map_err(to_error)?;
        self.obex_agent = Some(RunningObexAgent { conn, host });
        Ok(())
    }

    fn unregister_obex_agent(&mut self) -> Result<(), ActionError> {
        let Some(running) = self.obex_agent.take() else {
            return Ok(());
        };
        running.host.cancel_all();
        let manager_path = ObjectPath::try_from(OBEX_MANAGER_PATH)
            .map_err(to_error)?
            .to_owned();
        let manager = Proxy::new_owned(
            running.conn.clone(),
            OBEX_SERVICE,
            manager_path,
            OBEX_MANAGER_IFACE,
        )
        .map_err(to_error)?;
        let path = ObjectPath::try_from(OBEX_AGENT_PATH).map_err(to_error)?;
        let result: zbus::Result<()> = manager.call("UnregisterAgent", &(path,));
        drop(running);
        result.map_err(to_error)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

    use super::*;
    use crate::modules::bluetooth::service::model::*;

    fn text(value: &str) -> OwnedValue {
        OwnedValue::try_from(Value::from(value.to_owned())).unwrap()
    }

    fn strings(values: &[&str]) -> OwnedValue {
        OwnedValue::try_from(Value::from(
            values
                .iter()
                .map(|value| (*value).to_owned())
                .collect::<Vec<_>>(),
        ))
        .unwrap()
    }

    fn props(pairs: Vec<(&str, OwnedValue)>) -> PropertyMap {
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    }

    fn adapter_props() -> PropertyMap {
        props(vec![
            ("Name", text("host")),
            ("Alias", text("Host Alias")),
            ("Address", text("AA:BB:CC:DD:EE:FF")),
            ("Powered", OwnedValue::from(true)),
            ("Discovering", OwnedValue::from(false)),
            ("Discoverable", OwnedValue::from(true)),
            ("Pairable", OwnedValue::from(false)),
        ])
    }

    fn device_props() -> PropertyMap {
        props(vec![
            ("Name", text("Headphones")),
            ("Alias", text("My Headphones")),
            ("Address", text("11:22:33:44:55:66")),
            ("Class", OwnedValue::from(0x240418u32)),
            ("Connected", OwnedValue::from(true)),
            ("Paired", OwnedValue::from(true)),
            ("Bonded", OwnedValue::from(false)),
            ("Trusted", OwnedValue::from(true)),
            ("Blocked", OwnedValue::from(false)),
            ("LegacyPairing", OwnedValue::from(true)),
            ("RSSI", OwnedValue::from(-42i16)),
            ("UUIDs", strings(&["0000110b-0000-1000-8000-00805f9b34fb"])),
        ])
    }

    #[test]
    fn adapter_properties_decode_flags_and_strings() {
        let adapter = parse_adapter("/org/bluez/hci0", &adapter_props()).unwrap();
        assert_eq!(
            adapter,
            Adapter {
                id: "/org/bluez/hci0".to_owned(),
                name: "host".to_owned(),
                alias: "Host Alias".to_owned(),
                address: "AA:BB:CC:DD:EE:FF".to_owned(),
                powered: true,
                discovering: false,
                discoverable: true,
                pairable: false,
            }
        );
    }

    #[test]
    fn adapter_malformed_map_is_an_error() {
        let mut map = adapter_props();
        map.insert("Powered".to_owned(), text("yes"));
        assert!(parse_adapter("/org/bluez/hci0", &map).is_err());

        let mut missing = adapter_props();
        missing.remove("Address");
        assert!(parse_adapter("/org/bluez/hci0", &missing).is_err());
    }

    #[test]
    fn device_properties_decode_fields_class_rssi_uuids_and_battery() {
        let device = parse_device(
            "/org/bluez/hci0/dev_11_22_33_44_55_66",
            &device_props(),
            Some(85),
        )
        .unwrap();
        assert_eq!(
            device,
            Device {
                id: "/org/bluez/hci0/dev_11_22_33_44_55_66".to_owned(),
                adapter_id: "/org/bluez/hci0".to_owned(),
                name: Some("Headphones".to_owned()),
                alias: Some("My Headphones".to_owned()),
                address: "11:22:33:44:55:66".to_owned(),
                kind: DeviceKind::Headphones,
                connected: true,
                paired: true,
                bonded: false,
                trusted: true,
                blocked: false,
                legacy_pairing: true,
                rssi: Some(-42),
                battery: Some(85),
                uuids: vec!["0000110b-0000-1000-8000-00805f9b34fb".to_owned()],
                connecting: false,
                pairing: false,
            }
        );
    }

    #[test]
    fn device_without_optional_properties_uses_defaults() {
        let map = props(vec![("Address", text("11:22:33:44:55:66"))]);
        let device = parse_device("/org/bluez/hci0/dev_11", &map, None).unwrap();
        assert_eq!(device.name, None);
        assert_eq!(device.alias, None);
        assert_eq!(device.kind, DeviceKind::Unknown);
        assert!(!device.connected);
        assert!(!device.paired);
        assert!(!device.trusted);
        assert!(!device.bonded);
        assert!(!device.blocked);
        assert!(!device.legacy_pairing);
        assert_eq!(device.rssi, None);
        assert_eq!(device.battery, None);
        assert!(device.uuids.is_empty());
        assert!(!device.connecting);
        assert!(!device.pairing);
    }

    #[test]
    fn device_malformed_map_is_an_error() {
        let mut map = device_props();
        map.insert("Connected".to_owned(), text("true"));
        assert!(parse_device("/org/bluez/hci0/dev_11", &map, None).is_err());

        let mut missing = device_props();
        missing.remove("Address");
        assert!(parse_device("/org/bluez/hci0/dev_11", &missing, None).is_err());

        let bad_path = props(vec![("Address", text("11:22:33:44:55:66"))]);
        assert!(parse_device("not/a/path", &bad_path, None).is_err());
    }

    #[test]
    fn battery_percentage_decodes_and_rejects_invalid_values() {
        let map = props(vec![("Percentage", OwnedValue::from(67u8))]);
        assert_eq!(parse_battery(&map).unwrap(), Some(67));

        let missing = props(vec![]);
        assert_eq!(parse_battery(&missing).unwrap(), None);

        let high = props(vec![("Percentage", OwnedValue::from(101u8))]);
        assert!(parse_battery(&high).is_err());

        let wrong = props(vec![("Percentage", text("high"))]);
        assert!(parse_battery(&wrong).is_err());
    }

    #[test]
    fn managed_objects_decode_adapters_devices_battery_and_skip_malformed() {
        let mut managed: ManagedObjects = HashMap::new();
        let adapter_path = OwnedObjectPath::try_from("/org/bluez/hci0").unwrap();
        let mut adapter_ifaces: InterfaceMap = HashMap::new();
        adapter_ifaces.insert("org.bluez.Adapter1".to_owned(), adapter_props());
        managed.insert(adapter_path, adapter_ifaces);

        let device_path =
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_11_22_33_44_55_66").unwrap();
        let mut device_ifaces: InterfaceMap = HashMap::new();
        device_ifaces.insert("org.bluez.Device1".to_owned(), device_props());
        device_ifaces.insert(
            "org.bluez.Battery1".to_owned(),
            props(vec![("Percentage", OwnedValue::from(80u8))]),
        );
        device_ifaces.insert("org.bluez.Unknown1".to_owned(), props(vec![]));
        managed.insert(device_path, device_ifaces);

        let bad_path = OwnedObjectPath::try_from("/org/bluez/hci0/dev_BAD").unwrap();
        let mut bad_ifaces: InterfaceMap = HashMap::new();
        let mut bad_props = device_props();
        bad_props.insert("Address".to_owned(), OwnedValue::from(7u32));
        bad_ifaces.insert("org.bluez.Device1".to_owned(), bad_props);
        managed.insert(bad_path, bad_ifaces);

        let (snapshot, errors) = decode_managed_objects(&managed);
        assert_eq!(snapshot.adapters.len(), 1);
        assert_eq!(snapshot.adapters[0].id, "/org/bluez/hci0");
        assert_eq!(snapshot.devices.len(), 1);
        assert_eq!(
            snapshot.devices[0].id,
            "/org/bluez/hci0/dev_11_22_33_44_55_66"
        );
        assert_eq!(snapshot.devices[0].battery, Some(80));
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("/org/bluez/hci0/dev_BAD"));
    }

    #[test]
    fn malformed_battery_keeps_the_device_with_no_battery_and_records_an_error() {
        let mut managed: ManagedObjects = HashMap::new();
        let device_path =
            OwnedObjectPath::try_from("/org/bluez/hci0/dev_11_22_33_44_55_66").unwrap();
        let mut device_ifaces: InterfaceMap = HashMap::new();
        device_ifaces.insert(DEVICE_IFACE.to_owned(), device_props());
        device_ifaces.insert(
            BATTERY_IFACE.to_owned(),
            props(vec![("Percentage", text("high"))]),
        );
        managed.insert(device_path, device_ifaces);

        let (snapshot, errors) = decode_managed_objects(&managed);
        assert_eq!(snapshot.devices.len(), 1);
        assert_eq!(
            snapshot.devices[0].id,
            "/org/bluez/hci0/dev_11_22_33_44_55_66"
        );
        assert_eq!(snapshot.devices[0].battery, None);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].contains("Percentage"), "{errors:?}");
    }

    #[test]
    fn properties_changed_without_header_path_emits_error() {
        let cache = Mutex::new(SignalState::new());
        let events = apply_properties_changed(
            &cache,
            None,
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(true))]),
            &[],
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            BackendEvent::Error(message) if message.contains("missing object path")
        ));
    }

    #[test]
    fn shared_cache_keeps_partial_updates_for_later_events() {
        const DEVICE: &str = "/org/bluez/hci0/dev_11_22_33_44_55_66";
        let cache = Arc::new(Mutex::new(SignalState::new()));
        let mut interfaces = HashMap::new();
        interfaces.insert("org.bluez.Device1".to_owned(), device_props());
        assert_eq!(
            lock_cache(&cache)
                .interfaces_added(DEVICE, interfaces)
                .len(),
            1
        );

        let shared = cache.clone();
        let events = apply_properties_changed(
            &shared,
            Some(DEVICE),
            "org.bluez.Device1",
            props(vec![
                ("Connected", OwnedValue::from(false)),
                ("RSSI", OwnedValue::from(-60i16)),
            ]),
            &[],
        );
        assert!(matches!(
            &events[0],
            BackendEvent::Device(device)
                if !device.connected && device.rssi == Some(-60)
        ));

        let events = apply_properties_changed(
            &cache,
            Some(DEVICE),
            "org.bluez.Device1",
            props(vec![("Trusted", OwnedValue::from(true))]),
            &[],
        );
        let BackendEvent::Device(device) = &events[0] else {
            panic!("expected a Device event");
        };
        assert!(device.trusted);
        assert!(!device.connected);
        assert_eq!(device.rssi, Some(-60));
        assert_eq!(device.name.as_deref(), Some("Headphones"));
    }

    #[test]
    fn snapshot_seed_resyncs_the_shared_cache() {
        const DEVICE: &str = "/org/bluez/hci0/dev_11_22_33_44_55_66";
        let cache = Arc::new(Mutex::new(SignalState::new()));
        let mut interfaces = HashMap::new();
        interfaces.insert("org.bluez.Device1".to_owned(), device_props());
        lock_cache(&cache).interfaces_added(DEVICE, interfaces);
        apply_properties_changed(
            &cache,
            Some(DEVICE),
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(false))]),
            &[],
        );

        let mut managed: ManagedObjects = HashMap::new();
        let path = OwnedObjectPath::try_from(DEVICE).unwrap();
        let mut fresh: InterfaceMap = HashMap::new();
        fresh.insert("org.bluez.Device1".to_owned(), device_props());
        managed.insert(path, fresh);
        lock_cache(&cache).seed(&managed);

        let events = apply_properties_changed(
            &cache,
            Some(DEVICE),
            "org.bluez.Device1",
            props(vec![("RSSI", OwnedValue::from(-61i16))]),
            &[],
        );
        let BackendEvent::Device(device) = &events[0] else {
            panic!("expected a Device event");
        };
        assert!(device.connected, "a snapshot reseed must resync the cache");
        assert_eq!(device.rssi, Some(-61));
    }
}
