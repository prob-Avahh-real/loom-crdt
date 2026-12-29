import "./styles.css";
import init, { LoomDoc } from "./wasm/crdt_wasm.js";
import { diffText } from "./diff";
import { idbGet, idbSet } from "./storage";
import { deltaFor, decodeMessage, encodeMessage, handleSyncMessage, mergeInto, parseReport } from "./sync";
import type { Inspect, MergeReport } from "./types";
import { PeerLink } from "./webrtc";

const OPS_KEY = "local-ops-v1";
const LEGACY_KEY = "local-doc-v1";
const TAB_KEY = "loom-tab-snapshot-v1";
const CHANNEL = "loom-crdt-v1";
const PEER_NAMES = ["Copper", "Tide", "Fern"] as const;
const PEER_SEED = "Three replicas, one document. Take a peer offline and keep typing.";

interface PlayPeer {
  name: string;
  doc: LoomDoc;
  online: boolean;
  lastReport: MergeReport | null;
}

const app = document.querySelector<HTMLDivElement>("#app");
if (!app) throw new Error("missing #app");

let playground: PlayPeer[] = [];
let localDoc: LoomDoc | null = null;
let channel: BroadcastChannel | null = null;
let link: PeerLink | null = null;
let persistTimer = 0;
let tabStatus = "BroadcastChannel idle";
let rtcStatus = "No WebRTC peer";

function inspectOf(doc: LoomDoc): Inspect {
  return JSON.parse(doc.inspect()) as Inspect;
}

function shortHash(hash: string): string {
  return hash.slice(0, 12);
}

function metaTitle(doc: LoomDoc): string {
  const meta = JSON.parse(doc.metadata()) as Record<string, string>;
  return meta.title ?? "";
}

function applyEditorDiff(doc: LoomDoc, previous: string, next: string): string[] {
  const edit = diffText(previous, next);
  const deltas: string[] = [];
  if (edit.removed > 0) deltas.push(doc.deleteText(edit.index, edit.removed));
  if (edit.inserted.length > 0) deltas.push(doc.insertText(edit.index, edit.inserted));
  return deltas;
}

function seedPlayground(): void {
  for (const peer of playground) peer.doc.free();
  const founder = new LoomDoc();
  founder.insertText(0, PEER_SEED);
  founder.setMeta("title", "Partition notes");
  const snapshot = founder.exportSnapshot();
  playground = PEER_NAMES.map((name, index) => {
    const doc = index === 0 ? founder : new LoomDoc();
    if (index !== 0) doc.importSnapshot(snapshot);
    return { name, doc, online: true, lastReport: null };
  });
}

function onlinePeers(): PlayPeer[] {
  return playground.filter((peer) => peer.online);
}

function pushToOnline(from: PlayPeer, deltas: string[]): void {
  if (!from.online) return;
  for (const delta of deltas) {
    const parsed = JSON.parse(delta) as { ops: unknown[] };
    if (!parsed.ops.length) continue;
    for (const peer of playground) {
      if (peer === from || !peer.online) continue;
      peer.lastReport = mergeInto(peer.doc, delta);
    }
  }
}

function syncOnlinePeers(): void {
  const peers = onlinePeers();
  for (let round = 0; round < peers.length + 1; round += 1) {
    for (const from of peers) {
      for (const to of peers) {
        if (from === to) continue;
        const delta = deltaFor(from.doc, to.doc.stateVector());
        to.lastReport = mergeInto(to.doc, delta);
      }
    }
  }
}

function convergenceLabel(): { text: string; ok: boolean } {
  const peers = onlinePeers();
  if (peers.length === 0) return { text: "No online peers", ok: false };
  const hashes = new Set(peers.map((peer) => peer.doc.documentHash()));
  if (hashes.size === 1) {
    const offline = playground.length - peers.length;
    return {
      text: offline > 0 ? `Online peers converged · ${offline} partitioned` : "All peers converged",
      ok: true,
    };
  }
  return { text: "Online peers have diverged", ok: false };
}

function render(): void {
  const badge = convergenceLabel();
  app!.innerHTML = `
    <div class="shell">
      <header class="hero">
        <div class="eyebrow">Local-first · offline-first · no central store</div>
        <h1>Loom CRDT</h1>
        <p class="lede">
          A collaborative document engine that keeps the yarn on your machine.
          Edits are signed CRDT operations. Replicas merge them directly —
          across tabs, across a WebRTC data channel, or from a <code>.loom.json</code> snapshot.
        </p>
        <nav class="nav" aria-label="Views">
          <button data-view="playground" class="active">Partition playground</button>
          <button data-view="device">This browser</button>
          <button data-view="about">How it syncs</button>
        </nav>
      </header>

      <section class="panel active" id="view-playground">
        <div class="toolbar">
          <div class="badge ${badge.ok ? "ok" : "warn"}" id="converge-badge">${badge.text}</div>
          <div>
            <button class="btn primary" id="sync-btn">Sync / Reconnect</button>
            <button class="btn" id="reset-btn">Reset playground</button>
          </div>
        </div>
        <div class="grid">
          ${playground.map((peer, index) => peerCard(peer, index)).join("")}
        </div>
        <div class="inspector">
          <table>
            <thead>
              <tr>
                <th>Peer</th>
                <th>Link</th>
                <th>Ops</th>
                <th>Signatures</th>
                <th>State vector</th>
                <th>SHA-256</th>
              </tr>
            </thead>
            <tbody>
              ${playground.map((peer) => inspectorRow(peer)).join("")}
            </tbody>
          </table>
        </div>
      </section>

      <section class="panel" id="view-device">
        <div class="device">
          <div class="card">
            <header>
              <div>
                <h2 class="peer-name">This replica</h2>
                <div class="peer-id" id="local-peer"></div>
              </div>
              <div class="badge" id="local-hash"></div>
            </header>
            <label class="field">Title
              <input id="local-title" type="text" />
            </label>
            <label class="field">Document
              <textarea id="local-text" spellcheck="false"></textarea>
            </label>
            <p class="hint">Saved in IndexedDB. Reload the page or edit while offline — the op log stays here.</p>
            <div class="toolbar">
              <button class="btn" id="export-btn">Export .loom.json</button>
              <label class="btn">Import snapshot
                <input id="import-file" type="file" accept=".json,application/json" hidden />
              </label>
            </div>
          </div>
          <div class="stack">
            <div class="card">
              <h2 class="peer-name">Multi-tab sync</h2>
              <p class="hint">Open this page in a second tab. Each tab is its own replica; edits travel over <code>BroadcastChannel</code> with no server.</p>
              <div class="status-line" id="tab-status">${tabStatus}</div>
            </div>
            <div class="card">
              <h2 class="peer-name">WebRTC handshake</h2>
              <p class="hint">Copy an offer to the other browser, paste the answer back. The data channel carries signed deltas only.</p>
              <div class="status-line" id="rtc-status">${rtcStatus}</div>
              <div class="toolbar">
                <button class="btn primary" id="rtc-offer">Create offer</button>
                <button class="btn" id="rtc-accept">Accept offer</button>
                <button class="btn" id="rtc-answer">Accept answer</button>
              </div>
              <label class="field">Local signal
                <textarea id="rtc-local" readonly></textarea>
              </label>
              <label class="field">Remote signal
                <textarea id="rtc-remote" placeholder="Paste the other browser's offer or answer"></textarea>
              </label>
            </div>
          </div>
        </div>
      </section>

      <section class="panel" id="view-about">
        <div class="card">
          <h2 class="peer-name">What converges</h2>
          <p class="hint">
            Text is an RGA sequence. Each character remembers the identifier of the character it was typed after.
            Concurrent inserts at the same place are ordered by Hybrid Logical Clock and peer id.
            Deletes leave tombstones, so a late insert can still find its origin.
            Metadata is a Last-Write-Wins map. Every operation is signed with the author's Ed25519 key,
            and a replica merges only deltas whose signatures verify.
          </p>
          <p class="hint">
            Sync is delta-state: a peer advertises a state vector, the other side returns the missing operations,
            and merge is commutative, associative, and idempotent. That is Strong Eventual Consistency —
            once the same set of operations has been delivered, every replica shows the same document.
          </p>
        </div>
      </section>

      <p class="footer-note">Loom CRDT · MIT · zero central storage</p>
    </div>
  `;
  bindChrome();
  bindPlayground();
  bindDevice();
  paintDevice();
}

function peerCard(peer: PlayPeer, index: number): string {
  const info = inspectOf(peer.doc);
  return `
    <article class="card ${peer.online ? "" : "offline"}" data-peer="${index}">
      <header>
        <div>
          <h2 class="peer-name">${peer.name}</h2>
          <div class="peer-id">${peer.doc.peerShort()} · ${peer.doc.peerId().slice(0, 16)}…</div>
        </div>
        <label class="toggle">
          <input type="checkbox" data-online="${index}" ${peer.online ? "checked" : ""} />
          ${peer.online ? "Online" : "Offline"}
        </label>
      </header>
      <label class="field">Title
        <input type="text" data-title="${index}" value="${escapeAttr(metaTitle(peer.doc))}" />
      </label>
      <label class="field">Editor
        <textarea data-editor="${index}" spellcheck="false">${escapeHtml(peer.doc.text())}</textarea>
      </label>
      <div class="hash" data-foot="${index}">${shortHash(info.hash)} · ${info.op_count} ops</div>
    </article>
  `;
}

function inspectorRow(peer: PlayPeer): string {
  const info = inspectOf(peer.doc);
  const clocks = Object.entries(info.state_vector.clocks)
    .map(([id, seq]) => `${id.slice(0, 6)}:${seq}`)
    .join(" ");
  const verified = peer.lastReport ? peer.lastReport.verified && info.signatures_valid : info.signatures_valid;
  return `
    <tr>
      <td>${peer.name}<div class="peer-id">${peer.doc.peerShort()}</div></td>
      <td>${peer.online ? "Online" : "Offline"}</td>
      <td>${info.op_count}${info.pending ? ` · ${info.pending} pending` : ""}</td>
      <td>${verified ? "verified" : "rejected"}</td>
      <td class="hash">${clocks || "—"}</td>
      <td class="hash">${shortHash(info.hash)}</td>
    </tr>
  `;
}

function escapeHtml(value: string): string {
  return value
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;");
}

function escapeAttr(value: string): string {
  return escapeHtml(value).replaceAll('"', "&quot;");
}

function bindChrome(): void {
  const buttons = app!.querySelectorAll<HTMLButtonElement>(".nav button");
  buttons.forEach((button) => {
    button.addEventListener("click", () => {
      buttons.forEach((other) => other.classList.toggle("active", other === button));
      app!.querySelectorAll(".panel").forEach((panel) => panel.classList.remove("active"));
      const view = button.dataset.view;
      app!.querySelector(`#view-${view}`)?.classList.add("active");
    });
  });
}

function refreshPlaygroundDom(): void {
  const badge = convergenceLabel();
  const badgeEl = document.querySelector("#converge-badge");
  if (badgeEl) {
    badgeEl.textContent = badge.text;
    badgeEl.className = `badge ${badge.ok ? "ok" : "warn"}`;
  }
  playground.forEach((peer, index) => {
    const editor = document.querySelector<HTMLTextAreaElement>(`[data-editor="${index}"]`);
    const title = document.querySelector<HTMLInputElement>(`[data-title="${index}"]`);
    if (editor && editor.value !== peer.doc.text() && document.activeElement !== editor) {
      editor.value = peer.doc.text();
    } else if (editor && document.activeElement !== editor) {
      editor.value = peer.doc.text();
    }
    if (title && document.activeElement !== title) title.value = metaTitle(peer.doc);
    const foot = document.querySelector(`[data-foot="${index}"]`);
    if (foot) foot.textContent = `${shortHash(peer.doc.documentHash())} · ${peer.doc.opCount()} ops`;
    const card = document.querySelector(`[data-peer="${index}"]`);
    card?.classList.toggle("offline", !peer.online);
  });
  const tbody = document.querySelector("#view-playground tbody");
  if (tbody) tbody.innerHTML = playground.map((peer) => inspectorRow(peer)).join("");
}

function bindPlayground(): void {
  document.querySelector("#sync-btn")?.addEventListener("click", () => {
    syncOnlinePeers();
    refreshPlaygroundDom();
    // Force editor text even if focused, after an explicit sync.
    playground.forEach((peer, index) => {
      const editor = document.querySelector<HTMLTextAreaElement>(`[data-editor="${index}"]`);
      if (editor) editor.value = peer.doc.text();
      const title = document.querySelector<HTMLInputElement>(`[data-title="${index}"]`);
      if (title) title.value = metaTitle(peer.doc);
    });
  });
  document.querySelector("#reset-btn")?.addEventListener("click", () => {
    seedPlayground();
    render();
  });

  playground.forEach((peer, index) => {
    const editor = document.querySelector<HTMLTextAreaElement>(`[data-editor="${index}"]`);
    const title = document.querySelector<HTMLInputElement>(`[data-title="${index}"]`);
    const online = document.querySelector<HTMLInputElement>(`[data-online="${index}"]`);

    editor?.addEventListener("input", () => {
      const previous = peer.doc.text();
      const next = editor.value;
      const deltas = applyEditorDiff(peer.doc, previous, next);
      pushToOnline(peer, deltas);
      refreshPlaygroundDom();
    });

    title?.addEventListener("change", () => {
      const delta = peer.doc.setMeta("title", title.value);
      pushToOnline(peer, [delta]);
      refreshPlaygroundDom();
    });

    online?.addEventListener("change", () => {
      peer.online = online.checked;
      const label = online.parentElement;
      if (label) label.lastChild!.textContent = peer.online ? " Online" : " Offline";
      refreshPlaygroundDom();
    });
  });
}

function schedulePersist(): void {
  window.clearTimeout(persistTimer);
  persistTimer = window.setTimeout(() => {
    if (!localDoc) return;
    // sessionStorage keeps this tab's signing identity across reloads.
    // IndexedDB stores the shareable op log so every tab, and a later reload,
    // can merge the same document without sharing one sequence counter.
    sessionStorage.setItem(TAB_KEY, localDoc.exportLocalSnapshot());
    void idbSet(OPS_KEY, localDoc.exportSnapshot());
  }, 120);
}

async function loadLocalDoc(): Promise<LoomDoc> {
  const tabSnap = sessionStorage.getItem(TAB_KEY);
  const doc = tabSnap ? LoomDoc.restoreLocal(tabSnap) : new LoomDoc();
  const ops = (await idbGet(OPS_KEY)) ?? (await idbGet(LEGACY_KEY));
  if (ops) {
    doc.importSnapshot(ops);
  } else if (!tabSnap) {
    doc.insertText(0, "This replica lives in your browser.");
    doc.setMeta("title", "Local notebook");
  }
  sessionStorage.setItem(TAB_KEY, doc.exportLocalSnapshot());
  await idbSet(OPS_KEY, doc.exportSnapshot());
  return doc;
}

function paintDevice(): void {
  if (!localDoc) return;
  const peer = document.querySelector("#local-peer");
  const hash = document.querySelector("#local-hash");
  const text = document.querySelector<HTMLTextAreaElement>("#local-text");
  const title = document.querySelector<HTMLInputElement>("#local-title");
  if (peer) peer.textContent = localDoc.peerId();
  if (hash) hash.textContent = shortHash(localDoc.documentHash());
  if (text && text.value !== localDoc.text()) {
    const start = text.selectionStart;
    const end = text.selectionEnd;
    const previous = text.value;
    const next = localDoc.text();
    text.value = next;
    // Keep the caret stable when a remote merge lands in a focused editor.
    // A stale focused textarea would otherwise be diffed against the merged
    // document on the next keystroke and could delete the remote edit.
    if (document.activeElement === text) {
      const atEnd = start === previous.length && end === previous.length;
      text.selectionStart = atEnd ? next.length : Math.min(start, next.length);
      text.selectionEnd = atEnd ? next.length : Math.min(end, next.length);
    }
  }
  if (title && document.activeElement !== title) title.value = metaTitle(localDoc);
  const tab = document.querySelector("#tab-status");
  const rtc = document.querySelector("#rtc-status");
  if (tab) tab.textContent = tabStatus;
  if (rtc) rtc.textContent = rtcStatus;
}

function broadcastLocal(deltas: string[]): void {
  if (!localDoc || !channel) return;
  for (const delta of deltas) {
    channel.postMessage(encodeMessage({ type: "delta", from: localDoc.peerId(), delta }));
  }
  link?.send(encodeMessage({ type: "hello", from: localDoc.peerId(), sv: localDoc.stateVector() }));
  for (const delta of deltas) {
    link?.send(encodeMessage({ type: "delta", from: localDoc.peerId(), delta }));
  }
}

function onRemoteMessage(raw: string, transport: "tab" | "rtc"): void {
  if (!localDoc) return;
  const message = decodeMessage(raw);
  if (!message) return;
  const result = handleSyncMessage(localDoc, message, localDoc.peerId());
  if (result.merged && (result.merged.applied > 0 || result.merged.rejected > 0)) {
    schedulePersist();
    paintDevice();
    if (transport === "tab") tabStatus = `Merged ${result.merged.applied} remote ops`;
    if (transport === "rtc") rtcStatus = `Merged ${result.merged.applied} remote ops`;
  }
  if (result.reply) {
    const encoded = encodeMessage(result.reply);
    if (transport === "tab") channel?.postMessage(encoded);
    if (transport === "rtc") link?.send(encoded);
  }
}

function bindDevice(): void {
  const text = document.querySelector<HTMLTextAreaElement>("#local-text");
  const title = document.querySelector<HTMLInputElement>("#local-title");
  text?.addEventListener("input", () => {
    if (!localDoc || !text) return;
    const deltas = applyEditorDiff(localDoc, localDoc.text(), text.value);
    broadcastLocal(deltas);
    schedulePersist();
    paintDevice();
  });
  title?.addEventListener("change", () => {
    if (!localDoc || !title) return;
    const delta = localDoc.setMeta("title", title.value);
    broadcastLocal([delta]);
    schedulePersist();
    paintDevice();
  });

  document.querySelector("#export-btn")?.addEventListener("click", () => {
    if (!localDoc) return;
    const blob = new Blob([localDoc.exportSnapshot()], { type: "application/json" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = "document.loom.json";
    anchor.click();
    URL.revokeObjectURL(url);
  });

  document.querySelector<HTMLInputElement>("#import-file")?.addEventListener("change", async (event) => {
    const input = event.target as HTMLInputElement;
    const file = input.files?.[0];
    if (!file || !localDoc) return;
    const json = await file.text();
    const report = parseReport(localDoc.importSnapshot(json));
    tabStatus = `Imported snapshot · applied ${report.applied}`;
    broadcastLocal([localDoc.computeDelta(JSON.stringify({ clocks: {} }))]);
    schedulePersist();
    paintDevice();
    input.value = "";
  });

  document.querySelector("#rtc-offer")?.addEventListener("click", async () => {
    link?.close();
    link = wireLink(new PeerLink());
    const offer = await link.createOffer();
    const box = document.querySelector<HTMLTextAreaElement>("#rtc-local");
    if (box) box.value = offer;
    rtcStatus = "Offer ready — paste it into the other browser";
    paintDevice();
  });

  document.querySelector("#rtc-accept")?.addEventListener("click", async () => {
    const remote = document.querySelector<HTMLTextAreaElement>("#rtc-remote")?.value ?? "";
    link?.close();
    link = wireLink(new PeerLink());
    const answer = await link.acceptOffer(remote);
    const box = document.querySelector<HTMLTextAreaElement>("#rtc-local");
    if (box) box.value = answer;
    rtcStatus = "Answer ready — paste it back to the offering browser";
    paintDevice();
  });

  document.querySelector("#rtc-answer")?.addEventListener("click", async () => {
    const remote = document.querySelector<HTMLTextAreaElement>("#rtc-remote")?.value ?? "";
    if (!link) throw new Error("Create an offer before accepting an answer.");
    await link.acceptAnswer(remote);
    rtcStatus = "Answer applied — waiting for the data channel";
    paintDevice();
  });
}

function wireLink(next: PeerLink): PeerLink {
  next.onOpen = () => {
    rtcStatus = "Data channel open";
    if (localDoc) {
      next.send(encodeMessage({ type: "hello", from: localDoc.peerId(), sv: localDoc.stateVector() }));
    }
    paintDevice();
  };
  next.onMessage = (data) => onRemoteMessage(data, "rtc");
  next.onClose = () => {
    rtcStatus = "Data channel closed";
    paintDevice();
  };
  return next;
}

async function boot(): Promise<void> {
  await init();
  seedPlayground();

  localDoc = await loadLocalDoc();

  channel = new BroadcastChannel(CHANNEL);
  channel.onmessage = (event) => {
    if (typeof event.data === "string") onRemoteMessage(event.data, "tab");
  };
  channel.postMessage(encodeMessage({ type: "hello", from: localDoc.peerId(), sv: localDoc.stateVector() }));
  tabStatus = "Listening for other tabs";

  render();
}

boot().catch((error: unknown) => {
  app!.textContent = error instanceof Error ? error.message : "Failed to start Loom CRDT";
});
