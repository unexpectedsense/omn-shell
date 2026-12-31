//! BlueZ signal parsing with a cached property map per object.
//!
//! `InterfacesAdded` fills the cache, `PropertiesChanged` merges its partial
//! map onto the cached properties (removing invalidated keys) and re-emits the
//! full model value, and `InterfacesRemoved` drops cached entries. Malformed
//! records emit `BackendEvent::Error` and leave the cache untouched.

use std::collections::HashMap;

use crate::modules::bluetooth::service::backend::BackendEvent;
use crate::modules::bluetooth::service::bluez::{
    self, ADAPTER_IFACE, BATTERY_IFACE, DEVICE_IFACE, InterfaceMap, ManagedObjects, PropertyMap,
    validate_object_path,
};

fn relevant_interface(name: &str) -> bool {
    matches!(name, ADAPTER_IFACE | DEVICE_IFACE | BATTERY_IFACE)
}

/// The cached BlueZ interfaces, keyed by D-Bus object path.
#[derive(Clone, Debug, Default)]
pub struct SignalState {
    objects: HashMap<String, InterfaceMap>,
}

impl SignalState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Replaces the cache with the relevant interfaces from `GetManagedObjects`.
    pub fn seed(&mut self, managed: &ManagedObjects) {
        self.objects.clear();
        for (path, interfaces) in managed {
            let filtered: InterfaceMap = interfaces
                .iter()
                .filter(|(name, _)| relevant_interface(name))
                .map(|(name, props)| (name.clone(), props.clone()))
                .collect();
            if !filtered.is_empty() {
                self.objects.insert(path.as_str().to_owned(), filtered);
            }
        }
    }

    pub fn interfaces_added(&mut self, path: &str, interfaces: InterfaceMap) -> Vec<BackendEvent> {
        if let Err(err) = validate_object_path(path) {
            return vec![BackendEvent::Error(err.to_string())];
        }
        let relevant: Vec<(String, PropertyMap)> = interfaces
            .into_iter()
            .filter(|(name, _)| relevant_interface(name))
            .collect();
        if relevant.is_empty() {
            return Vec::new();
        }

        let mut merged = self.objects.get(path).cloned().unwrap_or_default();
        merged.extend(relevant);
        match events_for_object(path, &merged) {
            Ok(events) => {
                self.objects.insert(path.to_owned(), merged);
                events
            }
            Err(err) => vec![BackendEvent::Error(format!("{path}: {err}"))],
        }
    }

    pub fn interfaces_removed(&mut self, path: &str, interfaces: &[String]) -> Vec<BackendEvent> {
        if let Err(err) = validate_object_path(path) {
            return vec![BackendEvent::Error(err.to_string())];
        }
        let Some(object) = self.objects.get(path) else {
            return Vec::new();
        };
        let has_adapter = interfaces.iter().any(|name| name == ADAPTER_IFACE)
            && object.contains_key(ADAPTER_IFACE);
        let has_device =
            interfaces.iter().any(|name| name == DEVICE_IFACE) && object.contains_key(DEVICE_IFACE);
        let has_battery = interfaces.iter().any(|name| name == BATTERY_IFACE)
            && object.contains_key(BATTERY_IFACE);

        let mut events = Vec::new();
        if has_adapter {
            events.push(BackendEvent::AdapterRemoved(path.to_owned()));
        }
        if has_device {
            events.push(BackendEvent::DeviceRemoved(path.to_owned()));
        }
        if has_battery && !has_device {
            events.push(BackendEvent::Battery {
                device: path.to_owned(),
                percentage: None,
            });
        }

        if has_adapter || has_device {
            self.objects.remove(path);
        } else if has_battery && let Some(object) = self.objects.get_mut(path) {
            object.remove(BATTERY_IFACE);
        }
        events
    }

    pub fn properties_changed(
        &mut self,
        path: &str,
        interface: &str,
        changed: PropertyMap,
        invalidated: &[String],
    ) -> Vec<BackendEvent> {
        if let Err(err) = validate_object_path(path) {
            return vec![BackendEvent::Error(err.to_string())];
        }
        if !relevant_interface(interface) {
            return Vec::new();
        }
        let mut object = self.objects.get(path).cloned().unwrap_or_default();
        let merged = merge_props(object.get(interface), changed, invalidated);

        match interface {
            ADAPTER_IFACE => match bluez::parse_adapter(path, &merged) {
                Ok(adapter) => {
                    object.insert(interface.to_owned(), merged);
                    self.objects.insert(path.to_owned(), object);
                    vec![BackendEvent::Adapter(adapter)]
                }
                Err(err) => vec![BackendEvent::Error(format!("{path}: {err}"))],
            },
            DEVICE_IFACE => {
                let mut events = Vec::new();
                let battery = match object.get(BATTERY_IFACE) {
                    Some(battery_props) => match bluez::parse_battery(battery_props) {
                        Ok(percentage) => percentage,
                        Err(err) => {
                            events.push(BackendEvent::Error(format!("{path}: {err}")));
                            None
                        }
                    },
                    None => None,
                };
                match bluez::parse_device(path, &merged, battery) {
                    Ok(device) => {
                        object.insert(interface.to_owned(), merged);
                        self.objects.insert(path.to_owned(), object);
                        events.push(BackendEvent::Device(device));
                    }
                    Err(err) => events.push(BackendEvent::Error(format!("{path}: {err}"))),
                }
                events
            }
            BATTERY_IFACE => match bluez::parse_battery(&merged) {
                Ok(percentage) => {
                    object.insert(interface.to_owned(), merged);
                    self.objects.insert(path.to_owned(), object);
                    vec![BackendEvent::Battery {
                        device: path.to_owned(),
                        percentage,
                    }]
                }
                Err(err) => vec![BackendEvent::Error(format!("{path}: {err}"))],
            },
            _ => Vec::new(),
        }
    }
}

fn merge_props(
    cached: Option<&PropertyMap>,
    changed: PropertyMap,
    invalidated: &[String],
) -> PropertyMap {
    let mut merged = cached.cloned().unwrap_or_default();
    for (key, value) in changed {
        merged.insert(key, value);
    }
    for key in invalidated {
        merged.remove(key);
    }
    merged
}

fn events_for_object(path: &str, interfaces: &InterfaceMap) -> Result<Vec<BackendEvent>, String> {
    let mut events = Vec::new();
    if let Some(props) = interfaces.get(ADAPTER_IFACE) {
        events.push(BackendEvent::Adapter(
            bluez::parse_adapter(path, props).map_err(|err| err.to_string())?,
        ));
    }
    if let Some(props) = interfaces.get(DEVICE_IFACE) {
        // A malformed optional Battery1 percentage emits an error notice but
        // never rejects the device; it is kept with no battery.
        let battery = match interfaces.get(BATTERY_IFACE) {
            Some(battery_props) => match bluez::parse_battery(battery_props) {
                Ok(percentage) => percentage,
                Err(err) => {
                    events.push(BackendEvent::Error(format!("{path}: {err}")));
                    None
                }
            },
            None => None,
        };
        events.push(BackendEvent::Device(
            bluez::parse_device(path, props, battery).map_err(|err| err.to_string())?,
        ));
    } else if let Some(battery_props) = interfaces.get(BATTERY_IFACE) {
        match bluez::parse_battery(battery_props) {
            Ok(percentage) => events.push(BackendEvent::Battery {
                device: path.to_owned(),
                percentage,
            }),
            Err(err) => events.push(BackendEvent::Error(format!("{path}: {err}"))),
        }
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::zvariant::{OwnedValue, Value};

    use super::*;
    use crate::modules::bluetooth::service::backend::BackendEvent;
    use crate::modules::bluetooth::service::bluez::{InterfaceMap, PropertyMap};
    use crate::modules::bluetooth::service::model::*;

    const ADAPTER: &str = "/org/bluez/hci0";
    const DEVICE: &str = "/org/bluez/hci0/dev_11_22_33_44_55_66";

    fn text(value: &str) -> OwnedValue {
        OwnedValue::try_from(Value::from(value.to_owned())).unwrap()
    }

    fn props(pairs: Vec<(&str, OwnedValue)>) -> PropertyMap {
        pairs
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect()
    }

    fn adapter_props(powered: bool) -> PropertyMap {
        props(vec![
            ("Name", text("host")),
            ("Alias", text("Host Alias")),
            ("Address", text("AA:BB:CC:DD:EE:FF")),
            ("Powered", OwnedValue::from(powered)),
            ("Discovering", OwnedValue::from(false)),
            ("Discoverable", OwnedValue::from(true)),
            ("Pairable", OwnedValue::from(false)),
        ])
    }

    fn device_props(connected: bool) -> PropertyMap {
        props(vec![
            ("Name", text("Headphones")),
            ("Alias", text("My Headphones")),
            ("Address", text("11:22:33:44:55:66")),
            ("Class", OwnedValue::from(0x240418u32)),
            ("Connected", OwnedValue::from(connected)),
            ("Paired", OwnedValue::from(true)),
            ("Trusted", OwnedValue::from(false)),
            ("RSSI", OwnedValue::from(-42i16)),
        ])
    }

    fn battery_props(percentage: u8) -> PropertyMap {
        props(vec![("Percentage", OwnedValue::from(percentage))])
    }

    fn interfaces(entries: Vec<(&str, PropertyMap)>) -> InterfaceMap {
        entries
            .into_iter()
            .map(|(name, props)| (name.to_owned(), props))
            .collect()
    }

    fn add_device(state: &mut SignalState, connected: bool, battery: u8) {
        let events = state.interfaces_added(
            DEVICE,
            interfaces(vec![
                ("org.bluez.Device1", device_props(connected)),
                ("org.bluez.Battery1", battery_props(battery)),
            ]),
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], BackendEvent::Device(_)));
    }

    #[test]
    fn interfaces_added_device_emits_full_device_with_battery() {
        let mut state = SignalState::new();
        let events = state.interfaces_added(
            DEVICE,
            interfaces(vec![
                ("org.bluez.Device1", device_props(false)),
                ("org.bluez.Battery1", battery_props(80)),
            ]),
        );
        assert_eq!(events.len(), 1);
        let BackendEvent::Device(device) = &events[0] else {
            panic!("expected a Device event, got {:?}", events[0]);
        };
        assert_eq!(device.id, DEVICE);
        assert_eq!(device.adapter_id, ADAPTER);
        assert_eq!(device.name.as_deref(), Some("Headphones"));
        assert_eq!(device.kind, DeviceKind::Headphones);
        assert!(!device.connected);
        assert_eq!(device.battery, Some(80));
    }

    #[test]
    fn interfaces_added_adapter_emits_adapter() {
        let mut state = SignalState::new();
        let events = state.interfaces_added(
            ADAPTER,
            interfaces(vec![("org.bluez.Adapter1", adapter_props(true))]),
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(
            &events[0],
            BackendEvent::Adapter(adapter) if adapter.id == ADAPTER && adapter.powered
        ));
    }

    #[test]
    fn interfaces_added_malformed_record_emits_error_and_skips() {
        let mut state = SignalState::new();
        let mut bad = device_props(false);
        bad.remove("Address");
        let events = state.interfaces_added(DEVICE, interfaces(vec![("org.bluez.Device1", bad)]));
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], BackendEvent::Error(message) if message.contains(DEVICE)));

        // The malformed object was skipped, so removing it emits nothing.
        let removed = state.interfaces_removed(DEVICE, &["org.bluez.Device1".to_owned()]);
        assert!(removed.is_empty());
    }

    #[test]
    fn properties_changed_partial_device_update_preserves_untouched_fields() {
        let mut state = SignalState::new();
        add_device(&mut state, false, 70);

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![
                ("Connected", OwnedValue::from(true)),
                ("RSSI", OwnedValue::from(-55i16)),
            ]),
            &[],
        );
        assert_eq!(events.len(), 1);
        let BackendEvent::Device(device) = &events[0] else {
            panic!("expected a Device event");
        };
        assert_eq!(device.name.as_deref(), Some("Headphones"));
        assert_eq!(device.alias.as_deref(), Some("My Headphones"));
        assert_eq!(device.address, "11:22:33:44:55:66");
        assert_eq!(device.kind, DeviceKind::Headphones);
        assert!(device.paired);
        assert!(device.connected);
        assert_eq!(device.rssi, Some(-55));
        assert_eq!(device.battery, Some(70));
    }

    #[test]
    fn properties_changed_invalidated_field_clears_value() {
        let mut state = SignalState::new();
        add_device(&mut state, false, 70);

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![]),
            &["RSSI".to_owned(), "Name".to_owned()],
        );
        assert_eq!(events.len(), 1);
        let BackendEvent::Device(device) = &events[0] else {
            panic!("expected a Device event");
        };
        assert_eq!(device.rssi, None);
        assert_eq!(device.name, None);
        assert_eq!(device.alias.as_deref(), Some("My Headphones"));
        assert_eq!(device.battery, Some(70));
    }

    #[test]
    fn properties_changed_adapter_updates_flag_and_preserves_fields() {
        let mut state = SignalState::new();
        let added = state.interfaces_added(
            ADAPTER,
            interfaces(vec![("org.bluez.Adapter1", adapter_props(false))]),
        );
        assert_eq!(added.len(), 1);

        let events = state.properties_changed(
            ADAPTER,
            "org.bluez.Adapter1",
            props(vec![
                ("Powered", OwnedValue::from(true)),
                ("Discovering", OwnedValue::from(true)),
            ]),
            &[],
        );
        assert_eq!(events.len(), 1);
        let BackendEvent::Adapter(adapter) = &events[0] else {
            panic!("expected an Adapter event");
        };
        assert!(adapter.powered);
        assert!(adapter.discovering);
        assert_eq!(adapter.name, "host");
        assert_eq!(adapter.address, "AA:BB:CC:DD:EE:FF");
        assert!(adapter.discoverable);
        assert!(!adapter.pairable);
    }

    #[test]
    fn properties_changed_battery_updates_percentage_and_clears_it() {
        let mut state = SignalState::new();
        add_device(&mut state, false, 40);

        let events = state.properties_changed(DEVICE, "org.bluez.Battery1", battery_props(55), &[]);
        assert_eq!(
            events,
            vec![BackendEvent::Battery {
                device: DEVICE.to_owned(),
                percentage: Some(55),
            }]
        );

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Battery1",
            props(vec![]),
            &["Percentage".to_owned()],
        );
        assert_eq!(
            events,
            vec![BackendEvent::Battery {
                device: DEVICE.to_owned(),
                percentage: None,
            }]
        );

        // The cache updates the battery map, so a later device update carries the cleared value.
        let device_events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(true))]),
            &[],
        );
        let BackendEvent::Device(device) = &device_events[0] else {
            panic!("expected a Device event");
        };
        assert_eq!(device.battery, None);
    }

    #[test]
    fn interfaces_removed_adapter_and_device_emit_removal_events() {
        let mut state = SignalState::new();
        let added = state.interfaces_added(
            ADAPTER,
            interfaces(vec![("org.bluez.Adapter1", adapter_props(true))]),
        );
        assert_eq!(added.len(), 1);
        add_device(&mut state, true, 50);

        assert_eq!(
            state.interfaces_removed(ADAPTER, &["org.bluez.Adapter1".to_owned()]),
            vec![BackendEvent::AdapterRemoved(ADAPTER.to_owned())]
        );
        assert_eq!(
            state.interfaces_removed(DEVICE, &["org.bluez.Device1".to_owned()]),
            vec![BackendEvent::DeviceRemoved(DEVICE.to_owned())]
        );
        // Removing again emits nothing.
        assert!(
            state
                .interfaces_removed(DEVICE, &["org.bluez.Device1".to_owned()])
                .is_empty()
        );
    }

    #[test]
    fn interfaces_removed_battery_clears_percentage() {
        let mut state = SignalState::new();
        add_device(&mut state, false, 40);
        assert_eq!(
            state.interfaces_removed(DEVICE, &["org.bluez.Battery1".to_owned()]),
            vec![BackendEvent::Battery {
                device: DEVICE.to_owned(),
                percentage: None,
            }]
        );
    }

    #[test]
    fn malformed_properties_changed_emits_error_and_keeps_cache() {
        let mut state = SignalState::new();
        add_device(&mut state, false, 70);

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Connected", text("yes"))]),
            &[],
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], BackendEvent::Error(_)));

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(true))]),
            &[],
        );
        let BackendEvent::Device(device) = &events[0] else {
            panic!("the valid cache must survive a malformed update");
        };
        assert_eq!(device.name.as_deref(), Some("Headphones"));
        assert!(device.connected);
        assert_eq!(device.battery, Some(70));
    }

    #[test]
    fn properties_changed_for_unknown_path_or_interface_is_handled() {
        let mut state = SignalState::new();
        assert!(
            state
                .properties_changed(DEVICE, "org.bluez.Unknown1", props(vec![]), &[])
                .is_empty()
        );

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(true))]),
            &[],
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(events[0], BackendEvent::Error(_)));
    }

    #[test]
    fn seed_replaces_the_cache_and_merges_later_changes() {
        let mut managed = HashMap::new();
        let path = zbus::zvariant::OwnedObjectPath::try_from(DEVICE).unwrap();
        let mut object: InterfaceMap = HashMap::new();
        object.insert("org.bluez.Device1".to_owned(), device_props(false));
        object.insert("org.bluez.Battery1".to_owned(), battery_props(90));
        managed.insert(path, object);

        let mut state = SignalState::new();
        state.seed(&managed);
        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Paired", OwnedValue::from(false))]),
            &[],
        );
        let BackendEvent::Device(device) = &events[0] else {
            panic!("expected a Device event");
        };
        assert_eq!(device.name.as_deref(), Some("Headphones"));
        assert!(!device.paired);
        assert_eq!(device.battery, Some(90));
    }

    #[test]
    fn interfaces_added_malformed_battery_keeps_device_with_no_battery_and_emits_error() {
        let mut state = SignalState::new();
        let events = state.interfaces_added(
            DEVICE,
            interfaces(vec![
                ("org.bluez.Device1", device_props(false)),
                (
                    "org.bluez.Battery1",
                    props(vec![("Percentage", OwnedValue::from(101u8))]),
                ),
            ]),
        );
        assert_eq!(events.len(), 2, "{events:?}");
        let device = events
            .iter()
            .find_map(|event| match event {
                BackendEvent::Device(device) => Some(device),
                _ => None,
            })
            .expect("the device is kept despite the malformed battery");
        assert_eq!(device.id, DEVICE);
        assert_eq!(device.battery, None);
        assert!(events.iter().any(|event| matches!(
            event,
            BackendEvent::Error(message)
                if message.contains(DEVICE) && message.contains("Percentage")
        )));
        // The valid device interfaces were cached even though the battery was bad.
        assert_eq!(
            state.interfaces_removed(DEVICE, &["org.bluez.Device1".to_owned()]),
            vec![BackendEvent::DeviceRemoved(DEVICE.to_owned())]
        );
    }

    #[test]
    fn device_properties_changed_with_malformed_cached_battery_keeps_device() {
        let mut state = SignalState::new();
        let events = state.interfaces_added(
            DEVICE,
            interfaces(vec![
                ("org.bluez.Device1", device_props(false)),
                (
                    "org.bluez.Battery1",
                    props(vec![("Percentage", text("high"))]),
                ),
            ]),
        );
        assert!(events.iter().any(|event| matches!(event, BackendEvent::Device(_))));

        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(true))]),
            &[],
        );
        let device = events
            .iter()
            .find_map(|event| match event {
                BackendEvent::Device(device) => Some(device),
                _ => None,
            })
            .expect("a device update survives a malformed cached battery");
        assert!(device.connected);
        assert_eq!(device.battery, None);
        assert!(events.iter().any(|event| matches!(
            event,
            BackendEvent::Error(message) if message.contains("Percentage")
        )));
    }

    #[test]
    fn battery_properties_changed_malformed_emits_error_and_keeps_cached_battery() {
        let mut state = SignalState::new();
        add_device(&mut state, false, 40);
        let events = state.properties_changed(
            DEVICE,
            "org.bluez.Battery1",
            props(vec![("Percentage", text("high"))]),
            &[],
        );
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], BackendEvent::Error(message) if message.contains("Percentage")));
        let device_events = state.properties_changed(
            DEVICE,
            "org.bluez.Device1",
            props(vec![("Connected", OwnedValue::from(true))]),
            &[],
        );
        let BackendEvent::Device(device) = &device_events[0] else {
            panic!("expected a Device event");
        };
        assert_eq!(device.battery, Some(40));
    }
}
