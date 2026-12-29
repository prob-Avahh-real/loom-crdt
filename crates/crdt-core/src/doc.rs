use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::crypto::Identity;
use crate::error::CrdtError;
use crate::hlc::Hlc;
use crate::id::{OpId, PeerId};
use crate::lww::LwwMap;
use crate::op::{Delta, MergeReport, OpBody, SignedOp, StateVector};
use crate::rga::Rga;

const SNAPSHOT_VERSION: u32 = 1;

/// A local-first collaborative document.
///
/// The document owns one Ed25519 identity, a Hybrid Logical Clock, an RGA text
/// sequence, an LWW metadata map, and the signed operation log used for
/// delta-state synchronization. Replicas never need a server: they exchange
/// [`Delta`] values, verify authorship locally, and merge idempotently.
#[derive(Clone)]
pub struct Document {
    identity: Identity,
    hlc: Hlc,
    next_seq: u64,
    text: Rga,
    meta: LwwMap,
    /// Every verified operation this replica has accepted, keyed by `(peer, seq)`.
    ops: HashMap<(PeerId, u64), SignedOp>,
    /// Operations waiting for a causal dependency (missing origin or delete target).
    pending: HashMap<(PeerId, u64), SignedOp>,
    /// Highest contiguous seq received from each peer.
    contiguous: HashMap<PeerId, u64>,
    applied: HashSet<OpId>,
}

/// Portable document snapshot. Shareable snapshots omit `secret_key`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Snapshot {
    pub format: String,
    pub version: u32,
    pub peer_id: String,
    pub public_key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub secret_key: Option<String>,
    pub hlc: Hlc,
    pub next_seq: u64,
    pub ops: Vec<SignedOp>,
}

/// Inspector payload for UIs and tests.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Inspect {
    pub peer_id: String,
    pub text: String,
    pub metadata: BTreeMap<String, String>,
    pub hash: String,
    pub op_count: usize,
    pub pending: usize,
    pub state_vector: StateVector,
    pub signatures_valid: bool,
    pub hlc: Hlc,
}

impl Document {
    pub fn new() -> Self {
        Self::with_identity(Identity::generate())
    }

    pub fn from_secret(secret: [u8; 32]) -> Self {
        Self::with_identity(Identity::from_secret(secret))
    }

    pub fn with_identity(identity: Identity) -> Self {
        Self {
            identity,
            hlc: Hlc::default(),
            next_seq: 1,
            text: Rga::new(),
            meta: LwwMap::new(),
            ops: HashMap::new(),
            pending: HashMap::new(),
            contiguous: HashMap::new(),
            applied: HashSet::new(),
        }
    }

    pub fn peer_id(&self) -> PeerId {
        self.identity.peer_id()
    }

    pub fn public_key_hex(&self) -> String {
        hex::encode(self.identity.public_bytes())
    }

    pub fn text(&self) -> String {
        self.text.materialize()
    }

    pub fn metadata(&self) -> BTreeMap<String, String> {
        self.meta.visible()
    }

    pub fn hlc(&self) -> Hlc {
        self.hlc
    }

    pub fn op_count(&self) -> usize {
        self.ops.len()
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    pub fn ops(&self) -> Vec<SignedOp> {
        let mut ops: Vec<_> = self.ops.values().cloned().collect();
        ops.sort_by(|a, b| a.id().cmp(&b.id()).then(a.seq.cmp(&b.seq)));
        ops
    }

    pub fn state_vector(&self) -> StateVector {
        let mut clocks = BTreeMap::new();
        for (peer, seq) in &self.contiguous {
            clocks.insert(peer.to_hex(), *seq);
        }
        StateVector { clocks }
    }

    /// SHA-256 of the materialized text and visible metadata.
    /// Equal hashes mean the replicas currently show the same document.
    pub fn document_hash(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.text().as_bytes());
        hasher.update([0xff]);
        for (key, value) in self.metadata() {
            hasher.update(key.as_bytes());
            hasher.update([0]);
            hasher.update(value.as_bytes());
            hasher.update([0xfe]);
        }
        hex::encode(hasher.finalize())
    }

    pub fn signatures_valid(&self) -> bool {
        self.ops.values().all(|op| op.verify().is_ok())
    }

    pub fn inspect(&self) -> Inspect {
        Inspect {
            peer_id: self.peer_id().to_hex(),
            text: self.text(),
            metadata: self.metadata(),
            hash: self.document_hash(),
            op_count: self.op_count(),
            pending: self.pending_count(),
            state_vector: self.state_vector(),
            signatures_valid: self.signatures_valid(),
            hlc: self.hlc,
        }
    }

    pub fn insert_text(
        &mut self,
        index: usize,
        text: &str,
        now_ms: u64,
    ) -> Result<Delta, CrdtError> {
        let chars: Vec<char> = text.chars().collect();
        if chars.is_empty() {
            return Ok(Delta::default());
        }
        let mut origin =
            self.text
                .origin_for_visible_index(index)
                .ok_or(CrdtError::IndexOutOfBounds {
                    index,
                    len: self.text.visible_len(),
                })?;
        let mut produced = Vec::with_capacity(chars.len());
        for ch in chars {
            let op = self.local_op(now_ms, OpBody::Insert { origin, ch })?;
            origin = Some(op.id());
            self.accept_local(op.clone());
            produced.push(op);
        }
        Ok(Delta::new(produced))
    }

    pub fn delete_text(
        &mut self,
        index: usize,
        len: usize,
        now_ms: u64,
    ) -> Result<Delta, CrdtError> {
        if len == 0 {
            return Ok(Delta::default());
        }
        let visible = self.text.visible_ids();
        if index + len > visible.len() {
            return Err(CrdtError::IndexOutOfBounds {
                index,
                len: visible.len(),
            });
        }
        let targets: Vec<OpId> = visible[index..index + len].to_vec();
        let mut produced = Vec::with_capacity(targets.len());
        for target in targets {
            let op = self.local_op(now_ms, OpBody::Delete { target })?;
            self.accept_local(op.clone());
            produced.push(op);
        }
        Ok(Delta::new(produced))
    }

    pub fn set_meta(&mut self, key: &str, value: &str, now_ms: u64) -> Result<Delta, CrdtError> {
        let op = self.local_op(
            now_ms,
            OpBody::MetaSet {
                key: key.to_string(),
                value: value.to_string(),
            },
        )?;
        self.accept_local(op.clone());
        Ok(Delta::new(vec![op]))
    }

    pub fn delete_meta(&mut self, key: &str, now_ms: u64) -> Result<Delta, CrdtError> {
        let op = self.local_op(
            now_ms,
            OpBody::MetaDelete {
                key: key.to_string(),
            },
        )?;
        self.accept_local(op.clone());
        Ok(Delta::new(vec![op]))
    }

    /// Operations the remote peer is missing, according to its state vector.
    ///
    /// The result includes operations this replica has received but not yet
    /// applied, so a dependency can travel with the operation that needs it.
    pub fn diff(&self, remote: &StateVector) -> Delta {
        let mut ops: Vec<SignedOp> = self
            .ops
            .values()
            .filter(|op| op.seq > remote.get(&op.peer))
            .cloned()
            .collect();
        ops.sort_by(|a, b| {
            a.peer
                .cmp(&b.peer)
                .then(a.seq.cmp(&b.seq))
                .then(a.id().cmp(&b.id()))
        });
        Delta::new(ops)
    }

    /// Verify and merge a remote delta. Safe to call more than once with the
    /// same bytes: duplicates are ignored, and causal gaps stay pending until
    /// their dependencies arrive.
    pub fn merge(&mut self, delta: &Delta, now_ms: u64) -> MergeReport {
        let mut report = MergeReport {
            verified: true,
            ..MergeReport::default()
        };

        for op in &delta.ops {
            if op.verify().is_err() {
                report.rejected += 1;
                report.verified = false;
                continue;
            }
            let key = (op.peer, op.seq);
            if self.ops.contains_key(&key) {
                report.duplicates += 1;
                continue;
            }
            self.hlc.observe(op.hlc, now_ms);
            self.ops.insert(key, op.clone());
            self.advance_contiguous(op.peer);
            match self.try_apply(op) {
                Apply::Applied => report.applied += 1,
                Apply::Pending => {
                    self.pending.insert(key, op.clone());
                }
            }
        }

        report.applied += self.drain_pending();
        report.pending = self.pending.len();
        report
    }

    pub fn export_snapshot(&self, include_secret: bool) -> Snapshot {
        Snapshot {
            format: "loom-crdt".into(),
            version: SNAPSHOT_VERSION,
            peer_id: self.peer_id().to_hex(),
            public_key: self.public_key_hex(),
            secret_key: include_secret.then(|| hex::encode(self.identity.secret_bytes())),
            hlc: self.hlc,
            next_seq: self.next_seq,
            ops: self.ops(),
        }
    }

    pub fn export_snapshot_json(&self, include_secret: bool) -> Result<String, CrdtError> {
        Ok(serde_json::to_string_pretty(
            &self.export_snapshot(include_secret),
        )?)
    }

    /// Restore a local snapshot, including the secret key, and rebuild CRDT state.
    pub fn from_snapshot_json(json: &str) -> Result<Self, CrdtError> {
        let snapshot: Snapshot = serde_json::from_str(json)?;
        Self::from_local_snapshot(&snapshot)
    }

    pub fn from_local_snapshot(snapshot: &Snapshot) -> Result<Self, CrdtError> {
        validate_snapshot(snapshot)?;
        let secret_hex = snapshot
            .secret_key
            .as_ref()
            .ok_or(CrdtError::MissingIdentity)?;
        let bytes = hex::decode(secret_hex).map_err(|e| CrdtError::InvalidHex(e.to_string()))?;
        let secret: [u8; 32] = bytes
            .try_into()
            .map_err(|_| CrdtError::InvalidHex("secret key must be 32 bytes".into()))?;
        let identity = Identity::from_secret(secret);
        if identity.peer_id().to_hex() != snapshot.peer_id
            || hex::encode(identity.public_bytes()) != snapshot.public_key
        {
            return Err(CrdtError::PeerKeyMismatch);
        }

        let mut doc = Self::with_identity(identity);
        doc.hlc = snapshot.hlc;
        doc.next_seq = snapshot.next_seq.max(1);
        let report = doc.merge(&Delta::new(snapshot.ops.clone()), snapshot.hlc.wall_ms);
        if report.rejected > 0 {
            return Err(CrdtError::BadSignature {
                peer: "snapshot".into(),
                seq: 0,
            });
        }
        let mine = doc.contiguous.get(&doc.peer_id()).copied().unwrap_or(0);
        doc.next_seq = doc.next_seq.max(mine + 1);
        Ok(doc)
    }

    /// Merge a shareable snapshot's operations into this document.
    pub fn merge_snapshot_json(
        &mut self,
        json: &str,
        now_ms: u64,
    ) -> Result<MergeReport, CrdtError> {
        let snapshot: Snapshot = serde_json::from_str(json)?;
        validate_snapshot(&snapshot)?;
        Ok(self.merge(&Delta::new(snapshot.ops), now_ms))
    }

    fn local_op(&mut self, now_ms: u64, body: OpBody) -> Result<SignedOp, CrdtError> {
        let hlc = self.hlc.tick(now_ms);
        let seq = self.next_seq;
        self.next_seq += 1;
        SignedOp::sign(&self.identity, seq, hlc, body)
    }

    fn accept_local(&mut self, op: SignedOp) {
        let key = (op.peer, op.seq);
        self.ops.insert(key, op.clone());
        self.advance_contiguous(op.peer);
        match self.try_apply(&op) {
            Apply::Applied => {}
            Apply::Pending => {
                self.pending.insert(key, op);
            }
        }
        self.drain_pending();
    }

    fn advance_contiguous(&mut self, peer: PeerId) {
        let mut next = self.contiguous.get(&peer).copied().unwrap_or(0) + 1;
        while self.ops.contains_key(&(peer, next)) {
            self.contiguous.insert(peer, next);
            next += 1;
        }
    }

    fn try_apply(&mut self, op: &SignedOp) -> Apply {
        let id = op.id();
        if self.applied.contains(&id) {
            return Apply::Applied;
        }
        match &op.body {
            OpBody::Insert { origin, ch } => {
                if let Some(origin_id) = origin {
                    if !self.text.contains(origin_id) {
                        return Apply::Pending;
                    }
                }
                self.text.insert(id, *origin, *ch);
                self.applied.insert(id);
                Apply::Applied
            }
            OpBody::Delete { target } => {
                if !self.text.contains(target) {
                    return Apply::Pending;
                }
                self.text.delete(*target);
                self.applied.insert(id);
                Apply::Applied
            }
            OpBody::MetaSet { key, value } => {
                self.meta.apply(key, Some(value.clone()), id);
                self.applied.insert(id);
                Apply::Applied
            }
            OpBody::MetaDelete { key } => {
                self.meta.apply(key, None, id);
                self.applied.insert(id);
                Apply::Applied
            }
        }
    }

    fn drain_pending(&mut self) -> usize {
        let mut applied = 0;
        loop {
            let ready: Vec<(PeerId, u64)> = self
                .pending
                .iter()
                .filter(|(_, op)| self.dependency_ready(op))
                .map(|(key, _)| *key)
                .collect();
            if ready.is_empty() {
                break;
            }
            for key in ready {
                if let Some(op) = self.pending.remove(&key) {
                    if matches!(self.try_apply(&op), Apply::Applied) {
                        applied += 1;
                    } else {
                        self.pending.insert(key, op);
                    }
                }
            }
        }
        applied
    }

    fn dependency_ready(&self, op: &SignedOp) -> bool {
        match &op.body {
            OpBody::Insert { origin, .. } => {
                origin.map(|id| self.text.contains(&id)).unwrap_or(true)
            }
            OpBody::Delete { target } => self.text.contains(target),
            OpBody::MetaSet { .. } | OpBody::MetaDelete { .. } => true,
        }
    }
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

enum Apply {
    Applied,
    Pending,
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<(), CrdtError> {
    if snapshot.format != "loom-crdt" {
        return Err(CrdtError::InvalidSnapshot);
    }
    if snapshot.version != SNAPSHOT_VERSION {
        return Err(CrdtError::UnsupportedVersion(snapshot.version));
    }
    Ok(())
}
