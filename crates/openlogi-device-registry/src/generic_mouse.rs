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

/// HID Usage Page: Button (`0x0009`).
const HID_USAGE_PAGE_BUTTON: u16 = 0x0009;

/// HID Usage Page: Consumer (`0x000C`).
const HID_USAGE_PAGE_CONSUMER: u16 = 0x000c;

/// HID Usage ID: AC Pan (`0x0238`) under Consumer — standard horizontal wheel.
const HID_USAGE_AC_PAN: u16 = 0x0238;

/// Maximum number of standard HID mouse buttons OpenLogi models (`1..=16`).
pub const MAX_GENERIC_MOUSE_BUTTONS: u8 = 16;

/// Hardware button and wheel facts parsed from a mouse's USB/BLE HID Report
/// Descriptor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HidMouseDescriptor {
    /// Highest standard HID Button usage (`Usage Page 0x09`) declared as a
    /// non-constant Input field inside a Generic Desktop Mouse (`0x01/0x02`)
    /// application collection, clamped to `1..=MAX_GENERIC_MOUSE_BUTTONS`.
    pub button_count: u8,
    /// Whether any Mouse collection in the descriptor declares a horizontal
    /// scroll axis (`Consumer 0x0C / AC Pan 0x0238`).
    pub horizontal_wheel: bool,
}

#[derive(Clone, Copy, Default)]
struct HidGlobalState {
    usage_page: u16,
    report_count: u32,
}

struct HidDescriptorParser {
    global: HidGlobalState,
    stack: [HidGlobalState; 8],
    stack_len: usize,
    usages: [(u16, u16); 32],
    usages_len: usize,
    usage_min: Option<(u16, u16)>,
    usage_max: Option<(u16, u16)>,
    collection_depth: usize,
    mouse_depth: Option<usize>,
    saw_mouse_collection: bool,
    max_button: u32,
    horizontal_wheel: bool,
}

impl HidDescriptorParser {
    fn new() -> Self {
        Self {
            global: HidGlobalState::default(),
            stack: [HidGlobalState::default(); 8],
            stack_len: 0,
            usages: [(0, 0); 32],
            usages_len: 0,
            usage_min: None,
            usage_max: None,
            collection_depth: 0,
            mouse_depth: None,
            saw_mouse_collection: false,
            max_button: 0,
            horizontal_wheel: false,
        }
    }

    fn decode_usage(&self, raw: u32, payload_size: usize) -> (u16, u16) {
        if payload_size == 4 {
            ((raw >> 16) as u16, (raw & 0xffff) as u16)
        } else {
            (self.global.usage_page, (raw & 0xffff) as u16)
        }
    }

    fn record_input(&mut self, value: u32) {
        // Bit 0 == 0 means Data (not Constant padding).
        if self.mouse_depth.is_none() || (value & 0x01) != 0 || self.global.report_count == 0 {
            return;
        }
        if let (Some((min_page, min_id)), Some((max_page, max_id))) =
            (self.usage_min, self.usage_max)
            && min_page == max_page
            && max_id >= min_id
        {
            if min_page == HID_USAGE_PAGE_BUTTON && max_id > 0 {
                let spanned =
                    u32::from(min_id).saturating_add(self.global.report_count.saturating_sub(1));
                self.max_button = self.max_button.max(u32::from(max_id).min(spanned));
            } else if min_page == HID_USAGE_PAGE_CONSUMER
                && (min_id..=max_id).contains(&HID_USAGE_AC_PAN)
            {
                self.horizontal_wheel = true;
            }
        }
        for &(page, usage) in &self.usages[..self.usages_len] {
            if page == HID_USAGE_PAGE_BUTTON && usage > 0 {
                self.max_button = self.max_button.max(u32::from(usage));
            } else if page == HID_USAGE_PAGE_CONSUMER && usage == HID_USAGE_AC_PAN {
                self.horizontal_wheel = true;
            }
        }
    }

    fn apply_main(&mut self, tag: u8, value: u32) {
        match tag {
            0x8 => self.record_input(value),
            0xa => {
                self.collection_depth += 1;
                if value == 0x01
                    && self.mouse_depth.is_none()
                    && self.usages_len > 0
                    && self.usages[0] == (HID_USAGE_PAGE_GENERIC_DESKTOP, HID_USAGE_MOUSE)
                {
                    self.mouse_depth = Some(self.collection_depth);
                    self.saw_mouse_collection = true;
                }
            }
            0xc => {
                if self.mouse_depth == Some(self.collection_depth) {
                    self.mouse_depth = None;
                }
                self.collection_depth = self.collection_depth.saturating_sub(1);
            }
            _ => {}
        }
        self.usages_len = 0;
        self.usage_min = None;
        self.usage_max = None;
    }

    fn apply_global(&mut self, tag: u8, value: u32) {
        match tag {
            0x0 => self.global.usage_page = (value & 0xffff) as u16,
            0x9 => self.global.report_count = value,
            0xa if self.stack_len < self.stack.len() => {
                self.stack[self.stack_len] = self.global;
                self.stack_len += 1;
            }
            0xb if self.stack_len > 0 => {
                self.stack_len -= 1;
                self.global = self.stack[self.stack_len];
            }
            _ => {}
        }
    }

    fn apply_local(&mut self, tag: u8, value: u32, size: usize) {
        match tag {
            0x0 if self.usages_len < self.usages.len() => {
                self.usages[self.usages_len] = self.decode_usage(value, size);
                self.usages_len += 1;
            }
            0x1 => self.usage_min = Some(self.decode_usage(value, size)),
            0x2 => self.usage_max = Some(self.decode_usage(value, size)),
            _ => {}
        }
    }

    fn finish(self) -> Option<HidMouseDescriptor> {
        if !self.saw_mouse_collection || self.max_button == 0 {
            return None;
        }
        let button_count = u8::try_from(self.max_button.min(u32::from(MAX_GENERIC_MOUSE_BUTTONS)))
            .unwrap_or(MAX_GENERIC_MOUSE_BUTTONS);
        Some(HidMouseDescriptor {
            button_count,
            horizontal_wheel: self.horizontal_wheel,
        })
    }
}

/// Parse a raw USB/BLE HID 1.11 Report Descriptor to discover how many
/// standard mouse buttons (`Usage Page 0x09`) a generic mouse declares.
///
/// Inspects only `Generic Desktop (0x01) / Mouse (0x02)` Application
/// Collections so composite descriptors (such as mice with an auxiliary
/// keyboard or vendor collection) never skew the button count. Returns `None`
/// when the descriptor contains no Mouse application collection or declares no
/// button inputs.
#[must_use]
pub fn parse_hid_mouse_descriptor(bytes: &[u8]) -> Option<HidMouseDescriptor> {
    let mut parser = HidDescriptorParser::new();
    let mut i = 0;
    while i < bytes.len() {
        let prefix = bytes[i];
        i += 1;

        // Long item (USB HID 1.11 §6.2.2.3): 0xFE, bDataSize, bLongItemTag, data...
        if prefix == 0xfe {
            let Some(&data_size) = bytes.get(i) else {
                break;
            };
            i = i.saturating_add(2 + usize::from(data_size));
            continue;
        }

        let size: usize = match prefix & 0x03 {
            0 => 0,
            1 => 1,
            2 => 2,
            _ => 4,
        };
        if i + size > bytes.len() {
            break;
        }
        let mut value: u32 = 0;
        for (shift, &byte) in bytes[i..i + size].iter().enumerate() {
            value |= u32::from(byte) << (shift * 8);
        }
        i += size;

        let item_type = (prefix >> 2) & 0x03;
        let tag = (prefix >> 4) & 0x0f;
        match item_type {
            0 => parser.apply_main(tag, value),
            1 => parser.apply_global(tag, value),
            2 => parser.apply_local(tag, value, size),
            _ => {}
        }
    }

    parser.finish()
}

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

    #[test]
    fn parses_standard_five_and_eight_button_mouse_descriptors() {
        // Minimal 5-button mouse descriptor with 3 bits of constant padding.
        let five_button = [
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x02, // Usage (Mouse)
            0xa1, 0x01, // Collection (Application)
            0x09, 0x01, //   Usage (Pointer)
            0xa1, 0x00, //   Collection (Physical)
            0x05, 0x09, //     Usage Page (Button)
            0x19, 0x01, //     Usage Minimum (1)
            0x29, 0x05, //     Usage Maximum (5)
            0x95, 0x05, //     Report Count (5)
            0x75, 0x01, //     Report Size (1)
            0x81, 0x02, //     Input (Data, Variable, Absolute)
            0x95, 0x01, //     Report Count (1)
            0x75, 0x03, //     Report Size (3)
            0x81, 0x01, //     Input (Constant)
            0xc0, //         End Collection
            0xc0, //       End Collection
        ];
        assert_eq!(
            parse_hid_mouse_descriptor(&five_button),
            Some(HidMouseDescriptor {
                button_count: 5,
                horizontal_wheel: false,
            })
        );

        // 8-button gaming mouse with AC Pan (0x0238) horizontal wheel.
        let eight_button_with_pan = [
            0x05, 0x01, // Usage Page (Generic Desktop)
            0x09, 0x02, // Usage (Mouse)
            0xa1, 0x01, // Collection (Application)
            0x05, 0x09, //   Usage Page (Button)
            0x19, 0x01, //   Usage Minimum (1)
            0x29, 0x08, //   Usage Maximum (8)
            0x95, 0x08, //   Report Count (8)
            0x81, 0x02, //   Input (Data, Variable)
            0x05, 0x0c, //   Usage Page (Consumer)
            0x0a, 0x38, 0x02, // Usage (AC Pan)
            0x95, 0x01, //   Report Count (1)
            0x81, 0x06, //   Input (Data, Variable, Relative)
            0xc0, //       End Collection
        ];
        assert_eq!(
            parse_hid_mouse_descriptor(&eight_button_with_pan),
            Some(HidMouseDescriptor {
                button_count: 8,
                horizontal_wheel: true,
            })
        );
    }

    #[test]
    fn descriptor_parser_ignores_non_mouse_collections_and_clamps_high_counts() {
        // Composite descriptor: Keyboard collection (24 buttons!) + 3-button Mouse.
        let composite = [
            0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, // Keyboard Application
            0x05, 0x09, 0x19, 0x01, 0x29, 0x18, 0x95, 0x18, 0x81, 0x02, // 24 buttons
            0xc0, // End Keyboard
            0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, // Mouse Application
            0x05, 0x09, 0x19, 0x01, 0x29, 0x03, 0x95, 0x03, 0x81, 0x02, // 3 buttons
            0xc0, // End Mouse
        ];
        assert_eq!(
            parse_hid_mouse_descriptor(&composite),
            Some(HidMouseDescriptor {
                button_count: 3,
                horizontal_wheel: false,
            })
        );

        // 24-button mouse clamps to MAX_GENERIC_MOUSE_BUTTONS (16).
        let mmo_mouse = [
            0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, // Mouse Application
            0x05, 0x09, 0x19, 0x01, 0x29, 0x18, 0x95, 0x18, 0x81, 0x02, // 24 buttons
            0xc0,
        ];
        assert_eq!(
            parse_hid_mouse_descriptor(&mmo_mouse),
            Some(HidMouseDescriptor {
                button_count: MAX_GENERIC_MOUSE_BUTTONS,
                horizontal_wheel: false,
            })
        );

        assert_eq!(parse_hid_mouse_descriptor(&[]), None);
    }
}
