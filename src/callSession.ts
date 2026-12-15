// 一对一语音通话的连接过程（v3.2.17）：取麦克风、呼叫或接听、经服务端交换 WebRTC 信令、断线恢复与挂断。
// 只在通话窗口里运行；浏览器与后端接口都由参数传入，便于单测。
import { microphoneError, type CallPhase } from "./callView";
import { errorMessage } from "./format";
import type { ChatCall, ChatCallEvent, ChatCallRecord, ChatCallSession } from "./types";

/** 与服务端一致（crates/core/src/chat.rs 的 `CALL_PING_SECONDS`）。 */
const PING_MS = 15_000;
/** 候选地址攒一小段时间一起发，减少请求。 */
const CANDIDATE_BATCH_MS = 150;
/** 连接中断后多久还没自己恢复就重新协商，以及总共等多久后放弃。 */
const RESTART_DELAY_MS = 3_000;
const GIVE_UP_MS = 30_000;

export interface CallApi {
  callDial: () => Promise<ChatCallSession>;
  callAccept: () => Promise<ChatCallSession>;
  callSignal: (kind: string, data: string) => Promise<void>;
  callPing: () => Promise<boolean>;
  callHangUp: () => Promise<void>;
}

export interface CallDeps {
  api: CallApi;
  getMicrophone: () => Promise<MediaStream>;
  createPeer: (config: RTCConfiguration) => RTCPeerConnection;
  now?: () => number;
}

export interface CallSnapshot {
  phase: CallPhase;
  muted: boolean;
  /** 音频第一次接通的时间（毫秒），还没接通时为空。 */
  connectedAt: number | null;
  /** 结束的结果；没有建立通话就失败时只有 `error`。 */
  result: ChatCallRecord | null;
  error: string;
}

export class CallSession {
  private snapshot: CallSnapshot;
  private callId: string | null;
  private stream: MediaStream | null = null;
  private peer: RTCPeerConnection | null = null;
  /** 连接参数到手之前收到的信令。 */
  private queued: { kind: string; data: string }[] = [];
  /** 远端描述设置之前收到的候选地址。 */
  private remoteCandidates: RTCIceCandidateInit[] = [];
  private localCandidates: RTCIceCandidateInit[] = [];
  private work: Promise<void> = Promise.resolve();
  private timers = new Map<string, ReturnType<typeof setTimeout>>();

  constructor(
    private readonly incoming: boolean,
    call: ChatCall | null,
    private readonly deps: CallDeps,
    private readonly onChange: (snapshot: CallSnapshot) => void,
    private readonly onRemoteStream: (stream: MediaStream) => void
  ) {
    this.callId = call?.id ?? null;
    this.snapshot = { phase: incoming ? "ringing" : "preparing", muted: false, connectedAt: null, result: null, error: "" };
  }

  get state() {
    return this.snapshot;
  }

  private update(patch: Partial<CallSnapshot>) {
    this.snapshot = { ...this.snapshot, ...patch };
    this.onChange(this.snapshot);
  }

  private get over() {
    return this.snapshot.phase === "ended";
  }

  private after(name: string, delay: number, run: () => void) {
    this.cancel(name);
    this.timers.set(name, setTimeout(run, delay));
  }

  private cancel(name: string) {
    clearTimeout(this.timers.get(name));
    this.timers.delete(name);
  }

  private async openMicrophone() {
    try {
      const stream = await this.deps.getMicrophone();
      // 等待授权期间已经挂断：立即释放麦克风。
      if (this.over) stream.getTracks().forEach(track => track.stop());
      else this.stream = stream;
      return !this.over;
    } catch (error) {
      console.warn("[call] 取得麦克风失败", error);
      this.fail(microphoneError(error));
      return false;
    }
  }

  /** 呼叫对方：先拿到麦克风再呼叫，避免对方接起来却没有声音。 */
  async dial() {
    if (!(await this.openMicrophone())) return;
    try {
      const { call, iceServers } = await this.deps.api.callDial();
      if (this.over) return;
      this.callId = call.id;
      this.update({ phase: "calling" });
      this.startPing();
      this.iceServers = iceServers;
      // 对方在请求返回之前就接听了。
      if (this.acceptedEarly) this.connect();
    } catch (error) {
      this.fail(errorMessage(error));
    }
  }

  private iceServers: RTCIceServer[] | null = null;
  private acceptedEarly = false;

  async accept() {
    if (this.snapshot.phase !== "ringing") return;
    this.update({ phase: "connecting" });
    if (!(await this.openMicrophone())) return;
    try {
      const { iceServers } = await this.deps.api.callAccept();
      if (this.over) return;
      this.iceServers = iceServers;
      this.startPing();
      this.connect();
    } catch (error) {
      this.fail(errorMessage(error));
    }
  }

  toggleMute() {
    const muted = !this.snapshot.muted;
    this.stream?.getAudioTracks().forEach(track => {
      track.enabled = !muted;
    });
    this.update({ muted });
  }

  /** 挂断、拒绝或取消。 */
  async hangUp() {
    if (this.over) return;
    const { connectedAt, phase } = this.snapshot;
    this.finish(
      connectedAt !== null
        ? { result: "completed", durationSeconds: Math.floor((this.now() - connectedAt) / 1000) }
        : { result: this.incoming && phase === "ringing" ? "declined" : "cancelled", durationSeconds: 0 }
    );
    await this.sendHangUp();
  }

  private async sendHangUp() {
    try {
      await this.deps.api.callHangUp();
    } catch (error) {
      console.warn("[call] 挂断失败", error);
    }
  }

  handleEvent(event: ChatCallEvent) {
    if (this.over || (this.callId && event.callId !== this.callId)) return;
    if (event.type === "call_ended") {
      // 呼叫请求还没返回时不知道编号，可能是上一通的事件。
      if (this.callId) this.finish({ result: event.result, durationSeconds: event.durationSeconds });
    } else if (event.type === "call_accepted") {
      if (this.incoming) return;
      if (this.iceServers) this.connect();
      else this.acceptedEarly = true;
    } else if (this.peer) this.enqueue(event);
    else this.queued.push(event);
  }

  private now() {
    return this.deps.now?.() ?? Date.now();
  }

  private startPing() {
    this.after("ping", PING_MS, async () => {
      try {
        if (!(await this.deps.api.callPing()) && !this.over) {
          this.finish({ result: "completed", durationSeconds: this.elapsed() });
          return;
        }
      } catch (error) {
        console.warn("[call] 心跳失败", error);
      }
      if (!this.over) this.startPing();
    });
  }

  private elapsed() {
    const { connectedAt } = this.snapshot;
    return connectedAt === null ? 0 : Math.floor((this.now() - connectedAt) / 1000);
  }

  private connect() {
    if (this.peer || this.over || !this.stream) return;
    this.update({ phase: "connecting" });
    const peer = this.deps.createPeer({ iceServers: this.iceServers ?? [] });
    this.peer = peer;
    peer.ontrack = ({ streams, track }) => this.onRemoteStream(streams[0] ?? new MediaStream([track]));
    peer.onicecandidate = ({ candidate }) => {
      if (!candidate) return;
      this.localCandidates.push(candidate.toJSON());
      if (!this.timers.has("candidates")) this.after("candidates", CANDIDATE_BATCH_MS, () => this.flushCandidates());
    };
    peer.onconnectionstatechange = () => this.connectionChanged(peer.connectionState);
    this.stream.getTracks().forEach(track => peer.addTrack(track, this.stream!));
    this.after("give-up", GIVE_UP_MS, () => this.giveUp());
    // 只由呼叫方发起协商，双方不会同时发出 offer。
    if (!this.incoming) this.run(() => this.offer());
    this.queued.splice(0).forEach(signal => this.enqueue(signal));
  }

  private flushCandidates() {
    this.cancel("candidates");
    const list = this.localCandidates.splice(0);
    if (list.length && !this.over) this.send("candidates", list);
  }

  private send(kind: string, data: unknown) {
    return this.deps.api.callSignal(kind, JSON.stringify(data)).catch(error => {
      // 个别候选丢失不影响；描述丢失时由断线重试重新协商。
      console.warn(`[call] 发送 ${kind} 失败`, error);
    });
  }

  /** 信令按到达顺序逐个处理。 */
  private run(task: () => Promise<void>) {
    this.work = this.work.then(async () => {
      if (this.over) return;
      try {
        await task();
      } catch (error) {
        console.warn("[call] 处理信令失败", error);
      }
    });
  }

  private async offer(iceRestart = false) {
    const peer = this.peer!;
    await peer.setLocalDescription(await peer.createOffer({ iceRestart }));
    await this.send("offer", peer.localDescription);
  }

  private enqueue({ kind, data }: { kind: string; data: string }) {
    this.run(async () => {
      const peer = this.peer!;
      if (kind === "candidates") {
        const list = JSON.parse(data) as RTCIceCandidateInit[];
        if (peer.remoteDescription) await this.addCandidates(list);
        else this.remoteCandidates.push(...list);
        return;
      }
      if (kind !== "offer" && kind !== "answer") return;
      await peer.setRemoteDescription(JSON.parse(data) as RTCSessionDescriptionInit);
      await this.addCandidates(this.remoteCandidates.splice(0));
      if (kind === "offer") {
        await peer.setLocalDescription(await peer.createAnswer());
        await this.send("answer", peer.localDescription);
      }
    });
  }

  private async addCandidates(list: RTCIceCandidateInit[]) {
    for (const candidate of list) {
      await this.peer!.addIceCandidate(candidate).catch(error => console.warn("[call] 忽略无效的候选地址", error));
    }
  }

  private connectionChanged(state: RTCPeerConnectionState) {
    if (this.over) return;
    if (state === "connected") {
      this.cancel("give-up");
      this.cancel("restart");
      this.update({ phase: "active", connectedAt: this.snapshot.connectedAt ?? this.now() });
    } else if (state === "disconnected" || state === "failed") {
      if (this.snapshot.connectedAt !== null) this.update({ phase: "reconnecting" });
      if (!this.timers.has("give-up")) this.after("give-up", GIVE_UP_MS, () => this.giveUp());
      if (!this.incoming) this.scheduleRestart(state === "failed" ? 0 : RESTART_DELAY_MS);
    }
  }

  private scheduleRestart(delay: number) {
    this.after("restart", delay, () => {
      this.run(() => this.offer(true));
      // 对方可能还没恢复联网，隔一会儿再试。
      this.scheduleRestart(RESTART_DELAY_MS * 2);
    });
  }

  private giveUp() {
    if (this.over) return;
    const connected = this.snapshot.connectedAt !== null;
    const durationSeconds = this.elapsed();
    this.finish(
      connected ? { result: "completed", durationSeconds } : null,
      connected ? "连接中断" : "无法建立语音连接，请检查网络"
    );
    void this.sendHangUp();
  }

  private fail(error: string) {
    if (this.over) return;
    this.finish(null, error);
    void this.sendHangUp();
  }

  private finish(result: ChatCallRecord | null, error = "") {
    this.timers.forEach(timer => clearTimeout(timer));
    this.timers.clear();
    if (this.peer) {
      this.peer.onconnectionstatechange = null;
      this.peer.onicecandidate = null;
      this.peer.ontrack = null;
      this.peer.close();
      this.peer = null;
    }
    this.stream?.getTracks().forEach(track => track.stop());
    this.stream = null;
    this.update({ phase: "ended", result, error });
  }
}
