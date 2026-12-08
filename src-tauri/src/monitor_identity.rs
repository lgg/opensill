//! Stable hardware and layout-slot identifiers, without window management.
use std::collections::HashSet;

#[derive(Debug, Clone)]
pub(super) struct MonitorIdentity {
    pub(super) hardware: Option<String>,
    pub(super) name: String,
    pub(super) x: i32,
    pub(super) y: i32,
}

// A unique hardware profile is only eligible when exactly one active
// monitor interface is associated with the GDI source.
pub(super) fn unique_active_device_id(ids: Vec<String>) -> Option<String> {
    let mut ids = ids.into_iter();
    let id = ids.next()?;
    if id.trim().is_empty() || ids.next().is_some() {
        return None;
    }
    Some(id)
}

pub(super) fn monitor_labels(
    monitors: &[MonitorIdentity],
    ambiguous: &mut HashSet<String>,
) -> Option<Vec<String>> {
    use sha2::{Digest, Sha256};

    // Keep an unambiguous hardware label compatible with the original profile.
    // Once a hardware ID collides, do not promote a surviving duplicate to that
    // old label during this process lifetime. Position-based IDs identify layout
    // slots, not physical devices; old ordinal profiles cannot be migrated safely.
    let mut hardware_ids = HashSet::new();
    for monitor in monitors {
        if let Some(id) = &monitor.hardware {
            if !hardware_ids.insert(id) {
                ambiguous.insert(id.clone());
            }
        }
    }
    let mut used = HashSet::new();
    let mut labels = Vec::with_capacity(monitors.len());
    for monitor in monitors {
        let label = match &monitor.hardware {
            Some(id) if !ambiguous.contains(id) => {
                format!("panel-{:x}-0", Sha256::digest(id.as_bytes()))
            }
            hardware => {
                let mut hash = Sha256::new();
                // Length prefixes distinguish arbitrary names and device IDs.
                for field in [hardware.as_deref().unwrap_or(""), monitor.name.as_str()] {
                    hash.update((field.len() as u64).to_le_bytes());
                    hash.update(field.as_bytes());
                }
                hash.update(monitor.x.to_le_bytes());
                hash.update(monitor.y.to_le_bytes());
                format!("panel-{:x}-slot", hash.finalize())
            }
        };
        if !used.insert(label.clone()) {
            return None;
        }
        labels.push(label);
    }
    Some(labels)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn monitor(hardware: Option<&str>, name: &str, x: i32, y: i32) -> MonitorIdentity {
        MonitorIdentity {
            hardware: hardware.map(str::to_owned),
            name: name.into(),
            x,
            y,
        }
    }

    #[test]
    fn active_device_identity_requires_one_nonempty_interface() {
        assert_eq!(
            unique_active_device_id(vec!["interface".into()]),
            Some("interface".into())
        );
        assert!(unique_active_device_id(vec![]).is_none());
        assert!(unique_active_device_id(vec![" ".into()]).is_none());
        assert!(unique_active_device_id(vec!["first".into(), "second".into()]).is_none());
        assert!(unique_active_device_id(vec!["same".into(), "same".into()]).is_none());
    }

    #[test]
    fn fallback_slots_do_not_shift_on_reordering_or_disconnect() {
        let left = monitor(None, "same", -1920, 0);
        let right = monitor(None, "same", 0, 0);
        let mut ambiguous = HashSet::new();
        let labels = monitor_labels(&[left.clone(), right.clone()], &mut ambiguous).unwrap();
        assert_ne!(labels[0], labels[1]);
        assert!(labels.iter().all(|id| id.ends_with("-slot")));
        assert_eq!(
            monitor_labels(&[right.clone(), left], &mut ambiguous).unwrap(),
            vec![labels[1].clone(), labels[0].clone()]
        );
        assert_eq!(
            monitor_labels(&[right], &mut ambiguous).unwrap(),
            vec![labels[1].clone()]
        );
    }

    #[test]
    fn unique_hardware_keeps_legacy_profile_when_moved() {
        use sha2::{Digest, Sha256};
        let mut ambiguous = HashSet::new();
        let expected = format!("panel-{:x}-0", Sha256::digest(b"device-id"));
        for x in [-1920, 0, 2560] {
            assert_eq!(
                monitor_labels(
                    &[monitor(Some("device-id"), "display", x, 0)],
                    &mut ambiguous
                )
                .unwrap(),
                vec![expected.clone()]
            );
        }
    }

    #[test]
    fn duplicate_hardware_never_promotes_a_surviving_slot_in_this_session() {
        let a = monitor(Some("duplicate"), "same", -1920, 0);
        let b = monitor(Some("duplicate"), "same", 0, 0);
        let mut ambiguous = HashSet::new();
        let labels = monitor_labels(&[a, b.clone()], &mut ambiguous).unwrap();
        assert_ne!(labels[0], labels[1]);
        assert!(labels.iter().all(|id| id.ends_with("-slot")));
        assert_eq!(
            monitor_labels(&[b], &mut ambiguous).unwrap(),
            vec![labels[1].clone()]
        );
    }

    #[test]
    fn indistinguishable_slots_fail_closed() {
        let a = monitor(None, "same", 0, 0);
        assert!(monitor_labels(&[a.clone(), a], &mut HashSet::new()).is_none());
    }
}
