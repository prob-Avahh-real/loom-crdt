# Loom CRDT

Local-first, offline-first collaborative documents with **zero central storage**.

Loom keeps the document on the peer that edits it. A Rust CRDT core, compiled to WebAssembly, orders concurrent edits, signs them with a local Ed25519 key, and merges deltas until every replica converges. The TypeScript app stores the op log in IndexedDB and syncs over `BroadcastChannel`, WebRTC, or a `.loom.json` snapshot. There is no document server and no account system.

**Live demo:** [https://loom-crdt.apps.grok.bot](https://loom-crdt.apps.grok.bot)

The demo opens the partition playground: three replicas on one screen, each of which can go offline, keep editing, and reconverge after **Sync / Reconnect**.

## Architecture

```mermaid
flowchart LR
  subgraph Peer["Browser peer"]
    UI["TypeScript editor"]
    IDB["IndexedDB op log"]
    WASM["crdt-wasm"]
    CORE["crdt-core\nRGA · LWW-Map · HLC · Ed25519"]
    UI --> WASM --> CORE
    CORE --> IDB
  end

  CORE -- "signed delta" --> BC["BroadcastChannel\nother tabs"]
  CORE -- "signed delta" --> RTC["WebRTC DataChannel\nanother browser"]
  CORE -- ".loom.json" --> FILE["Air-gapped snapshot"]
```

| Path | Role |
| --- | --- |
| `crates/crdt-core` | Sequence CRDT, LWW metadata, HLC ids, delta sync, signatures, tests |
| `crates/crdt-wasm` | `wasm-bindgen` bridge with TypeScript definitions |
| `apps/web` | Vite app: playground, IndexedDB, multi-tab sync, WebRTC, snapshots |
| `docs/ARCHITECTURE.md` | RGA integration, HLC, signing, and Strong Eventual Consistency invariants |

## CRDT design

- **Identity.** Each peer generates an Ed25519 keypair. The public key *is* the peer id. Incoming operations are accepted only when the signature verifies and the claimed peer id matches that key.
- **Order.** Every operation carries a Hybrid Logical Clock timestamp. `OpId = (hlc, peer_id)` is a total order, so concurrent writes have a deterministic winner.
- **Text.** An RGA sequence stores one vertex per Unicode scalar. Inserts name a left origin. Concurrent inserts with the same origin are placed by descending `OpId`. Deletes tombstone a vertex and leave it in the sequence, so a late insert can still find its origin.
- **Metadata.** Title and tags live in a Last-Write-Wins map. The write with the greatest `OpId` wins, including deletes.
- **Sync.** A state vector records the contiguous sequence received from each peer. `diff(remote)` returns the missing signed operations. `merge(delta)` verifies signatures, buffers operations whose origin has not arrived, and ignores duplicates.
- **Convergence.** Merge is commutative, associative, and idempotent. Once two replicas have seen the same operations, they materialize the same text, metadata, and SHA-256 document hash.

The longer design notes, including the RGA integration rule and the canonical signing bytes, are in [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

## Run it locally

You need Rust stable with the `wasm32-unknown-unknown` target, `wasm-pack`, and Node 22.

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-pack --locked

cargo test --workspace

npm --prefix apps/web install
npm run build:wasm
npm run verify:wasm
npm --prefix apps/web run dev
```

Open [http://127.0.0.1:5173](http://127.0.0.1:5173).

The repository vendors the web WASM package under `apps/web/src/wasm`, so the Vite app can be typechecked and built after `npm --prefix apps/web install` even before a rebuild. Rebuild WASM whenever `crates/crdt-core` or `crates/crdt-wasm` changes.

## Test the playground

1. Open the app. The first screen shows Copper, Tide, and Fern side by side.
2. Turn one peer **Offline**.
3. Edit the offline peer and an online peer at the same time.
4. Bring the peer back **Online** and press **Sync / Reconnect**.
5. The inspector shows each state vector, op count, signature status, and SHA-256 hash. The badge reads converged when every online peer hashes to the same document.

## Test multi-tab sync

1. Start the dev server, or open the live demo, and switch to **This browser**.
2. Open the same URL in a second tab. Each tab restores the shared op log from IndexedDB and signs new edits with its own key, so the two tabs do not collide on one sequence counter.
3. Type in either tab. The other tab updates through `BroadcastChannel`. No backend is involved.
4. Reload a tab. The document returns from IndexedDB.

## Test WebRTC sync

WebRTC signaling is manual on purpose: the two browsers exchange SDP by copy and paste, then talk over a data channel.

1. Open the app in two browser profiles, or two machines that can reach each other.
2. On both, open **This browser**.
3. Browser A: **Create offer**, copy **Local signal**.
4. Browser B: paste that blob into **Remote signal**, click **Accept offer**, copy the answer from **Local signal**.
5. Browser A: paste the answer into **Remote signal**, click **Accept answer**.
6. When the status line says the data channel is open, edit either document. Deltas cross directly between the browsers.

A public STUN server is used only to discover a reachable candidate. It never stores document state.

## Snapshots

**Export .loom.json** writes a shareable snapshot: signed operations, no secret key. **Import snapshot** merges those operations into the current replica and leaves the local identity unchanged. The IndexedDB snapshot kept by the browser does include the local secret key, and it stays on that device unless you export it yourself.

## Tests

```bash
cargo test --workspace
npm run verify:wasm
npm --prefix apps/web run build
```

`cargo test` covers concurrent inserts at the same index, delete/insert races, duplicate and out-of-order delivery, tampered signatures, and a randomized 3–5 peer chaos suite. The chaos suite partitions replicas, shuffles reconnect order, and asserts byte-for-byte convergence.

## License

MIT. See [LICENSE](LICENSE).
