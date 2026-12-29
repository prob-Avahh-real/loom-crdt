use thiserror::Error;

/// Errors produced while verifying, merging, or restoring CRDT state.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum CrdtError {
    #[error("invalid hex encoding: {0}")]
    InvalidHex(String),
    #[error("invalid public key")]
    InvalidPublicKey,
    #[error("invalid signature encoding")]
    InvalidSignature,
    #[error("signature verification failed for peer {peer} seq {seq}")]
    BadSignature { peer: String, seq: u64 },
    #[error("peer id does not match the signing public key")]
    PeerKeyMismatch,
    #[error("operation sequence must be greater than zero")]
    InvalidSequence,
    #[error("insert index {index} is out of bounds for length {len}")]
    IndexOutOfBounds { index: usize, len: usize },
    #[error("snapshot is not a Loom CRDT document")]
    InvalidSnapshot,
    #[error("unsupported snapshot version {0}")]
    UnsupportedVersion(u32),
    #[error("json error: {0}")]
    Json(String),
    #[error("local identity is missing from this snapshot")]
    MissingIdentity,
}

impl From<serde_json::Error> for CrdtError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value.to_string())
    }
}
