import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { CallSession, type CallApi } from "./callSession";
import type { ChatCall, ChatCallSession } from "./types";

const call: ChatCall = {
  id: "k1", conversationId: "c1", callerId: "a", callerName: "甲", calleeId: "b", calleeName: "乙", state: "ringing", ringSeconds: 45
};

class FakePeer {
  connectionState: RTCPeerConnectionState = "new";
  remoteDescription: RTCSessionDescriptionInit | null = null;
  localDescription: RTCSessionDescriptionInit | null = null;
  candidates: RTCIceCandidateInit[] = [];
  offers: (RTCOfferOptions | undefined)[] = [];
  closed = false;
  onconnectionstatechange: (() => void) | null = null;
  onicecandidate: ((event: { candidate: { toJSON: () => RTCIceCandidateInit } | null }) => void) | null = null;
  ontrack: unknown = null;
  addTrack() {}
  async createOffer(options?: RTCOfferOptions) {
    this.offers.push(options);
    return { type: "offer" as const, sdp: "o" };
  }
  async createAnswer() {
    return { type: "answer" as const, sdp: "a" };
  }
  async setLocalDescription(value: RTCSessionDescriptionInit) {
    this.localDescription = value;
  }
  async setRemoteDescription(value: RTCSessionDescriptionInit) {
    this.remoteDescription = value;
  }
  async addIceCandidate(value: RTCIceCandidateInit) {
    if (!this.remoteDescription) throw new Error("还没有远端描述");
    this.candidates.push(value);
  }
  close() {
    this.closed = true;
  }
  become(state: RTCPeerConnectionState) {
    this.connectionState = state;
    this.onconnectionstatechange?.();
  }
}

const setup = (incoming: boolean, overrides: Partial<CallApi> = {}, microphone?: () => Promise<MediaStream>) => {
  const sent: [string, unknown][] = [];
  const opened: ChatCallSession = { call, iceServers: [{ urls: ["turn:x"] }] };
  const api = {
    callDial: vi.fn(async () => opened),
    callAccept: vi.fn(async () => opened),
    callSignal: vi.fn(async (kind: string, data: string) => void sent.push([kind, JSON.parse(data)])),
    callPing: vi.fn(async () => true),
    callHangUp: vi.fn(async () => {}),
    ...overrides
  };
  const track = { enabled: true, stop: vi.fn() };
  const stream = { getTracks: () => [track], getAudioTracks: () => [track] } as unknown as MediaStream;
  const peers: FakePeer[] = [];
  const phases: string[] = [];
  const session = new CallSession(
    incoming,
    incoming ? call : null,
    {
      api,
      getMicrophone: microphone ?? (async () => stream),
      createPeer: () => {
        const peer = new FakePeer();
        peers.push(peer);
        return peer as unknown as RTCPeerConnection;
      }
    },
    next => {
      if (phases[phases.length - 1] !== next.phase) phases.push(next.phase);
    },
    () => {}
  );
  return { session, api, sent, peers, phases, track };
};

const settle = () => vi.advanceTimersByTimeAsync(0);

describe("语音通话", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("呼叫方：接听后发出 offer，收到 answer 并接通，开始计时", async () => {
    const { session, sent, peers, phases, api } = setup(false);
    await session.dial();
    expect(peers).toHaveLength(0);
    session.handleEvent({ type: "call_accepted", callId: "k1" });
    await settle();
    expect(sent).toEqual([["offer", { type: "offer", sdp: "o" }]]);
    // 候选地址攒一批发；对方的候选先到时等 answer 之后再用。
    for (const candidate of ["1", "2"]) peers[0].onicecandidate!({ candidate: { toJSON: () => ({ candidate }) } });
    session.handleEvent({ type: "call_signal", callId: "k1", kind: "candidates", data: '[{"candidate":"r"}]' });
    await vi.advanceTimersByTimeAsync(200);
    expect(sent[1]).toEqual(["candidates", [{ candidate: "1" }, { candidate: "2" }]]);
    expect(peers[0].candidates).toEqual([]);
    session.handleEvent({ type: "call_signal", callId: "k1", kind: "answer", data: '{"type":"answer","sdp":"a"}' });
    await settle();
    expect(peers[0].candidates).toEqual([{ candidate: "r" }]);
    peers[0].become("connected");
    expect(phases).toEqual(["calling", "connecting", "active"]);
    await vi.advanceTimersByTimeAsync(65_000);
    expect(api.callPing).toHaveBeenCalledTimes(4);
    await session.hangUp();
    expect(session.state.result).toEqual({ result: "completed", durationSeconds: 65 });
    expect(api.callHangUp).toHaveBeenCalledTimes(1);
    expect(peers[0].closed).toBe(true);
  });

  it("被叫方：offer 先于接听结果到达时也能应答", async () => {
    let answered!: (value: ChatCallSession) => void;
    const { session, sent, peers } = setup(true, {
      callAccept: () => new Promise(resolve => { answered = resolve; })
    });
    void session.accept();
    await settle();
    session.handleEvent({ type: "call_signal", callId: "k1", kind: "offer", data: '{"type":"offer","sdp":"o"}' });
    session.handleEvent({ type: "call_signal", callId: "别的", kind: "offer", data: "坏数据" });
    answered({ call, iceServers: [] });
    await settle();
    expect(peers[0].remoteDescription?.type).toBe("offer");
    expect(sent).toEqual([["answer", { type: "answer", sdp: "a" }]]);
  });

  it("断线后由呼叫方重新协商，一直恢复不了时结束", async () => {
    const { session, peers, api } = setup(false);
    await session.dial();
    session.handleEvent({ type: "call_accepted", callId: "k1" });
    await settle();
    peers[0].become("connected");
    peers[0].become("disconnected");
    expect(session.state.phase).toBe("reconnecting");
    await vi.advanceTimersByTimeAsync(3_100);
    expect(peers[0].offers).toEqual([{ iceRestart: false }, { iceRestart: true }]);
    peers[0].become("connected");
    expect(session.state.phase).toBe("active");
    peers[0].become("failed");
    await vi.advanceTimersByTimeAsync(30_000);
    expect(session.state).toMatchObject({ phase: "ended", error: "连接中断", result: { result: "completed" } });
    expect(api.callHangUp).toHaveBeenCalledTimes(1);
  });

  it("拒绝来电、对方取消、服务端已结束", async () => {
    const declined = setup(true);
    await declined.session.hangUp();
    expect(declined.session.state.result?.result).toBe("declined");
    await declined.session.accept();
    expect(declined.api.callAccept).not.toHaveBeenCalled();

    const cancelled = setup(true);
    cancelled.session.handleEvent({ type: "call_ended", callId: "k1", result: "cancelled", durationSeconds: 0 });
    expect(cancelled.session.state).toMatchObject({ phase: "ended", result: { result: "cancelled" } });
    expect(cancelled.api.callHangUp).not.toHaveBeenCalled();

    const gone = setup(false, { callPing: async () => false });
    await gone.session.dial();
    await vi.advanceTimersByTimeAsync(15_000);
    expect(gone.session.state.phase).toBe("ended");
  });

  it("没有麦克风或呼叫失败时给出原因；静音只关本机声音", async () => {
    const blocked = setup(false, {}, async () => {
      throw Object.assign(new Error("x"), { name: "NotFoundError" });
    });
    await blocked.session.dial();
    expect(blocked.session.state.error).toBe("没有找到麦克风");
    expect(blocked.api.callDial).not.toHaveBeenCalled();

    const busy = setup(false, { callDial: async () => { throw "对方正在通话中"; } });
    await busy.session.dial();
    expect(busy.session.state.error).toContain("对方正在通话中");
    expect(busy.track.stop).toHaveBeenCalled();

    const muted = setup(false);
    await muted.session.dial();
    muted.session.toggleMute();
    expect(muted.track.enabled).toBe(false);
    expect(muted.session.state.muted).toBe(true);
  });
});
