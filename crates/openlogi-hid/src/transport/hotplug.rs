//! Which node connect/disconnect events concern a Logitech or generic HID mouse node.

use std::collections::HashSet;
use std::hash::Hash;
use std::sync::{Mutex, MutexGuard, PoisonError};

use openlogi_device_registry::generic_mouse::is_generic_hid_mouse;

use crate::LOGITECH_VENDOR_ID;

/// Whether a HID node belongs to Logitech or qualifies as a generic third-party
/// HID mouse that OpenLogi tracks.
pub(super) fn is_watched_hid_node(
    vendor_id: u16,
    usage_page: u16,
    usage_id: u16,
    name: Option<&str>,
) -> bool {
    vendor_id == LOGITECH_VENDOR_ID || is_generic_hid_mouse(vendor_id, usage_page, usage_id, name)
}

/// The watched HID nodes whose removal has not been seen yet.
///
/// A removed node can no longer be queried, so this is what tells its removal
/// apart from an unrelated vendor's node (such as Apple audio or built-in
/// system nodes). It is not the handle cache: an enumeration replaces that
/// cache, and a removal can still be queued behind a later enumeration that no
/// longer lists the node.
///
/// Shared between enumerations and the hotplug stream, so it locks itself.
pub(super) struct WatchedNodes<Id> {
    nodes: Mutex<HashSet<Id>>,
}

impl<Id> Default for WatchedNodes<Id> {
    fn default() -> Self {
        Self {
            nodes: Mutex::new(HashSet::new()),
        }
    }
}

impl<Id: Eq + Hash> WatchedNodes<Id> {
    fn nodes(&self) -> MutexGuard<'_, HashSet<Id>> {
        self.nodes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Record the watched nodes of an enumeration, given as `(id, watched)`
    /// pairs. A node it no longer lists stays until its removal is read.
    pub(super) fn enumerated(&self, nodes: impl IntoIterator<Item = (Id, bool)>) {
        self.nodes().extend(
            nodes
                .into_iter()
                .filter(|&(_, watched)| watched)
                .map(|(id, _)| id),
        );
    }

    /// Whether a node's arrival concerns a watched device, given whether any
    /// device behind it matched [`is_watched_hid_node`], or `None` when the
    /// node could not be queried. An unqueried node counts, since hiding a
    /// real arrival costs more than one extra rescan, and the rescan it causes
    /// records the node if it matches.
    pub(super) fn arrived(&self, id: Id, watched: Option<bool>) -> bool {
        let Some(watched) = watched else {
            return true;
        };
        if watched {
            self.nodes().insert(id);
        }
        watched
    }

    /// Whether a node's removal concerns a watched node.
    pub(super) fn departed(&self, id: &Id) -> bool {
        self.nodes().remove(id)
    }
}

#[cfg(test)]
mod tests {
    use openlogi_device_registry::generic_mouse::{
        HID_USAGE_MOUSE, HID_USAGE_PAGE_GENERIC_DESKTOP,
    };

    use super::{WatchedNodes, is_watched_hid_node};
    use crate::LOGITECH_VENDOR_ID;

    const APPLE: u16 = 0x05ac;
    const GENERIC_VENDOR: u16 = 0x1235;
    const HID_USAGE_KEYBOARD: u16 = 0x0006;

    #[test]
    fn unrelated_other_vendors_node_raises_nothing_either_way() {
        let nodes = WatchedNodes::default();
        let apple_audio = is_watched_hid_node(APPLE, 0x000c, 0x0001, Some("AirPods"));
        let generic_kb = is_watched_hid_node(
            GENERIC_VENDOR,
            HID_USAGE_PAGE_GENERIC_DESKTOP,
            HID_USAGE_KEYBOARD,
            Some("USB Keyboard"),
        );
        nodes.enumerated([(1, apple_audio), (3, generic_kb)]);
        assert!(!nodes.departed(&1), "an enumerated Apple node");
        assert!(!nodes.departed(&3), "an enumerated third-party keyboard");
        assert!(!nodes.arrived(2, Some(apple_audio)));
        assert!(!nodes.departed(&2), "an arrived Apple node");
    }

    #[test]
    fn a_logitech_arrival_and_its_removal_each_raise_once() {
        let nodes = WatchedNodes::default();
        assert!(nodes.arrived(
            1,
            Some(is_watched_hid_node(
                LOGITECH_VENDOR_ID,
                0xff00,
                0x0002,
                None
            ))
        ));
        assert!(nodes.departed(&1));
        assert!(
            !nodes.departed(&1),
            "a repeated removal is not a new change"
        );
    }

    #[test]
    fn a_generic_mouse_arrival_and_its_removal_each_raise_once() {
        let nodes = WatchedNodes::default();
        let mouse = is_watched_hid_node(
            GENERIC_VENDOR,
            HID_USAGE_PAGE_GENERIC_DESKTOP,
            HID_USAGE_MOUSE,
            Some("BT5.0 Mouse"),
        );
        assert!(mouse);
        assert!(nodes.arrived(10, Some(mouse)));
        assert!(nodes.departed(&10));
        assert!(!nodes.departed(&10));
    }

    #[test]
    fn an_unqueried_arrival_raises_but_is_not_recorded() {
        let nodes = WatchedNodes::default();
        assert!(nodes.arrived(1, None));
        assert!(
            !nodes.departed(&1),
            "only the rescan it caused may record it"
        );
    }

    /// A node that answered its query with no devices is not one that could
    /// not be queried: nothing behind it is watched.
    #[test]
    fn a_queried_node_without_devices_raises_nothing() {
        let nodes = WatchedNodes::default();
        assert!(!nodes.arrived(1, Some(false)));
        assert!(!nodes.departed(&1));
    }

    #[test]
    fn an_enumerated_watched_nodes_removal_raises() {
        let nodes = WatchedNodes::default();
        nodes.enumerated([
            (
                1,
                is_watched_hid_node(LOGITECH_VENDOR_ID, 0xff00, 0x0002, None),
            ),
            (2, is_watched_hid_node(APPLE, 0x000c, 0x0001, None)),
        ]);
        assert!(nodes.departed(&1));
        assert!(!nodes.departed(&2));
    }

    #[test]
    fn a_removal_queued_behind_a_later_enumeration_still_raises() {
        let nodes = WatchedNodes::default();
        nodes.enumerated([(1, true)]);
        // The node left, and an enumeration ran before its removal was read.
        nodes.enumerated([]);
        assert!(nodes.departed(&1));
    }
}
