//! WebAssembly bridge for the Loom CRDT document engine.
//!
//! The JavaScript surface is intentionally small and JSON-shaped so the web
//! app can persist snapshots, ship deltas over BroadcastChannel or WebRTC, and
//! inspect state without depending on wasm-bindgen's richer (and less stable)
//! object conversion.

use crdt_core::{Delta, Document, StateVector};
use wasm_bindgen::prelude::*;

fn now_ms() -> u64 {
    js_sys::Date::now() as u64
}

fn js_err(err: impl ToString) -> JsValue {
    JsValue::from_str(&err.to_string())
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
}

/// One collaborative document replica, owned by a single browser peer.
#[wasm_bindgen]
pub struct LoomDoc {
    inner: Document,
}

#[wasm_bindgen]
impl LoomDoc {
    /// Create a fresh replica with a newly generated Ed25519 identity.
    #[wasm_bindgen(constructor)]
    pub fn new() -> LoomDoc {
        LoomDoc {
            inner: Document::new(),
        }
    }

    /// Restore a local snapshot previously produced by [`LoomDoc::export_local_snapshot`].
    #[wasm_bindgen(js_name = restoreLocal)]
    pub fn restore_local(snapshot: &str) -> Result<LoomDoc, JsValue> {
        let inner = Document::from_snapshot_json(snapshot).map_err(js_err)?;
        Ok(LoomDoc { inner })
    }

    #[wasm_bindgen(js_name = peerId)]
    pub fn peer_id(&self) -> String {
        self.inner.peer_id().to_hex()
    }

    #[wasm_bindgen(js_name = peerShort)]
    pub fn peer_short(&self) -> String {
        self.inner.peer_id().short()
    }

    pub fn text(&self) -> String {
        self.inner.text()
    }

    /// Visible metadata as a JSON object of string keys and values.
    pub fn metadata(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.metadata()).map_err(js_err)
    }

    #[wasm_bindgen(js_name = documentHash)]
    pub fn document_hash(&self) -> String {
        self.inner.document_hash()
    }

    #[wasm_bindgen(js_name = opCount)]
    pub fn op_count(&self) -> usize {
        self.inner.op_count()
    }

    #[wasm_bindgen(js_name = pendingCount)]
    pub fn pending_count(&self) -> usize {
        self.inner.pending_count()
    }

    #[wasm_bindgen(js_name = signaturesValid)]
    pub fn signatures_valid(&self) -> bool {
        self.inner.signatures_valid()
    }

    /// Insert `text` at a Unicode-scalar index. Returns the signed delta JSON.
    #[wasm_bindgen(js_name = insertText)]
    pub fn insert_text(&mut self, index: usize, text: &str) -> Result<String, JsValue> {
        let delta = self
            .inner
            .insert_text(index, text, now_ms())
            .map_err(js_err)?;
        delta.to_json().map_err(js_err)
    }

    /// Delete `len` Unicode scalars starting at `index`. Returns the signed delta JSON.
    #[wasm_bindgen(js_name = deleteText)]
    pub fn delete_text(&mut self, index: usize, len: usize) -> Result<String, JsValue> {
        let delta = self
            .inner
            .delete_text(index, len, now_ms())
            .map_err(js_err)?;
        delta.to_json().map_err(js_err)
    }

    #[wasm_bindgen(js_name = setMeta)]
    pub fn set_meta(&mut self, key: &str, value: &str) -> Result<String, JsValue> {
        let delta = self.inner.set_meta(key, value, now_ms()).map_err(js_err)?;
        delta.to_json().map_err(js_err)
    }

    #[wasm_bindgen(js_name = deleteMeta)]
    pub fn delete_meta(&mut self, key: &str) -> Result<String, JsValue> {
        let delta = self.inner.delete_meta(key, now_ms()).map_err(js_err)?;
        delta.to_json().map_err(js_err)
    }

    #[wasm_bindgen(js_name = stateVector)]
    pub fn state_vector(&self) -> Result<String, JsValue> {
        self.inner.state_vector().to_json().map_err(js_err)
    }

    /// Minimal delta of operations the remote state vector has not yet seen.
    #[wasm_bindgen(js_name = computeDelta)]
    pub fn compute_delta(&self, remote_state_vector: &str) -> Result<String, JsValue> {
        let remote = StateVector::from_json(remote_state_vector).map_err(js_err)?;
        self.inner.diff(&remote).to_json().map_err(js_err)
    }

    /// Verify signatures and merge a remote delta. Returns a JSON merge report.
    #[wasm_bindgen(js_name = mergeDelta)]
    pub fn merge_delta(&mut self, delta_json: &str) -> Result<String, JsValue> {
        let delta = Delta::from_json(delta_json).map_err(js_err)?;
        let report = self.inner.merge(&delta, now_ms());
        serde_json::to_string(&report).map_err(js_err)
    }

    /// Local snapshot, including the secret key. Keep this in IndexedDB only.
    #[wasm_bindgen(js_name = exportLocalSnapshot)]
    pub fn export_local_snapshot(&self) -> Result<String, JsValue> {
        self.inner.export_snapshot_json(true).map_err(js_err)
    }

    /// Shareable `.loom.json` snapshot with operations but no secret key.
    #[wasm_bindgen(js_name = exportSnapshot)]
    pub fn export_snapshot(&self) -> Result<String, JsValue> {
        self.inner.export_snapshot_json(false).map_err(js_err)
    }

    /// Merge a shareable snapshot into this replica. Identity is unchanged.
    #[wasm_bindgen(js_name = importSnapshot)]
    pub fn import_snapshot(&mut self, snapshot: &str) -> Result<String, JsValue> {
        let report = self
            .inner
            .merge_snapshot_json(snapshot, now_ms())
            .map_err(js_err)?;
        serde_json::to_string(&report).map_err(js_err)
    }

    #[wasm_bindgen(js_name = opLog)]
    pub fn op_log(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.ops()).map_err(js_err)
    }

    pub fn inspect(&self) -> Result<String, JsValue> {
        serde_json::to_string(&self.inner.inspect()).map_err(js_err)
    }
}

impl Default for LoomDoc {
    fn default() -> Self {
        Self::new()
    }
}
