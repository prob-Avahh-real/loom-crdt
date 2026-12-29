# Loom CRDT architecture

Loom is a local-first document engine. Every replica is authoritative for the operations it has accepted. There is no primary copy, no operational transform server, and no account system. Convergence comes from the CRDT merge rules and from rejecting operations whose authorship cannot be verified.

## Components

```mermaid
flowchart TB
  Edit["Local edit"] --> HLC["HLC tick"]
  HLC --> Sign["Ed25519 sign"]
  Sign --> Log["Operation log"]
  Log --> RGA["RGA text"]
  Log --> LWW["LWW metadata"]
  Log --> SV["State vector"]
  Remote["Remote delta"] --> Verify["Verify signature and peer id"]
  Verify --> Log
  SV --> Diff["diff(remote state vector)"]
  Diff --> Wire["BroadcastChannel / WebRTC / snapshot"]
```

`crates/crdt-core` implements the data types and the merge rules. `crates/crdt-wasm` exposes them to JavaScript as JSON strings. `apps/web` owns persistence, transports, and the editor.

## Causal identity and ordering

A Hybrid Logical Clock is a pair `(wall_ms, logical)`.

- A local event sets `wall_ms` to `max(previous wall, now)`. If the wall time did not advance, `logical` increments.
- Receiving a remote timestamp moves the clock to a value strictly greater than both the previous local clock and the remote timestamp.

An operation identifier is:

```text
OpId = (Hlc, PeerId)
```

`PeerId` is the author's 32-byte Ed25519 public key. Ordering is lexicographic: first the clock, then the peer id. Two replicas that observe the same identifiers therefore agree on which concurrent write is later, even when their wall clocks differ.

Each peer also assigns a dense sequence number `seq = 1, 2, 3, …` to the operations it authors. Sequence numbers are for synchronization, not for text order. Text order comes from the RGA integration rule.

## Sequence CRDT

Text is a Replicated Growable Array, in the same family as YATA.

Each Unicode scalar is a vertex:

| Field | Meaning |
| --- | --- |
| `id` | `OpId` of the insert |
| `origin` | `OpId` of the left neighbor at insertion time, or the document start |
| `ch` | the scalar |
| `deleted` | tombstone flag |

### Insert

A local insert at visible index `i` uses the visible scalar at `i - 1` as the origin, or the start if `i = 0`. A multi-scalar insert chains each new vertex to the one just created, so a typed word stays together.

Integration walks forward from the origin and decides where the new vertex belongs:

1. If the next vertex originated strictly to the left of the insertion origin, the scan has left this origin's subtree. Stop.
2. If the next vertex has the same origin, it is a concurrent sibling. The sibling with the greater `OpId` stays closer to the origin. If the existing sibling wins, skip it and continue; otherwise stop and insert here.
3. If the next vertex originated to the right of the insertion origin, it sits inside a concurrent sibling's subtree. Skip it.

The rule is deterministic and does not depend on arrival order. The RGA unit tests insert the same two characters in opposite orders and expect the same string.

### Delete

A delete names the target `OpId` and sets `deleted = true`. The vertex stays in the sequence. Later inserts may still use it as an origin, which is what makes a delete/insert race converge instead of dropping the insert.

Materialization walks the sequence and skips tombstones.

### Causal readiness

An insert whose origin is unknown, or a delete whose target is unknown, is stored in the operation log and held in a pending set. After each newly applied operation, the pending set is drained until no further dependency is satisfied. Out-of-order delivery therefore delays visibility; it does not drop the operation.

## LWW-Map

Document metadata is a map from string key to a register `(value | tombstone, OpId)`.

`apply(key, value, stamp)` replaces the register only when `stamp` is greater than the stamp already stored. A delete writes a tombstone with its own stamp, so an older set that arrives late cannot resurrect the key.

Concurrent title edits commute: both replicas keep the register with the greatest `OpId`.

## Delta-state synchronization

The state vector maps each peer id to the highest contiguous `seq` received from that peer. A gap means the vector does not advance, so the next `diff` still asks for the missing operation.

```text
diff(remote_sv) = { op | op.seq > remote_sv[op.peer] }
```

The diff includes operations that are received but still pending, so a dependency can travel in the same batch as the operation that needs it.

`merge(delta)` does the following for each operation:

1. Verify the Ed25519 signature over the canonical byte encoding.
2. Check that `peer_id` equals the signing public key.
3. Ignore the operation if `(peer, seq)` is already in the log.
4. Observe the remote HLC.
5. Append the operation and apply it, or park it if a dependency is missing.

Applying the same delta twice changes nothing the second time. That is the idempotency half of Strong Eventual Consistency.

## Authorship

Each replica holds an Ed25519 secret key. The signed message is a domain-separated binary encoding of the public key, sequence, HLC, and operation body. JSON is only a transport form; verification rebuilds the canonical bytes from the parsed fields.

A replica rejects an operation when:

- the signature does not verify,
- the claimed peer id is not the public key,
- the sequence number is zero.

Rejected operations are not entered into the log and are not applied. There is no central authority to ask. A peer that does not hold the secret key cannot forge another peer's edits.

Shareable snapshots contain the public operation log and omit the secret key. Importing a snapshot merges operations into the receiver's own identity. The IndexedDB snapshot is different: it keeps the secret key so a reload continues as the same peer.

## Strong Eventual Consistency

Loom aims at the usual SEC contract for these CRDTs:

- **Eventual delivery.** If a correct replica has an operation, anti-entropy can hand that operation to any other correct replica. The playground's Sync button and the tab/WebRTC hello exchange are anti-entropy.
- **Convergence.** Replicas that have delivered the same set of operations have equivalent state: the same visible text, the same visible metadata, and the same SHA-256 document hash.
- **Commutativity, associativity, idempotency.** The chaos suite merges independently authored deltas in different orders, replays them, and checks that the materialized documents match.

The document hash covers the materialized text and the visible metadata map. It does not cover tombstones or peer identity, because those can differ while the document a reader sees is the same. The inspector compares hashes of online peers for that reason.

## What the host is responsible for

The core does not open sockets and does not touch IndexedDB.

- The web app writes the local snapshot, including the secret key, to IndexedDB after edits.
- `BroadcastChannel` carries hello, request, and delta messages between tabs of the same origin.
- WebRTC uses a copy-paste offer/answer handshake, then the same messages on a data channel.
- A STUN server may help the browsers find a candidate address. Document bytes do not go to that server.

If a transport drops a message, the next state-vector exchange repairs the gap. Merge does not require exactly-once delivery.
