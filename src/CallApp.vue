<template>
  <main class="call" data-tauri-drag-region>
    <span v-if="ringing" class="call-pulse" aria-hidden="true"></span>
    <ChatAvatar class="call-avatar" :name="info.peer.name" :avatar="info.peer.avatar" />
    <h1 class="call-name" :title="info.peer.name">{{ info.peer.name }}</h1>
    <p class="call-status" :class="{ 'is-error': state.error }" role="status">{{ status }}</p>
    <p v-if="state.muted && !ended" class="call-muted">麦克风已关闭</p>

    <div class="call-actions">
      <template v-if="state.phase === 'ringing'">
        <button type="button" class="call-button is-hang-up" aria-label="拒绝" @click="hangUp">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="PHONE_ICON" transform="rotate(135 12 12)" /></svg>
          <span>拒绝</span>
        </button>
        <button type="button" class="call-button is-accept" aria-label="接听" @click="accept">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="PHONE_ICON" /></svg>
          <span>接听</span>
        </button>
      </template>
      <button v-else-if="ended" type="button" class="call-button" aria-label="关闭" @click="close">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
        <span>关闭</span>
      </button>
      <template v-else>
        <button type="button" class="call-button" :class="{ 'is-active': state.muted }" :aria-pressed="state.muted" aria-label="静音" @click="session.toggleMute()">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M12 4a2.8 2.8 0 0 0-2.8 2.800v4.400a2.8 2.8 0 0 0 5.6 0V6.800A2.8 2.8 0 0 0 12 4zM6.5 11a5.5 5.5 0 0 0 11 0M12 16.500V20" />
            <path v-if="state.muted" d="M5 4l14 16" />
          </svg>
          <span>{{ state.muted ? "取消静音" : "静音" }}</span>
        </button>
        <button type="button" class="call-button is-hang-up" :aria-label="state.phase === 'calling' ? '取消' : '挂断'" @click="hangUp">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="PHONE_ICON" transform="rotate(135 12 12)" /></svg>
          <span>{{ state.phase === "calling" ? "取消" : "挂断" }}</span>
        </button>
      </template>
    </div>
    <audio ref="audio" autoplay></audio>
  </main>
</template>

<script setup lang="ts">
// 通话窗口（v3.2.17）：来电与去电共用。连接过程在 callSession.ts，窗口开关由后端 call.rs 管理。
import { computed, onBeforeUnmount, onMounted, ref, shallowRef } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import ChatAvatar from "./components/ChatAvatar.vue";
import { api } from "./api";
import { formatCallDuration } from "./chat";
import { CallSession, type CallSnapshot } from "./callSession";
import { endedText, PHONE_ICON, phaseText } from "./callView";
import { playRingback, playRingtone } from "./notificationSound";
import type { ChatCall, ChatCallEvent } from "./types";
import "./chat.css";

interface CallInfo {
  incoming: boolean;
  peer: { name: string; avatar: string | null };
  call: ChatCall | null;
  ring: boolean;
}

const info = (window as unknown as { __CALL__: CallInfo }).__CALL__;
/** 结束后窗口再停留一会儿，看清结果；出错时多留一会儿。 */
const CLOSE_DELAY_MS = 1_600;
const ERROR_DELAY_MS = 6_000;
const RING_INTERVAL_MS = 3_000;

const audio = ref<HTMLAudioElement | null>(null);
const now = ref(Date.now());
let closing: number | undefined;
let hungUp: Promise<void> = Promise.resolve();

const onChange = (next: CallSnapshot) => {
  const before = state.value.phase;
  state.value = next;
  if (next.phase !== before) {
    ringTone();
    if (next.phase === "ended") closing = window.setTimeout(close, next.error ? ERROR_DELAY_MS : CLOSE_DELAY_MS);
  }
};
const session = new CallSession(
  info.incoming,
  info.call,
  {
    api,
    getMicrophone: () =>
      navigator.mediaDevices.getUserMedia({
        audio: { echoCancellation: true, noiseSuppression: true, autoGainControl: true }
      }),
    createPeer: config => new RTCPeerConnection(config)
  },
  onChange,
  stream => {
    if (!audio.value) return;
    audio.value.srcObject = stream;
    void audio.value.play().catch(error => console.warn("[call] 播放对方声音失败", error));
  }
);
const state = shallowRef<CallSnapshot>(session.state);

const ended = computed(() => state.value.phase === "ended");
const ringing = computed(() => ["ringing", "calling"].includes(state.value.phase));
const status = computed(() => {
  const { phase, connectedAt, result, error } = state.value;
  if (error) return error;
  if (phase === "ended" && result) return endedText(result, !info.incoming);
  if (phase === "active" && connectedAt !== null) return formatCallDuration((now.value - connectedAt) / 1000);
  return phaseText(phase);
});

// 来电铃声与呼叫等待音：进入其他阶段即停。
let ring: number | undefined;
const ringTone = () => {
  window.clearInterval(ring);
  const { phase } = state.value;
  const play = phase === "ringing" && info.ring ? playRingtone : phase === "calling" ? playRingback : null;
  if (!play) return;
  void play();
  ring = window.setInterval(() => void play(), RING_INTERVAL_MS);
};

const accept = () => void session.accept();
const hangUp = () => {
  hungUp = session.hangUp();
};
const close = async () => {
  window.clearTimeout(closing);
  await hungUp;
  await api.callClose().catch(error => console.warn("[call] 关闭窗口失败", error));
};

let unlisten: UnlistenFn | null = null;
const clock = window.setInterval(() => (now.value = Date.now()), 500);
onMounted(async () => {
  try {
    unlisten = await listen<ChatCallEvent>("call-event", event => session.handleEvent(event.payload));
    (await api.callReady()).forEach(event => session.handleEvent(event));
  } catch (error) {
    console.error("[call] 监听通话事件失败", error);
  }
  ringTone();
  if (!info.incoming) void session.dial();
});
onBeforeUnmount(() => {
  unlisten?.();
  window.clearInterval(clock);
  window.clearInterval(ring);
  window.clearTimeout(closing);
});
</script>

<style scoped>
.call {
  position: fixed;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  padding: 52px 24px 28px;
  box-sizing: border-box;
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-base);
  font-family: var(--font-sans);
  user-select: none;
  overflow: hidden;
}

.call > :not(.call-actions) {
  pointer-events: none;
}

.call-avatar.chat-avatar {
  position: relative;
  width: 96px;
  height: 96px;
  border-radius: 50%;
  font-size: 38px;
}

.call-pulse {
  position: absolute;
  top: 52px;
  width: 96px;
  height: 96px;
  border-radius: 50%;
  background: var(--primary-soft);
  animation: call-pulse 1.8s ease-out infinite;
}

@keyframes call-pulse {
  to {
    transform: scale(1.7);
    opacity: 0;
  }
}

.call-name {
  max-width: 100%;
  margin: 22px 0 6px;
  overflow: hidden;
  color: var(--text-title);
  font-size: var(--font-heading);
  font-weight: 600;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.call-status {
  margin: 0;
  color: var(--text-muted);
  font-size: var(--font-body);
  font-variant-numeric: tabular-nums;
  line-height: 1.6;
  text-align: center;
}

.call-status.is-error {
  color: var(--danger-text);
}

.call-muted {
  margin: 6px 0 0;
  color: var(--warning-text);
  font-size: var(--font-meta);
}

.call-actions {
  display: flex;
  justify-content: center;
  gap: 48px;
  margin-top: auto;
}

.call-button {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: var(--font-meta);
  cursor: pointer;
}

.call-button svg {
  box-sizing: border-box;
  width: 56px;
  height: 56px;
  padding: 15px;
  border-radius: 50%;
  background: var(--bg-hover);
  fill: none;
  stroke: var(--text-title);
  stroke-width: 1.7;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.call-button:hover svg {
  filter: brightness(1.08);
}

.call-button:focus-visible {
  outline: none;
}

.call-button:focus-visible svg {
  outline: 2px solid var(--primary);
  outline-offset: 3px;
}

.call-button.is-active svg {
  background: var(--primary-soft);
  stroke: var(--primary-text);
}

.call-button.is-hang-up svg {
  background: var(--call-hang-up);
  stroke: var(--app-icon-fg);
}

.call-button.is-accept svg {
  background: var(--call-accept);
  stroke: var(--app-icon-fg);
}

@media (prefers-reduced-motion: reduce) {
  .call-pulse {
    animation: none;
  }
}
</style>
