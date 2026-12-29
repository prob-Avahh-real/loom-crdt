use std::collections::HashMap;

use crate::id::OpId;

/// One RGA vertex. Deleted vertices stay in the sequence as tombstones so
/// concurrent inserts that still name them as an origin remain integrable.
#[derive(Clone, Debug)]
struct Node {
    /// Left origin. `None` means the node was inserted at the start of the document.
    origin: Option<OpId>,
    ch: char,
    deleted: bool,
}

/// Replicated Growable Array (RGA), a sequence CRDT in the YATA family.
///
/// Each character is inserted with a left origin: the identifier of the
/// character it was typed after, or the document start. Concurrent inserts
/// that share an origin are ordered by descending [`OpId`], and inserts whose
/// origin lies further right are skipped until the scan leaves that origin's
/// subtree. The rule is deterministic, so replicas that receive the same set
/// of inserts materialize the same string regardless of delivery order.
#[derive(Clone, Debug, Default)]
pub struct Rga {
    nodes: HashMap<OpId, Node>,
    /// Document order, including tombstones. Index 0 is the first character.
    order: Vec<OpId>,
    pos: HashMap<OpId, usize>,
}

impl Rga {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn contains(&self, id: &OpId) -> bool {
        self.nodes.contains_key(id)
    }

    pub fn is_deleted(&self, id: &OpId) -> Option<bool> {
        self.nodes.get(id).map(|n| n.deleted)
    }

    /// Integrate an insert. The caller must already know the origin exists.
    /// Returns false when this id was already present (idempotent replay).
    pub fn insert(&mut self, id: OpId, origin: Option<OpId>, ch: char) -> bool {
        if self.nodes.contains_key(&id) {
            return false;
        }
        if let Some(origin_id) = origin {
            debug_assert!(self.nodes.contains_key(&origin_id));
        }

        let index = self.integrate_index(id, origin);
        self.order.insert(index, id);
        self.nodes.insert(
            id,
            Node {
                origin,
                ch,
                deleted: false,
            },
        );
        self.reindex_from(index);
        true
    }

    /// Tombstone a character. Returns false if the id is unknown.
    /// Deleting an already-deleted character is a successful no-op.
    pub fn delete(&mut self, id: OpId) -> bool {
        match self.nodes.get_mut(&id) {
            Some(node) => {
                node.deleted = true;
                true
            }
            None => false,
        }
    }

    pub fn visible_len(&self) -> usize {
        self.order
            .iter()
            .filter(|id| !self.nodes[*id].deleted)
            .count()
    }

    pub fn materialize(&self) -> String {
        self.order
            .iter()
            .filter_map(|id| {
                let node = &self.nodes[id];
                if node.deleted {
                    None
                } else {
                    Some(node.ch)
                }
            })
            .collect()
    }

    /// Identifier of the visible character at `index`, if any.
    pub fn visible_id_at(&self, index: usize) -> Option<OpId> {
        self.visible_ids().get(index).copied()
    }

    /// Left origin for an insertion at visible `index`.
    ///
    /// `index == 0` inserts at the start. `index == visible_len` appends after
    /// the last visible character. The origin is the visible predecessor, which
    /// is the standard RGA insertion rule used by interactive editors.
    pub fn origin_for_visible_index(&self, index: usize) -> Option<Option<OpId>> {
        let len = self.visible_len();
        if index > len {
            return None;
        }
        if index == 0 {
            Some(None)
        } else {
            Some(self.visible_id_at(index - 1))
        }
    }

    pub fn visible_ids(&self) -> Vec<OpId> {
        self.order
            .iter()
            .copied()
            .filter(|id| !self.nodes[id].deleted)
            .collect()
    }

    fn origin_rank(&self, origin: Option<OpId>) -> Option<usize> {
        origin.map(|id| self.pos[&id])
    }

    /// Find the order index at which `id` with left `origin` belongs.
    fn integrate_index(&self, id: OpId, origin: Option<OpId>) -> usize {
        let origin_rank = self.origin_rank(origin);
        let mut i = match origin_rank {
            None => 0,
            Some(rank) => rank + 1,
        };

        while i < self.order.len() {
            let other_id = self.order[i];
            let other = &self.nodes[&other_id];
            let other_rank = self.origin_rank(other.origin);

            match (other_rank, origin_rank) {
                // The other node was inserted relative to something strictly
                // left of our origin, so we have left this origin's subtree.
                (None, Some(_)) => break,
                (Some(other_r), Some(our_r)) if other_r < our_r => break,
                // Concurrent insert at the same origin: higher OpId stays left.
                (a, b) if a == b => {
                    if other_id > id {
                        i += 1;
                    } else {
                        break;
                    }
                }
                // other_rank is to the right of our origin: the node sits
                // inside a concurrent sibling's subtree, so skip it.
                _ => i += 1,
            }
        }
        i
    }

    fn reindex_from(&mut self, start: usize) {
        for (offset, id) in self.order[start..].iter().enumerate() {
            self.pos.insert(*id, start + offset);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hlc::Hlc;
    use crate::id::PeerId;

    fn id(logical: u32, peer: u8) -> OpId {
        OpId::new(Hlc::new(10, logical), PeerId::from_bytes([peer; 32]))
    }

    #[test]
    fn concurrent_inserts_at_start_converge() {
        let a = id(1, 1);
        let b = id(1, 2);
        // peer 2 > peer 1, so b wins the left position.
        let mut left = Rga::new();
        left.insert(a, None, 'A');
        left.insert(b, None, 'B');

        let mut right = Rga::new();
        right.insert(b, None, 'B');
        right.insert(a, None, 'A');

        assert_eq!(left.materialize(), right.materialize());
        assert_eq!(left.materialize(), "BA");
    }

    #[test]
    fn tombstones_do_not_appear_in_text() {
        let mut rga = Rga::new();
        let a = id(1, 1);
        let b = id(2, 1);
        rga.insert(a, None, 'A');
        rga.insert(b, Some(a), 'B');
        rga.delete(a);
        assert_eq!(rga.materialize(), "B");
        assert_eq!(rga.visible_len(), 1);
    }
}
