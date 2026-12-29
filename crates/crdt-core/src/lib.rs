//! Loom CRDT core.
//!
//! This crate is the collaborative document engine: Hybrid Logical Clocks,
//! an RGA sequence for text, a Last-Write-Wins map for metadata, delta-state
//! synchronization, and Ed25519 authorship checks. It has no network and no
//! storage; those belong to the host application.

mod crypto;
mod doc;
mod error;
mod hlc;
mod id;
mod lww;
mod op;
mod rga;

pub use crypto::Identity;
pub use doc::{Document, Inspect, Snapshot};
pub use error::CrdtError;
pub use hlc::Hlc;
pub use id::{OpId, PeerId};
pub use lww::LwwMap;
pub use op::{Delta, MergeReport, OpBody, SignedOp, StateVector};
pub use rga::Rga;
