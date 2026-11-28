//! Host HID Report Descriptor reads for generic mouse capability discovery.
//!
//! Reads the raw descriptor bytes without opening the HID device exclusively,
//! so enumeration never collides with OS mouse drivers or third-party tools.

use async_hid::DeviceId;

/// Read the raw USB/BLE HID Report Descriptor for `id`, when the host exposes
/// it without opening the device.
pub(super) fn read_report_descriptor(id: &DeviceId) -> Option<Vec<u8>> {
    read_platform_descriptor(id)
}

#[cfg(target_os = "macos")]
#[expect(
    unsafe_code,
    reason = "IOKit registry lookup for a HID device's ReportDescriptor property via objc2-io-kit"
)]
fn read_platform_descriptor(id: &DeviceId) -> Option<Vec<u8>> {
    use std::num::NonZeroU32;

    use objc2_core_foundation::{CFData, CFDictionary, CFRetained, CFString};
    use objc2_io_kit::{
        IOObjectRelease, IORegistryEntryCreateCFProperty, IORegistryEntryIDMatching,
        IOServiceGetMatchingService, io_object_t, kIOMainPortDefault,
    };

    struct IoObject(NonZeroU32);
    impl Drop for IoObject {
        fn drop(&mut self) {
            let _ = IOObjectRelease(self.0.get());
        }
    }

    let &DeviceId::RegistryEntryId(entry_id) = id else {
        return None;
    };

    // SAFETY: `IORegistryEntryIDMatching` returns a +1 matching dictionary
    // adopted by `CFRetained`.
    let matching = unsafe { IORegistryEntryIDMatching(entry_id) }?;
    let matching = CFRetained::<CFDictionary>::from(&*matching);
    // SAFETY: `kIOMainPortDefault` is IOKit's default port; `matching` is
    // consumed by value and the returned service is adopted into `IoObject`.
    let raw_service: io_object_t =
        unsafe { IOServiceGetMatchingService(kIOMainPortDefault, Some(matching)) };
    let service = NonZeroU32::new(raw_service).map(IoObject)?;

    let key = CFString::from_static_str("ReportDescriptor");
    // SAFETY: `service` is a live IOKit registry entry; `key` is a valid
    // CFString; returns a +1 CFType adopted by `CFRetained`.
    let prop = unsafe { IORegistryEntryCreateCFProperty(service.0.get(), Some(&key), None, 0) }?;
    let data = prop.downcast::<CFData>().ok()?;
    Some(data.to_vec())
}

#[cfg(target_os = "linux")]
fn read_platform_descriptor(id: &DeviceId) -> Option<Vec<u8>> {
    let DeviceId::DevPath(dev_path) = id else {
        return None;
    };
    let node_name = dev_path.file_name()?.to_str()?;
    std::fs::read(format!(
        "/sys/class/hidraw/{node_name}/device/report_descriptor"
    ))
    .ok()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn read_platform_descriptor(_id: &DeviceId) -> Option<Vec<u8>> {
    None
}
