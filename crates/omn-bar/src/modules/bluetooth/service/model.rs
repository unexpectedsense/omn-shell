//! The pure Bluetooth model: adapters, devices, kind mapping and ordering.
//!
//! This module is the service layer's data contract: it has no Rune or D-Bus
//! dependencies, so the provider, backend parsers and panel tests can all share
//! one plain representation.

pub type AdapterId = String;
pub type DeviceId = String;

/// A plain displayable error from a backend operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActionError(pub String);

impl ActionError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for ActionError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ActionError {}

impl From<String> for ActionError {
    fn from(message: String) -> Self {
        Self(message)
    }
}

impl From<&str> for ActionError {
    fn from(message: &str) -> Self {
        Self(message.to_owned())
    }
}

/// The device category decoded from the Bluetooth Class of Device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceKind {
    Computer,
    Phone,
    Modem,
    Network,
    Headset,
    Speakers,
    Headphones,
    Audio,
    Video,
    GamingInput,
    Remote,
    Keyboard,
    Mouse,
    Tablet,
    Printer,
    Scanner,
    Camera,
    Monitor,
    Wearable,
    Toy,
    Unknown,
}

impl DeviceKind {
    /// Decode the Bluetooth base/device class bits.
    ///
    /// The 24-bit Class of Device holds the major device class in bits 8..=12
    /// and the minor device class in bits 2..=7.
    pub fn from_class(class: u32) -> Self {
        let major = (class >> 8) & 0x1f;
        let minor = (class >> 2) & 0x3f;
        match major {
            0x01 => match minor {
                0x06 => Self::Wearable,
                0x07 => Self::Tablet,
                _ => Self::Computer,
            },
            0x02 => match minor {
                0x04 => Self::Modem,
                _ => Self::Phone,
            },
            0x03 => Self::Network,
            0x04 => Self::audio_video(minor),
            0x05 => Self::peripheral(minor),
            0x06 => match minor {
                0x04 => Self::Monitor,
                0x08 => Self::Camera,
                0x10 => Self::Scanner,
                0x20 => Self::Printer,
                _ => Self::Unknown,
            },
            0x07 => Self::Wearable,
            0x08 => Self::Toy,
            _ => Self::Unknown,
        }
    }

    fn audio_video(minor: u32) -> Self {
        match minor {
            1 | 2 => Self::Headset,
            5 => Self::Speakers,
            6 => Self::Headphones,
            11 | 12 | 13 => Self::Video,
            _ => Self::Audio,
        }
    }

    fn peripheral(minor: u32) -> Self {
        match minor & 0x30 {
            0x10 => Self::Keyboard,
            0x20 => Self::Mouse,
            0x30 => Self::Keyboard,
            _ => match minor & 0x0f {
                1 | 2 => Self::GamingInput,
                3 => Self::Remote,
                5 => Self::Tablet,
                _ => Self::Unknown,
            },
        }
    }

    /// The short human-readable category used in the UI.
    #[cfg(test)]
    pub fn label(self) -> &'static str {
        match self {
            Self::Computer => "Computer",
            Self::Phone => "Phone",
            Self::Modem => "Modem",
            Self::Network => "Network",
            Self::Headset => "Headset",
            Self::Speakers => "Speakers",
            Self::Headphones => "Headphones",
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::GamingInput => "Gaming input",
            Self::Remote => "Remote",
            Self::Keyboard => "Keyboard",
            Self::Mouse => "Mouse",
            Self::Tablet => "Tablet",
            Self::Printer => "Printer",
            Self::Scanner => "Scanner",
            Self::Camera => "Camera",
            Self::Monitor => "Monitor",
            Self::Wearable => "Wearable",
            Self::Toy => "Toy",
            Self::Unknown => "Unknown",
        }
    }
}

/// One BlueZ adapter.
#[derive(Clone, Debug, PartialEq)]
pub struct Adapter {
    pub id: AdapterId,
    pub name: String,
    pub alias: String,
    pub address: String,
    pub powered: bool,
    pub discovering: bool,
    pub discoverable: bool,
    pub pairable: bool,
}

/// One BlueZ device as the provider stores it.
#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: DeviceId,
    pub adapter_id: AdapterId,
    pub name: Option<String>,
    pub alias: Option<String>,
    pub address: String,
    pub kind: DeviceKind,
    pub connected: bool,
    pub paired: bool,
    pub bonded: bool,
    pub trusted: bool,
    pub blocked: bool,
    pub legacy_pairing: bool,
    pub rssi: Option<i16>,
    pub battery: Option<u8>,
    pub uuids: Vec<String>,
    pub connecting: bool,
    pub pairing: bool,
}

fn non_empty(value: Option<&str>) -> Option<&str> {
    value.filter(|text| !text.trim().is_empty())
}

impl Device {
    /// The name shown in the list: a non-empty alias, else a non-empty name,
    /// else the address.
    pub fn display_name(&self) -> &str {
        non_empty(self.alias.as_deref())
            .or_else(|| non_empty(self.name.as_deref()))
            .unwrap_or(&self.address)
    }

    /// A discovered device that has no name and is not one of the user's
    /// known/connected devices; hidden unless the panel reveals unnamed devices.
    pub fn is_unnamed_discovered(&self) -> bool {
        !self.paired
            && !self.bonded
            && !self.trusted
            && !self.connected
            && non_empty(self.name.as_deref()).is_none()
            && non_empty(self.alias.as_deref()).is_none()
    }
}

/// The devices to show in the panel, filtered and ordered paired → connected
/// → display name (case-insensitive) → address.
pub fn visible_devices(devices: &[Device], show_unnamed: bool) -> Vec<Device> {
    let mut visible: Vec<Device> = devices
        .iter()
        .filter(|device| show_unnamed || !device.is_unnamed_discovered())
        .cloned()
        .collect();
    visible.sort_by(|left, right| {
        (!left.paired)
            .cmp(&(!right.paired))
            .then_with(|| (!left.connected).cmp(&(!right.connected)))
            .then_with(|| {
                left.display_name()
                    .to_lowercase()
                    .cmp(&right.display_name().to_lowercase())
            })
            .then_with(|| left.address.cmp(&right.address))
    });
    visible
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: Option<&str>, alias: Option<&str>, address: &str) -> Device {
        Device {
            id: id.to_owned(),
            adapter_id: "/org/bluez/hci0".to_owned(),
            name: name.map(str::to_owned),
            alias: alias.map(str::to_owned),
            address: address.to_owned(),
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

    #[test]
    fn device_class_maps_to_kinds() {
        assert_eq!(DeviceKind::from_class(0x240418), DeviceKind::Headphones);
        assert_eq!(DeviceKind::from_class(0x240404), DeviceKind::Headset);
        assert_eq!(DeviceKind::from_class(0x240414), DeviceKind::Speakers);
        assert_eq!(DeviceKind::from_class(0x24042c), DeviceKind::Video);
        assert_eq!(DeviceKind::from_class(0x240410), DeviceKind::Audio);
        assert_eq!(DeviceKind::from_class(0x000000), DeviceKind::Unknown);
    }

    #[test]
    fn imaging_class_maps_to_standard_minor_kinds() {
        assert_eq!(DeviceKind::from_class(0x0610), DeviceKind::Monitor);
        assert_eq!(DeviceKind::from_class(0x0620), DeviceKind::Camera);
        assert_eq!(DeviceKind::from_class(0x0640), DeviceKind::Scanner);
        assert_eq!(DeviceKind::from_class(0x0680), DeviceKind::Printer);
        assert_eq!(DeviceKind::from_class(0x0690), DeviceKind::Unknown);
    }

    #[test]
    fn wearable_computer_class_maps_to_wearable() {
        assert_eq!(DeviceKind::from_class(0x0118), DeviceKind::Wearable);
    }

    #[test]
    fn labels_are_present_for_every_kind() {
        let kinds = [
            DeviceKind::Computer,
            DeviceKind::Phone,
            DeviceKind::Modem,
            DeviceKind::Network,
            DeviceKind::Headset,
            DeviceKind::Speakers,
            DeviceKind::Headphones,
            DeviceKind::Audio,
            DeviceKind::Video,
            DeviceKind::GamingInput,
            DeviceKind::Remote,
            DeviceKind::Keyboard,
            DeviceKind::Mouse,
            DeviceKind::Tablet,
            DeviceKind::Printer,
            DeviceKind::Scanner,
            DeviceKind::Camera,
            DeviceKind::Monitor,
            DeviceKind::Wearable,
            DeviceKind::Toy,
            DeviceKind::Unknown,
        ];
        for kind in kinds {
            assert!(!kind.label().is_empty(), "{kind:?} has no label");
        }
        assert_eq!(DeviceKind::Unknown.label(), "Unknown");
    }

    #[test]
    fn display_name_prefers_alias_then_name_then_address() {
        assert_eq!(
            device("d", Some("Name"), Some("Alias"), "AA:BB").display_name(),
            "Alias"
        );
        assert_eq!(
            device("d", Some("Name"), Some(""), "AA:BB").display_name(),
            "Name"
        );
        assert_eq!(device("d", None, None, "AA:BB").display_name(), "AA:BB");
        assert_eq!(
            device("d", Some(""), Some("   "), "AA:BB").display_name(),
            "AA:BB"
        );
    }

    #[test]
    fn only_unknown_unconnected_devices_without_a_name_are_unnamed_discovered() {
        let unnamed = device("d", None, None, "AA:BB");
        assert!(unnamed.is_unnamed_discovered());
        assert!(!device("d", Some("Name"), None, "AA:BB").is_unnamed_discovered());
        assert!(!device("d", None, Some("Alias"), "AA:BB").is_unnamed_discovered());

        for mut flags in [unnamed.clone()] {
            flags.paired = true;
            assert!(!flags.is_unnamed_discovered());
            flags.paired = false;
            flags.bonded = true;
            assert!(!flags.is_unnamed_discovered());
            flags.bonded = false;
            flags.trusted = true;
            assert!(!flags.is_unnamed_discovered());
            flags.trusted = false;
            flags.connected = true;
            assert!(!flags.is_unnamed_discovered());
        }
    }

    #[test]
    fn visible_devices_hides_unnamed_by_default_and_shows_them_with_the_toggle() {
        let named = device("named", Some("Headphones"), None, "AA:BB");
        let unnamed = device("unnamed", None, None, "CC:DD");
        let devices = vec![named.clone(), unnamed.clone()];

        assert_eq!(visible_devices(&devices, false), vec![named.clone()]);
        assert_eq!(visible_devices(&devices, true).len(), 2);
        assert!(visible_devices(&devices, true).contains(&unnamed));
    }

    #[test]
    fn visible_devices_order_paired_then_connected_then_name_then_address() {
        let mut paired_connected_b = device("1", Some("bravo"), None, "01");
        paired_connected_b.paired = true;
        paired_connected_b.connected = true;

        let mut paired_disconnected = device("2", Some("alpha"), None, "02");
        paired_disconnected.paired = true;

        let mut paired_connected_a = device("3", Some("Alpha"), None, "03");
        paired_connected_a.paired = true;
        paired_connected_a.connected = true;

        let mut connected = device("4", Some("Zulu"), None, "04");
        connected.connected = true;

        let disconnected_b = device("5", Some("beta"), None, "05");
        let disconnected_a2 = device("6", Some("Alpha"), None, "06");
        let disconnected_a1 = device("7", Some("alpha"), None, "01");

        let devices = vec![
            disconnected_b.clone(),
            disconnected_a2.clone(),
            connected.clone(),
            paired_disconnected.clone(),
            paired_connected_b.clone(),
            disconnected_a1.clone(),
            paired_connected_a.clone(),
        ];

        let ordered = visible_devices(&devices, false);
        let ids: Vec<&str> = ordered.iter().map(|d| d.id.as_str()).collect();
        assert_eq!(ids, vec!["3", "1", "2", "4", "7", "6", "5"]);
    }
}
