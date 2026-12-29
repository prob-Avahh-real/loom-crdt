import type { LoomDoc } from "./wasm/crdt_wasm.js";
import type { MergeReport, SyncMessage } from "./types";

export function parseReport(json: string): MergeReport {
  return JSON.parse(json) as MergeReport;
}

/** Apply a remote delta and return the merge report. */
export function mergeInto(doc: LoomDoc, delta: string): MergeReport {
  return parseReport(doc.mergeDelta(delta));
}

export function deltaFor(doc: LoomDoc, remoteSv: string): string {
  return doc.computeDelta(remoteSv);
}

export function encodeMessage(message: SyncMessage): string {
  return JSON.stringify(message);
}

export function decodeMessage(raw: string): SyncMessage | null {
  try {
    const value = JSON.parse(raw) as SyncMessage;
    if (!value || typeof value !== "object" || !("type" in value)) return null;
    return value;
  } catch {
    return null;
  }
}

/**
 * Handle one sync message against a local replica.
 * Returns an optional reply the transport should send back.
 */
export function handleSyncMessage(
  doc: LoomDoc,
  message: SyncMessage,
  selfId: string,
): { reply?: SyncMessage; merged?: MergeReport } {
  if (message.from === selfId) return {};
  if (message.type === "hello" || message.type === "request") {
    const delta = deltaFor(doc, message.sv);
    const parsed = JSON.parse(delta) as { ops: unknown[] };
    if (parsed.ops.length === 0) return {};
    return { reply: { type: "delta", from: selfId, delta } };
  }
  if (message.type === "delta") {
    const merged = mergeInto(doc, message.delta);
    if (merged.applied > 0 || merged.pending > 0) {
      return {
        merged,
        reply: { type: "request", from: selfId, sv: doc.stateVector() },
      };
    }
    return { merged };
  }
  return {};
}
