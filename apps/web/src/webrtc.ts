const ICE_SERVERS: RTCIceServer[] = [{ urls: "stun:stun.l.google.com:19302" }];

export interface SignalBlob {
  kind: "offer" | "answer";
  sdp: RTCSessionDescriptionInit;
}

export function encodeSignal(blob: SignalBlob): string {
  return JSON.stringify(blob);
}

export function decodeSignal(raw: string): SignalBlob {
  const value = JSON.parse(raw) as SignalBlob;
  if (!value?.sdp?.sdp || (value.kind !== "offer" && value.kind !== "answer")) {
    throw new Error("Paste a Loom offer or answer blob.");
  }
  return value;
}

async function waitForIce(pc: RTCPeerConnection): Promise<void> {
  if (pc.iceGatheringState === "complete") return;
  await new Promise<void>((resolve) => {
    const check = () => {
      if (pc.iceGatheringState === "complete") {
        pc.removeEventListener("icegatheringstatechange", check);
        resolve();
      }
    };
    pc.addEventListener("icegatheringstatechange", check);
    // Some browsers never flip to complete if no candidates arrive.
    window.setTimeout(() => resolve(), 2500);
  });
}

export class PeerLink {
  readonly pc: RTCPeerConnection;
  channel: RTCDataChannel | null = null;
  onOpen: (() => void) | null = null;
  onMessage: ((data: string) => void) | null = null;
  onClose: (() => void) | null = null;

  constructor() {
    this.pc = new RTCPeerConnection({ iceServers: ICE_SERVERS });
    this.pc.ondatachannel = (event) => this.attach(event.channel);
    this.pc.onconnectionstatechange = () => {
      if (this.pc.connectionState === "failed" || this.pc.connectionState === "closed") {
        this.onClose?.();
      }
    };
  }

  private attach(channel: RTCDataChannel): void {
    this.channel = channel;
    channel.onopen = () => this.onOpen?.();
    channel.onclose = () => this.onClose?.();
    channel.onmessage = (event) => {
      if (typeof event.data === "string") this.onMessage?.(event.data);
    };
  }

  async createOffer(): Promise<string> {
    const channel = this.pc.createDataChannel("loom-crdt", { ordered: true });
    this.attach(channel);
    const offer = await this.pc.createOffer();
    await this.pc.setLocalDescription(offer);
    await waitForIce(this.pc);
    const local = this.pc.localDescription;
    if (!local) throw new Error("Failed to create a local offer.");
    return encodeSignal({ kind: "offer", sdp: local.toJSON() });
  }

  async acceptOffer(raw: string): Promise<string> {
    const signal = decodeSignal(raw);
    if (signal.kind !== "offer") throw new Error("Expected an offer blob.");
    await this.pc.setRemoteDescription(signal.sdp);
    const answer = await this.pc.createAnswer();
    await this.pc.setLocalDescription(answer);
    await waitForIce(this.pc);
    const local = this.pc.localDescription;
    if (!local) throw new Error("Failed to create a local answer.");
    return encodeSignal({ kind: "answer", sdp: local.toJSON() });
  }

  async acceptAnswer(raw: string): Promise<void> {
    const signal = decodeSignal(raw);
    if (signal.kind !== "answer") throw new Error("Expected an answer blob.");
    await this.pc.setRemoteDescription(signal.sdp);
  }

  send(data: string): void {
    if (this.channel && this.channel.readyState === "open") {
      this.channel.send(data);
    }
  }

  close(): void {
    this.channel?.close();
    this.pc.close();
  }
}
