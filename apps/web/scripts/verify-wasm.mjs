/**
 * Load the Node build of the WASM package and prove two replicas converge.
 *
 * Build first:
 *   wasm-pack build crates/crdt-wasm --target nodejs --out-dir pkg-node --release
 */
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const root = join(dirname(fileURLToPath(import.meta.url)), "../../..");
const wasm = require(join(root, "crates/crdt-wasm/pkg-node/crdt_wasm.js"));

function assert(condition, message) {
  if (!condition) {
    throw new Error(message);
  }
}

const a = new wasm.LoomDoc();
const b = new wasm.LoomDoc();

a.insertText(0, "hello");
b.insertText(0, "world");
a.setMeta("title", "Alpha");
b.setMeta("title", "Beta");

const deltaA = a.computeDelta(b.stateVector());
const deltaB = b.computeDelta(a.stateVector());
const reportA = JSON.parse(a.mergeDelta(deltaB));
const reportB = JSON.parse(b.mergeDelta(deltaA));

assert(reportA.verified && reportB.verified, "signatures should verify");
assert(a.text() === b.text(), `text diverged: ${a.text()} vs ${b.text()}`);
assert(a.documentHash() === b.documentHash(), "document hashes diverged");
assert(a.text().includes("hello") && a.text().includes("world"), "both inserts should survive");

// Tampered signature must be rejected and must not change the replica.
const victim = new wasm.LoomDoc();
const honest = new wasm.LoomDoc();
honest.insertText(0, "safe");
const delta = JSON.parse(honest.computeDelta(victim.stateVector()));
delta.ops[0].sig = "00".repeat(64);
const rejected = JSON.parse(victim.mergeDelta(JSON.stringify(delta)));
assert(rejected.rejected === 1, "tampered op should be rejected");
assert(victim.text() === "", "tampered op must not apply");

// Duplicate delivery is idempotent.
const again = JSON.parse(b.mergeDelta(deltaA));
assert(again.duplicates > 0, "replayed delta should count as duplicate");
assert(a.text() === b.text(), "replay must not change converged text");

const snapshot = a.exportSnapshot();
const c = new wasm.LoomDoc();
c.importSnapshot(snapshot);
assert(c.text() === a.text(), "snapshot import should reproduce text");

console.log("wasm verification passed");
console.log(`converged text: ${JSON.stringify(a.text())}`);
console.log(`hash: ${a.documentHash()}`);
