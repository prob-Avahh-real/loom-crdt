export interface MergeReport {
  applied: number;
  duplicates: number;
  pending: number;
  rejected: number;
  verified: boolean;
}

export interface Inspect {
  peer_id: string;
  text: string;
  metadata: Record<string, string>;
  hash: string;
  op_count: number;
  pending: number;
  state_vector: { clocks: Record<string, number> };
  signatures_valid: boolean;
  hlc: { wall_ms: number; logical: number };
}

export type SyncMessage =
  | { type: "hello"; from: string; sv: string }
  | { type: "delta"; from: string; delta: string }
  | { type: "request"; from: string; sv: string };
