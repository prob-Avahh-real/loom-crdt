use serde::{Deserialize, Serialize};

use crate::crypto::{verify, Identity};
use crate::error::CrdtError;
use crate::hlc::Hlc;
use crate::id::{OpId, PeerId};

const DOMAIN: &[u8] = b"loom.op.v1";

/// Payload of a document operation. The operation's own [`OpId`] is
/// `(hlc, peer)` from the surrounding signed envelope.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpBody {
    Insert { origin: Option<OpId>, ch: char },
    Delete { target: OpId },
    MetaSet { key: String, value: String },
    MetaDelete { key: String },
}

/// An operation signed by its author. Replicas reject any envelope whose
/// signature does not verify or whose peer id is not the signing key.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignedOp {
    pub peer: PeerId,
    pub pubkey: String,
    pub seq: u64,
    pub hlc: Hlc,
    #[serde(flatten)]
    pub body: OpBody,
    pub sig: String,
}

impl SignedOp {
    pub fn id(&self) -> OpId {
        OpId::new(self.hlc, self.peer)
    }

    pub fn sign(identity: &Identity, seq: u64, hlc: Hlc, body: OpBody) -> Result<Self, CrdtError> {
        let peer = identity.peer_id();
        let pubkey = identity.public_bytes();
        let mut op = Self {
            peer,
            pubkey: hex::encode(pubkey),
            seq,
            hlc,
            body,
            sig: String::new(),
        };
        let bytes = op.signing_bytes()?;
        op.sig = hex::encode(identity.sign(&bytes));
        Ok(op)
    }

    pub fn verify(&self) -> Result<(), CrdtError> {
        if self.seq == 0 {
            return Err(CrdtError::InvalidSequence);
        }
        let pubkey = decode_32(&self.pubkey)?;
        if PeerId::from_bytes(pubkey) != self.peer {
            return Err(CrdtError::PeerKeyMismatch);
        }
        let sig = decode_64(&self.sig)?;
        let bytes = self.signing_bytes()?;
        verify(&pubkey, &bytes, &sig).map_err(|_| CrdtError::BadSignature {
            peer: self.peer.short(),
            seq: self.seq,
        })?;
        Ok(())
    }

    fn signing_bytes(&self) -> Result<Vec<u8>, CrdtError> {
        let pubkey = decode_32(&self.pubkey)?;
        let mut buf = Vec::with_capacity(128);
        buf.extend_from_slice(DOMAIN);
        buf.extend_from_slice(&pubkey);
        buf.extend_from_slice(&self.seq.to_le_bytes());
        buf.extend_from_slice(&self.hlc.wall_ms.to_le_bytes());
        buf.extend_from_slice(&self.hlc.logical.to_le_bytes());
        match &self.body {
            OpBody::Insert { origin, ch } => {
                buf.push(1);
                encode_origin(&mut buf, *origin);
                buf.extend_from_slice(&(*ch as u32).to_le_bytes());
            }
            OpBody::Delete { target } => {
                buf.push(2);
                encode_opid(&mut buf, *target);
            }
            OpBody::MetaSet { key, value } => {
                buf.push(3);
                encode_str(&mut buf, key);
                encode_str(&mut buf, value);
            }
            OpBody::MetaDelete { key } => {
                buf.push(4);
                encode_str(&mut buf, key);
            }
        }
        Ok(buf)
    }
}

/// A batch of signed operations exchanged between peers.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Delta {
    pub ops: Vec<SignedOp>,
}

impl Delta {
    pub fn new(ops: Vec<SignedOp>) -> Self {
        Self { ops }
    }

    pub fn is_empty(&self) -> bool {
        self.ops.is_empty()
    }

    pub fn to_json(&self) -> Result<String, CrdtError> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn from_json(json: &str) -> Result<Self, CrdtError> {
        Ok(serde_json::from_str(json)?)
    }
}

/// Per-peer contiguous sequence watermark. `clocks[peer] = n` means the holder
/// has received every operation from `peer` with `seq <= n`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StateVector {
    pub clocks: std::collections::BTreeMap<String, u64>,
}

impl StateVector {
    pub fn get(&self, peer: &PeerId) -> u64 {
        self.clocks.get(&peer.to_hex()).copied().unwrap_or(0)
    }

    pub fn to_json(&self) -> Result<String, CrdtError> {
        Ok(serde_json::to_string(self)?)
    }

    pub fn from_json(json: &str) -> Result<Self, CrdtError> {
        Ok(serde_json::from_str(json)?)
    }
}

/// Outcome of merging a remote delta.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MergeReport {
    pub applied: usize,
    pub duplicates: usize,
    pub pending: usize,
    pub rejected: usize,
    pub verified: bool,
}

fn encode_opid(buf: &mut Vec<u8>, id: OpId) {
    buf.extend_from_slice(&id.hlc.wall_ms.to_le_bytes());
    buf.extend_from_slice(&id.hlc.logical.to_le_bytes());
    buf.extend_from_slice(id.peer.as_bytes());
}

fn encode_origin(buf: &mut Vec<u8>, origin: Option<OpId>) {
    match origin {
        None => buf.push(0),
        Some(id) => {
            buf.push(1);
            encode_opid(buf, id);
        }
    }
}

fn encode_str(buf: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn decode_32(hex_str: &str) -> Result<[u8; 32], CrdtError> {
    let bytes = hex::decode(hex_str).map_err(|e| CrdtError::InvalidHex(e.to_string()))?;
    bytes.try_into().map_err(|_| CrdtError::InvalidPublicKey)
}

fn decode_64(hex_str: &str) -> Result<[u8; 64], CrdtError> {
    let bytes = hex::decode(hex_str).map_err(|e| CrdtError::InvalidHex(e.to_string()))?;
    bytes.try_into().map_err(|_| CrdtError::InvalidSignature)
}
