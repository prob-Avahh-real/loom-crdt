/* tslint:disable */
/* eslint-disable */

/**
 * One collaborative document replica, owned by a single browser peer.
 */
export class LoomDoc {
    free(): void;
    [Symbol.dispose](): void;
    /**
     * Minimal delta of operations the remote state vector has not yet seen.
     */
    computeDelta(remote_state_vector: string): string;
    deleteMeta(key: string): string;
    /**
     * Delete `len` Unicode scalars starting at `index`. Returns the signed delta JSON.
     */
    deleteText(index: number, len: number): string;
    documentHash(): string;
    /**
     * Local snapshot, including the secret key. Keep this in IndexedDB only.
     */
    exportLocalSnapshot(): string;
    /**
     * Shareable `.loom.json` snapshot with operations but no secret key.
     */
    exportSnapshot(): string;
    /**
     * Merge a shareable snapshot into this replica. Identity is unchanged.
     */
    importSnapshot(snapshot: string): string;
    /**
     * Insert `text` at a Unicode-scalar index. Returns the signed delta JSON.
     */
    insertText(index: number, text: string): string;
    inspect(): string;
    /**
     * Verify signatures and merge a remote delta. Returns a JSON merge report.
     */
    mergeDelta(delta_json: string): string;
    /**
     * Visible metadata as a JSON object of string keys and values.
     */
    metadata(): string;
    /**
     * Create a fresh replica with a newly generated Ed25519 identity.
     */
    constructor();
    opCount(): number;
    opLog(): string;
    peerId(): string;
    peerShort(): string;
    pendingCount(): number;
    /**
     * Restore a local snapshot previously produced by [`LoomDoc::export_local_snapshot`].
     */
    static restoreLocal(snapshot: string): LoomDoc;
    setMeta(key: string, value: string): string;
    signaturesValid(): boolean;
    stateVector(): string;
    text(): string;
}

export function start(): void;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly __wbg_loomdoc_free: (a: number, b: number) => void;
    readonly loomdoc_computeDelta: (a: number, b: number, c: number) => [number, number, number, number];
    readonly loomdoc_deleteMeta: (a: number, b: number, c: number) => [number, number, number, number];
    readonly loomdoc_deleteText: (a: number, b: number, c: number) => [number, number, number, number];
    readonly loomdoc_documentHash: (a: number) => [number, number];
    readonly loomdoc_exportLocalSnapshot: (a: number) => [number, number, number, number];
    readonly loomdoc_exportSnapshot: (a: number) => [number, number, number, number];
    readonly loomdoc_importSnapshot: (a: number, b: number, c: number) => [number, number, number, number];
    readonly loomdoc_insertText: (a: number, b: number, c: number, d: number) => [number, number, number, number];
    readonly loomdoc_inspect: (a: number) => [number, number, number, number];
    readonly loomdoc_mergeDelta: (a: number, b: number, c: number) => [number, number, number, number];
    readonly loomdoc_metadata: (a: number) => [number, number, number, number];
    readonly loomdoc_new: () => number;
    readonly loomdoc_opCount: (a: number) => number;
    readonly loomdoc_opLog: (a: number) => [number, number, number, number];
    readonly loomdoc_peerId: (a: number) => [number, number];
    readonly loomdoc_peerShort: (a: number) => [number, number];
    readonly loomdoc_pendingCount: (a: number) => number;
    readonly loomdoc_restoreLocal: (a: number, b: number) => [number, number, number];
    readonly loomdoc_setMeta: (a: number, b: number, c: number, d: number, e: number) => [number, number, number, number];
    readonly loomdoc_signaturesValid: (a: number) => number;
    readonly loomdoc_stateVector: (a: number) => [number, number, number, number];
    readonly loomdoc_text: (a: number) => [number, number];
    readonly start: () => void;
    readonly __wbindgen_exn_store: (a: number) => void;
    readonly __externref_table_alloc: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_free: (a: number, b: number, c: number) => void;
    readonly __wbindgen_malloc: (a: number, b: number) => number;
    readonly __wbindgen_realloc: (a: number, b: number, c: number, d: number) => number;
    readonly __externref_table_dealloc: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
