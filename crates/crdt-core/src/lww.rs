use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::id::OpId;

/// One Last-Write-Wins register. A delete is a write of `None`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct LwwRegister {
    value: Option<String>,
    stamp: OpId,
}

/// Last-Write-Wins Map for document metadata.
///
/// Concurrent writes to the same key commute because the register keeps the
/// value whose [`OpId`] is greatest. Deletes are tombstoned writes, so a late
/// older set cannot resurrect a key that a newer delete removed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LwwMap {
    entries: BTreeMap<String, LwwRegister>,
}

impl LwwMap {
    pub fn new() -> Self {
        Self::default()
    }

    /// Apply a write. Returns true when the register changed.
    pub fn apply(&mut self, key: &str, value: Option<String>, stamp: OpId) -> bool {
        match self.entries.get(key) {
            Some(current) if current.stamp >= stamp => false,
            _ => {
                self.entries
                    .insert(key.to_string(), LwwRegister { value, stamp });
                true
            }
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.entries
            .get(key)
            .and_then(|entry| entry.value.as_deref())
    }

    /// Visible key/value pairs, omitting deleted keys. Sorted by key.
    pub fn visible(&self) -> BTreeMap<String, String> {
        self.entries
            .iter()
            .filter_map(|(key, entry)| {
                entry
                    .value
                    .as_ref()
                    .map(|value| (key.clone(), value.clone()))
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlc::Hlc;
    use crate::id::PeerId;

    fn stamp(logical: u32, peer: u8) -> OpId {
        OpId::new(Hlc::new(1, logical), PeerId::from_bytes([peer; 32]))
    }

    #[test]
    fn later_write_wins_regardless_of_arrival_order() {
        let mut a = LwwMap::new();
        let mut b = LwwMap::new();
        a.apply("title", Some("old".into()), stamp(1, 1));
        a.apply("title", Some("new".into()), stamp(2, 2));
        b.apply("title", Some("new".into()), stamp(2, 2));
        b.apply("title", Some("old".into()), stamp(1, 1));
        assert_eq!(a.get("title"), Some("new"));
        assert_eq!(a.visible(), b.visible());
    }

    #[test]
    fn delete_beats_older_set() {
        let mut map = LwwMap::new();
        map.apply("tag", Some("draft".into()), stamp(1, 1));
        map.apply("tag", None, stamp(2, 1));
        map.apply("tag", Some("draft".into()), stamp(1, 2));
        assert_eq!(map.get("tag"), None);
    }
}
