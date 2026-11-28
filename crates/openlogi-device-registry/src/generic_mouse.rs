//! Classification and filtering policy for generic third-party HID mice.
//!
//! OpenLogi supports host-side remapping, gestures, Actions Ring, per-app
//! profiles, and software scroll controls on standard HID mice beyond
//! Logitech's HID++ hardware. Both standalone HID enumeration
//! (`openlogi-device`) and OS input-hook attribution (`openlogi-hook`) consume
//! this module as the single source of truth so discovery and runtime
//! remapping never disagree on which devices belong to OpenLogi.

use crate::LOGITECH_VENDOR_ID;

/// Driver identifier assigned to generic third-party HID mice discovered via
/// their standard Generic Desktop Mouse top-level collection.
pub const GENERIC_MOUSE_DRIVER_ID: &str = "generic-hid-mouse";

/// HID Usage Page: Generic Desktop Controls (`0x0001`).
pub const HID_USAGE_PAGE_GENERIC_DESKTOP: u16 = 0x0001;

/// HID Usage ID: Mouse (`0x0002`) under Generic Desktop Controls.
pub const HID_USAGE_MOUSE: u16 = 0x0002;

/// Apple USB vendor ID (`0x05AC`).
pub const APPLE_USB_VENDOR_ID: u16 = 0x05ac;

/// Apple Bluetooth SIG company identifier (`0x004C`).
pub const APPLE_BT_VENDOR_ID: u16 = 0x004c;

/// Substrings (matched ASCII case-insensitively) identifying touch surfaces
/// and Apple touch-scrolling mice whose native gestures must stay untouched.
const TRACKPAD_OR_TOUCH_NEEDLES: &[&str] = &["trackpad", "touchpad", "touch pad", "magic mouse"];

/// Additional substrings (matched ASCII case-insensitively) identifying
/// non-mouse pointing hardware or OpenLogi's own virtual devices that must
/// never be discovered as generic mice or intercepted by the input hook.
const EXTRA_EXCLUDED_NEEDLES: &[&str] = &[
    "trackpoint",
    "pointing stick",
    "touchscreen",
    "touch screen",
    "digitizer",
    "stylus",
    "pen tablet",
    "openlogi",
];

/// Whether `vendor_id` belongs to a vendor excluded from generic mouse
/// handling: synthetic zero vendor IDs and Apple's built-in / Magic pointer
/// hardware.
#[must_use]
pub const fn is_excluded_mouse_vendor(vendor_id: u16) -> bool {
    matches!(vendor_id, 0x0000 | APPLE_USB_VENDOR_ID | APPLE_BT_VENDOR_ID)
}

/// Whether `name` identifies a trackpad, touchpad, or Apple Magic Mouse whose
/// native touch/scroll gestures OpenLogi must never intercept.
#[must_use]
pub fn is_trackpad_or_touch_name(name: &str) -> bool {
    TRACKPAD_OR_TOUCH_NEEDLES
        .iter()
        .any(|needle| contains_ascii_ignore_case(name, needle))
}

/// Whether `name` identifies a device that must never be treated as a
/// remappable mouse (trackpads, Magic Mouse, TrackPoints, touchscreens, pen
/// tablets, or OpenLogi's own virtual devices).
#[must_use]
pub fn is_excluded_mouse_name(name: &str) -> bool {
    is_trackpad_or_touch_name(name)
        || EXTRA_EXCLUDED_NEEDLES
            .iter()
            .any(|needle| contains_ascii_ignore_case(name, needle))
}

/// Whether a HID node qualifies as a generic third-party HID mouse.
///
/// Logitech devices (`0x046D`) are excluded here because they are owned by the
/// HID++ and Logitech standalone drivers; built-in Apple/synthetic devices and
/// touch/virtual devices are excluded by vendor and product name.
#[must_use]
pub fn is_generic_hid_mouse(
    vendor_id: u16,
    usage_page: u16,
    usage_id: u16,
    name: Option<&str>,
) -> bool {
    usage_page == HID_USAGE_PAGE_GENERIC_DESKTOP
        && usage_id == HID_USAGE_MOUSE
        && vendor_id != LOGITECH_VENDOR_ID
        && !is_excluded_mouse_vendor(vendor_id)
        && !name.is_some_and(is_excluded_mouse_name)
}

/// Whether an OS input-hook event attributed to `(vendor_id, name)` may be
/// remapped or have mouse-wheel transforms applied.
///
/// Permits both Logitech mice and standard third-party external mice while
/// failing closed on unattributed sources (except explicit Logitech product
/// names when the OS omits a vendor ID) and excluding trackpads, Magic Mouse,
/// Apple/zero-VID system devices, and OpenLogi's own virtual devices.
#[must_use]
pub fn is_remappable_mouse_source(vendor_id: Option<u32>, name: Option<&str>) -> bool {
    if name.is_some_and(is_excluded_mouse_name) {
        return false;
    }
    if let Some(vid) = vendor_id {
        if vid == u32::from(LOGITECH_VENDOR_ID) {
            return true;
        }
        return u16::try_from(vid).is_ok_and(|vid| !is_excluded_mouse_vendor(vid));
    }
    name.is_some_and(|name| {
        contains_ascii_ignore_case(name, "logitech") || starts_with_ascii_ignore_case(name, "logi ")
    })
}

fn contains_ascii_ignore_case(haystack: &str, needle: &str) -> bool {
    let hay = haystack.as_bytes();
    let pat = needle.as_bytes();
    if pat.is_empty() {
        return true;
    }
    hay.windows(pat.len())
        .any(|window| window.eq_ignore_ascii_case(pat))
}

fn starts_with_ascii_ignore_case(haystack: &str, prefix: &str) -> bool {
    let hay = haystack.as_bytes();
    let pat = prefix.as_bytes();
    hay.len() >= pat.len() && hay[..pat.len()].eq_ignore_ascii_case(pat)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn third_party_bluetooth_mouse_is_discovered_and_remappable() {
        assert!(is_generic_hid_mouse(
            0x1235,
            HID_USAGE_PAGE_GENERIC_DESKTOP,
            HID_USAGE_MOUSE,
            Some("BT5.0 Mouse"),
        ));
        assert!(is_remappable_mouse_source(
            Some(0x1235),
            Some("BT5.0 Mouse"),
        ));
    }

    #[test]
    fn logitech_is_excluded_from_generic_discovery_but_stays_remappable() {
        assert!(!is_generic_hid_mouse(
            LOGITECH_VENDOR_ID,
            HID_USAGE_PAGE_GENERIC_DESKTOP,
            HID_USAGE_MOUSE,
            Some("MX Master 3S"),
        ));
        assert!(is_remappable_mouse_source(
            Some(u32::from(LOGITECH_VENDOR_ID)),
            Some("MX Master 3S"),
        ));
        assert!(is_remappable_mouse_source(
            None,
            Some("Logitech USB Receiver"),
        ));
        assert!(is_remappable_mouse_source(None, Some("Logi Bolt Receiver")));
    }

    #[test]
    fn apple_and_zero_vendor_devices_are_excluded() {
        for vid in [0x0000, APPLE_USB_VENDOR_ID, APPLE_BT_VENDOR_ID] {
            assert!(!is_generic_hid_mouse(
                vid,
                HID_USAGE_PAGE_GENERIC_DESKTOP,
                HID_USAGE_MOUSE,
                Some("Mouse"),
            ));
            assert!(!is_remappable_mouse_source(
                Some(u32::from(vid)),
                Some("Mouse")
            ));
        }
        assert!(!is_remappable_mouse_source(
            Some(u32::from(APPLE_USB_VENDOR_ID)),
            Some("Magic Mouse"),
        ));
    }

    #[test]
    fn trackpads_touch_surfaces_and_virtual_devices_are_excluded() {
        for name in [
            "Apple Internal Keyboard / Trackpad",
            "Synaptics TouchPad",
            "ELAN Touch Pad",
            "Magic Mouse",
            "TPPS/2 IBM TrackPoint",
            "OpenLogi Virtual Keyboard",
            "OpenLogi Pass-Through Mouse",
            "Wacom Pen Tablet",
            "USB Touchscreen",
        ] {
            assert!(
                !is_generic_hid_mouse(
                    0x1235,
                    HID_USAGE_PAGE_GENERIC_DESKTOP,
                    HID_USAGE_MOUSE,
                    Some(name),
                ),
                "{name} must not be discovered as a generic mouse"
            );
            assert!(
                !is_remappable_mouse_source(Some(0x1235), Some(name)),
                "{name} must not be remappable"
            );
        }
    }

    #[test]
    fn non_mouse_hid_collections_and_unattributed_sources_fail_closed() {
        assert!(!is_generic_hid_mouse(
            0x1235,
            HID_USAGE_PAGE_GENERIC_DESKTOP,
            0x0006,
            Some("Keyboard"),
        ));
        assert!(!is_remappable_mouse_source(None, None));
        assert!(!is_remappable_mouse_source(None, Some("BT5.0 Mouse")));
    }
}
