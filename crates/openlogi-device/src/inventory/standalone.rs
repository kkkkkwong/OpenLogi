//! Discovery of standalone raw-HID devices.

use std::collections::{HashMap, HashSet};

use openlogi_core::device::{Capabilities, DeviceKind, RawDeviceAddress, StandaloneDevice};
use openlogi_device_registry::g600::{G600_DRIVER_ID, G600_NAME, matches_g600};
use openlogi_device_registry::generic_mouse::{
    GENERIC_MOUSE_DRIVER_ID, HID_USAGE_PAGE_GENERIC_DESKTOP, is_generic_hid_mouse,
    parse_hid_mouse_descriptor,
};
use openlogi_device_registry::headset::{GAMING_HEADSET_DRIVER_ID, find_gaming_headset};
use openlogi_device_registry::litra::find_litra;

use super::InventoryError;
use crate::backend::HidBackend;
use crate::write::litra_capabilities;

/// HID Usage ID: Keyboard (`0x0006`) under Generic Desktop Controls (`0x0001`).
const HID_USAGE_KEYBOARD: u16 = 0x0006;

/// Enumerate recognized standalone devices without probing them as HID++.
///
/// The returned descriptors are intentionally separate from receiver
/// inventories. A raw device has no HID++ pairing slot and must be routed by
/// its full HID identity tuple.
pub async fn enumerate_standalone(
    backend: &dyn HidBackend,
) -> Result<Vec<StandaloneDevice>, InventoryError> {
    let nodes = backend.enumerate().await?;
    let devices =
        collect_standalone_devices_with_descriptors(&nodes, |node| backend.report_descriptor(node));
    validate_no_ambiguous_nodes(&devices)?;
    Ok(devices)
}

#[cfg(test)]
fn collect_standalone_devices(nodes: &[crate::backend::NodeInfo]) -> Vec<StandaloneDevice> {
    collect_standalone_devices_with_descriptors(nodes, |_| None)
}

fn collect_standalone_devices_with_descriptors(
    nodes: &[crate::backend::NodeInfo],
    mut read_descriptor: impl FnMut(&crate::backend::NodeInfo) -> Option<Vec<u8>>,
) -> Vec<StandaloneDevice> {
    // Track OS HID nodes whose primary (first-listed) collection is a Keyboard
    // (0x0001/0x0006). Keyboards with mouse-key or macro support (such as BLE
    // mechanical keyboards or QMK/VIA boards) expose a secondary mouse usage
    // pair on the same OS node and must not be surfaced as generic mice.
    let mut keyboard_primary_nodes = HashSet::new();
    let mut seen_nodes = HashSet::new();
    for node in nodes {
        if seen_nodes.insert(&node.id)
            && node.usage_page == HID_USAGE_PAGE_GENERIC_DESKTOP
            && node.usage_id == HID_USAGE_KEYBOARD
        {
            keyboard_primary_nodes.insert(&node.id);
        }
    }

    let devices: Vec<_> = nodes
        .iter()
        .filter_map(|device| {
            let mut standalone = standalone_device(device)?;
            if standalone.driver_id == GENERIC_MOUSE_DRIVER_ID {
                if keyboard_primary_nodes.contains(&device.id) {
                    return None;
                }
                if let Some(raw) = read_descriptor(device)
                    && let Some(parsed) = parse_hid_mouse_descriptor(&raw)
                {
                    standalone.hid_button_count = Some(parsed.button_count);
                }
            }
            Some(standalone)
        })
        .collect();
    dedup_generic_mice(devices)
}

/// Classifies one enumerated HID node against every standalone driver family
/// OpenLogi recognizes, in precedence order. `None` when no family claims it.
pub(super) fn standalone_device(device: &crate::backend::NodeInfo) -> Option<StandaloneDevice> {
    if let Some(descriptor) = find_litra(
        device.vendor_id,
        device.product_id,
        device.usage_page,
        device.usage_id,
    ) {
        return Some(StandaloneDevice {
            address: RawDeviceAddress {
                vendor_id: device.vendor_id,
                product_id: device.product_id,
                usage_page: device.usage_page,
                usage_id: device.usage_id,
                identity: device.identity(),
            },
            display_name: device.name.clone(),
            manufacturer: device.manufacturer.clone(),
            serial_number: device.serial_number.clone(),
            unit_id: [0; 4],
            kind: DeviceKind::Light,
            online: true,
            capabilities: None,
            light_capabilities: Some(litra_capabilities(descriptor.model)),
            driver_id: descriptor.driver_id.to_owned(),
            registry_model_id: Some(descriptor.registry_model_id.to_owned()),
            hid_button_count: None,
        });
    }

    if let Some(descriptor) = find_gaming_headset(
        device.vendor_id,
        device.product_id,
        device.usage_page,
        device.usage_id,
    ) {
        return Some(StandaloneDevice {
            address: RawDeviceAddress {
                vendor_id: device.vendor_id,
                product_id: device.product_id,
                usage_page: device.usage_page,
                usage_id: device.usage_id,
                identity: device.identity(),
            },
            display_name: descriptor.name.to_owned(),
            manufacturer: device.manufacturer.clone(),
            serial_number: device.serial_number.clone(),
            unit_id: [0; 4],
            kind: DeviceKind::Headset,
            online: true,
            capabilities: None,
            light_capabilities: None,
            driver_id: GAMING_HEADSET_DRIVER_ID.to_owned(),
            registry_model_id: Some(descriptor.registry_model_id.to_owned()),
            hid_button_count: None,
        });
    }

    if matches_g600(
        device.vendor_id,
        device.product_id,
        device.usage_page,
        device.usage_id,
    ) {
        return Some(StandaloneDevice {
            address: RawDeviceAddress {
                vendor_id: device.vendor_id,
                product_id: device.product_id,
                usage_page: device.usage_page,
                usage_id: device.usage_id,
                identity: device.identity(),
            },
            display_name: G600_NAME.to_owned(),
            manufacturer: device.manufacturer.clone(),
            serial_number: device.serial_number.clone(),
            unit_id: [0; 4],
            kind: DeviceKind::Mouse,
            online: true,
            // Measured, not unknown: `None` would make clients presume a
            // mouse's HID++ button and pointer controls this device lacks.
            capabilities: Some(Capabilities::default()),
            light_capabilities: None,
            driver_id: G600_DRIVER_ID.to_owned(),
            registry_model_id: None,
            hid_button_count: None,
        });
    }

    generic_mouse_device(device)
}

fn generic_mouse_device(device: &crate::backend::NodeInfo) -> Option<StandaloneDevice> {
    let trimmed_name = device.name.trim();
    if !is_generic_hid_mouse(
        device.vendor_id,
        device.usage_page,
        device.usage_id,
        (!trimmed_name.is_empty()).then_some(trimmed_name),
    ) {
        return None;
    }
    let serial_number = device
        .serial_number
        .as_deref()
        .map(str::trim)
        .filter(|serial| !serial.is_empty())
        .map(str::to_owned);
    let identity = serial_number.as_deref().map_or_else(
        || "stable:default".to_owned(),
        |serial| format!("serial:{}", serial.to_ascii_lowercase()),
    );
    let display_name = if trimmed_name.is_empty() {
        format!(
            "HID Mouse ({:04x}:{:04x})",
            device.vendor_id, device.product_id
        )
    } else {
        trimmed_name.to_owned()
    };
    Some(StandaloneDevice {
        address: RawDeviceAddress {
            vendor_id: device.vendor_id,
            product_id: device.product_id,
            usage_page: device.usage_page,
            usage_id: device.usage_id,
            identity,
        },
        display_name,
        manufacturer: device.manufacturer.clone(),
        serial_number,
        unit_id: [0; 4],
        kind: DeviceKind::Mouse,
        online: true,
        // Host-side only: measured as empty HID++ capabilities so clients
        // never attempt HID++ reads or writes against a generic mouse.
        capabilities: Some(Capabilities::default()),
        light_capabilities: None,
        driver_id: GENERIC_MOUSE_DRIVER_ID.to_owned(),
        registry_model_id: None,
        hid_button_count: None,
    })
}

/// Collapse duplicate HID interfaces reported for the same generic third-party
/// mouse. Unlike raw-HID writers (such as Litra lights), generic mice are
/// driven purely through the OS input hook and never open a raw HID handle, so
/// duplicate collections sharing the same `(VID, PID, usage, identity)` tuple
/// must collapse to one entry rather than failing enumeration with
/// [`InventoryError::AmbiguousRawDevice`].
fn dedup_generic_mice(devices: Vec<StandaloneDevice>) -> Vec<StandaloneDevice> {
    let mut index_by_key: HashMap<(u16, u16, u16, u16, String), usize> = HashMap::new();
    let mut deduped: Vec<StandaloneDevice> = Vec::with_capacity(devices.len());
    for device in devices {
        if device.driver_id != GENERIC_MOUSE_DRIVER_ID {
            deduped.push(device);
            continue;
        }
        let key = (
            device.address.vendor_id,
            device.address.product_id,
            device.address.usage_page,
            device.address.usage_id,
            device.address.identity.clone(),
        );
        if let Some(&existing_idx) = index_by_key.get(&key) {
            // Keep the highest probed button count when duplicate mouse
            // interfaces collapse into one record.
            let merged = match (
                deduped[existing_idx].hid_button_count,
                device.hid_button_count,
            ) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (Some(a), None) | (None, Some(a)) => Some(a),
                (None, None) => None,
            };
            deduped[existing_idx].hid_button_count = merged;
        } else {
            index_by_key.insert(key, deduped.len());
            deduped.push(device);
        }
    }
    deduped
}

/// Reject multiple nodes that the route cannot distinguish safely.
///
/// A serial-bearing pair is distinguishable even when two identical lights
/// share the same VID/PID/usage tuple. An OS-node identity (`id:…`) is only a
/// transient re-find hint, so two such nodes with the same tuple are
/// indistinguishable and must not be exposed as independently selectable
/// devices.
fn validate_no_ambiguous_nodes(devices: &[StandaloneDevice]) -> Result<(), InventoryError> {
    let mut groups: HashMap<(u16, u16, u16, u16), Vec<&StandaloneDevice>> = HashMap::new();
    for device in devices {
        let address = &device.address;
        groups
            .entry((
                address.vendor_id,
                address.product_id,
                address.usage_page,
                address.usage_id,
            ))
            .or_default()
            .push(device);
    }
    if groups.values().any(|group| {
        if group.len() < 2 {
            return false;
        }
        let identities: HashSet<&str> = group
            .iter()
            .map(|device| device.address.identity.as_str())
            .collect();
        identities.len() != group.len()
            || group
                .iter()
                .any(|device| !device.address.identity.starts_with("serial:"))
    }) {
        return Err(InventoryError::AmbiguousRawDevice);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use openlogi_core::device::{Capabilities, DeviceKind, RawDeviceAddress, StandaloneDevice};

    use crate::backend::{NodeId, NodeInfo};
    use crate::write::matches_litra;

    use super::{
        InventoryError, collect_standalone_devices, dedup_generic_mice, standalone_device,
        validate_no_ambiguous_nodes,
    };

    #[test]
    fn glow_fixture_matches_standalone_driver() {
        assert!(matches_litra(0x046d, 0xc900, 0xff43, 0x0202));
    }

    fn generic_mouse_node(
        id: &str,
        vendor_id: u16,
        product_id: u16,
        name: &str,
        serial_number: Option<&str>,
    ) -> NodeInfo {
        NodeInfo {
            id: NodeId::from(id.to_string()),
            vendor_id,
            product_id,
            usage_page: 0x0001,
            usage_id: 0x0002,
            name: name.into(),
            manufacturer: None,
            serial_number: serial_number.map(str::to_string),
        }
    }

    #[test]
    fn third_party_mouse_is_discovered_with_persistent_stable_identity() {
        let node = generic_mouse_node("bt-node-1", 0x1235, 0xaa22, "BT5.0 Mouse", None);
        let device = standalone_device(&node).expect("generic third-party mouse is recognized");

        assert_eq!(device.kind, DeviceKind::Mouse);
        assert_eq!(device.display_name, "BT5.0 Mouse");
        assert_eq!(device.driver_id, "generic-hid-mouse");
        assert_eq!(device.address.identity, "stable:default");
        assert_eq!(device.capabilities, Some(Capabilities::default()));
        assert!(device.light_capabilities.is_none());

        let stable = openlogi_core::device_order::DeviceStableId::from_parts(
            Some(&device.route()),
            openlogi_core::hid::DIRECT_DEVICE_INDEX,
            device.serial_number.as_deref(),
            device.unit_id,
        );
        assert_eq!(
            stable
                .physical_key()
                .map(openlogi_core::device_order::PhysicalDeviceKey::into_string),
            Some("raw:1235:aa22:0001:0002:stable:default".to_string())
        );
    }

    #[test]
    fn third_party_mouse_prefers_serial_identity_when_present() {
        let node = generic_mouse_node("usb-1", 0x1532, 0x0084, "DeathAdder V2", Some("SN-42A"));
        let device = standalone_device(&node).expect("serial-bearing mouse is recognized");

        assert_eq!(device.address.identity, "serial:sn-42a");
        assert_eq!(device.serial_number.as_deref(), Some("SN-42A"));
    }

    #[test]
    fn duplicate_serial_less_generic_mouse_nodes_dedup_without_ambiguity_error() {
        let a = standalone_device(&generic_mouse_node(
            "iface-1",
            0x1235,
            0xaa22,
            "BT5.0 Mouse",
            None,
        ))
        .unwrap();
        let b = standalone_device(&generic_mouse_node(
            "iface-2",
            0x1235,
            0xaa22,
            "BT5.0 Mouse",
            None,
        ))
        .unwrap();

        let deduped = dedup_generic_mice(vec![a, b]);
        assert_eq!(deduped.len(), 1);
        let validation = validate_no_ambiguous_nodes(&deduped);
        assert!(
            validation.is_ok(),
            "deduped generic mice must pass ambiguity validation: {validation:?}"
        );
    }

    #[test]
    fn keyboard_with_secondary_mouse_collection_is_not_discovered_as_generic_mouse() {
        let keyboard_primary = NodeInfo {
            id: NodeId::from("r108-node".to_string()),
            vendor_id: 0x25a7,
            product_id: 0x2420,
            usage_page: 0x0001,
            usage_id: 0x0006,
            name: "R108 BT5.0".into(),
            manufacturer: None,
            serial_number: None,
        };
        let keyboard_secondary_mouse = NodeInfo {
            usage_id: 0x0002,
            ..keyboard_primary.clone()
        };
        let mouse_primary = generic_mouse_node("bt-mouse", 0x1235, 0xaa22, "BT5.0 Mouse", None);
        let mouse_secondary_keyboard = NodeInfo {
            usage_id: 0x0006,
            ..mouse_primary.clone()
        };

        let devices = collect_standalone_devices(&[
            keyboard_primary,
            keyboard_secondary_mouse,
            mouse_primary,
            mouse_secondary_keyboard,
        ]);
        assert_eq!(devices.len(), 1);
        assert_eq!(devices[0].display_name, "BT5.0 Mouse");
        assert_eq!(devices[0].address.vendor_id, 0x1235);
    }

    #[test]
    fn apple_trackpad_and_logitech_mouse_collections_are_not_generic_mice() {
        assert!(
            standalone_device(&generic_mouse_node(
                "apple-1",
                0x05ac,
                0x030d,
                "Magic Mouse",
                None
            ))
            .is_none()
        );
        assert!(
            standalone_device(&generic_mouse_node(
                "tp-1",
                0x1235,
                0xaa22,
                "USB Trackpad",
                None
            ))
            .is_none()
        );
        assert!(
            standalone_device(&generic_mouse_node(
                "logi-1",
                0x046d,
                0xb034,
                "MX Master 3S",
                None
            ))
            .is_none()
        );
    }

    fn g600_node(usage_page: u16, usage_id: u16) -> NodeInfo {
        NodeInfo {
            id: NodeId::from("g600-node".to_string()),
            vendor_id: 0x046d,
            product_id: 0xc24a,
            usage_page,
            usage_id,
            name: "Logitech Gaming Mouse G600".into(),
            manufacturer: Some("Logitech".into()),
            serial_number: None,
        }
    }

    #[test]
    fn g600_vendor_collection_is_an_identity_only_mouse() {
        let device = standalone_device(&g600_node(0xff80, 0x0080)).expect("G600 is recognized");

        assert_eq!(device.kind, DeviceKind::Mouse);
        assert_eq!(device.display_name, "G600 Gaming Mouse");
        assert_eq!(device.driver_id, "logitech-g600");
        assert_eq!(device.address.identity, "id:g600-node");
        assert_eq!(device.capabilities, Some(Capabilities::default()));
        assert!(device.light_capabilities.is_none());
    }

    #[test]
    fn g600_mouse_and_keyboard_collections_are_ignored() {
        assert!(standalone_device(&g600_node(0x0001, 0x0002)).is_none());
        assert!(standalone_device(&g600_node(0x0001, 0x0006)).is_none());
    }

    fn raw(identity: &str) -> StandaloneDevice {
        StandaloneDevice {
            address: RawDeviceAddress {
                vendor_id: 0x046d,
                product_id: 0xc900,
                usage_page: 0xff43,
                usage_id: 0x0202,
                identity: identity.into(),
            },
            display_name: "Litra Glow".into(),
            manufacturer: Some("Logi".into()),
            serial_number: identity.strip_prefix("serial:").map(str::to_string),
            unit_id: [0; 4],
            kind: DeviceKind::Light,
            online: true,
            capabilities: None,
            light_capabilities: None,
            driver_id: "litra".into(),
            registry_model_id: None,
            hid_button_count: None,
        }
    }

    #[test]
    fn duplicate_transient_nodes_are_rejected() {
        let devices = vec![raw("id:old"), raw("id:new")];
        assert!(matches!(
            validate_no_ambiguous_nodes(&devices),
            Err(InventoryError::AmbiguousRawDevice)
        ));
    }

    #[test]
    fn distinct_serials_can_share_the_same_hid_tuple() {
        let devices = vec![raw("serial:one"), raw("serial:two")];
        let validation = validate_no_ambiguous_nodes(&devices);
        assert!(
            validation.is_ok(),
            "serial-backed nodes stay distinguishable: {validation:?}"
        );
    }
}
