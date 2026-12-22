<template>
  <div class="qr-login" data-testid="qr-login">
    <button
      type="button"
      class="qr-login-frame"
      :class="{ 'is-dim': view.overlay !== 'none' || !ticket }"
      :disabled="!canRefresh"
      :title="canRefresh ? '重新获取二维码' : ''"
      @click="start"
    >
      <QrCode v-if="ticket" :value="ticket.qrContent" label="扫码登录二维码" />
      <span v-else class="qr-login-placeholder">{{ errorMsg ? "获取失败" : "正在获取二维码…" }}</span>
      <span v-if="ticket && view.overlay === 'scanned'" class="qr-login-mask is-scanned">
        <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
          <polyline points="20 6 9 17 4 12" />
        </svg>
        <span>已扫码</span>
      </span>
      <span v-else-if="canRefresh" class="qr-login-mask is-refresh">
        <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M21 12a9 9 0 1 1-2.64-6.36" />
          <polyline points="21 3 21 9 15 9" />
        </svg>
        <span>点击刷新</span>
      </span>
    </button>

    <div class="qr-login-text" aria-live="polite">
      <strong class="qr-login-title">{{ errorMsg ? "获取二维码失败" : view.title }}</strong>
      <span class="qr-login-detail">{{ errorMsg || view.detail }}</span>
      <span v-if="countdown !== null && !errorMsg" class="qr-login-countdown">
        {{ countdown > 0 ? `${countdown} 秒后过期` : "即将过期" }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import QrCode from "./QrCode.vue";
import { api } from "../api";
import { errorMessage } from "../format";
import { isFinalQrStatus, qrClockSkew, qrSecondsLeft, qrStatusView, type QrLoginStatus } from "../qrLogin";
import type { CloudStatus, QrLoginTicket } from "../types";

const props = defineProps<{ serverUrl: string }>();
const emit = defineEmits<{ "logged-in": [status: CloudStatus] }>();

const ticket = ref<QrLoginTicket | null>(null);
const status = ref<QrLoginStatus>("pending");
const scannerName = ref<string | null>(null);
const expiresAt = ref<string | null>(null);
/** 服务端与本机的时钟差，倒计时按本机时间计算。 */
const skew = ref(0);
const errorMsg = ref("");
const busy = ref(false);
const now = ref(Date.now());
let clock: number | undefined;
/** 每次重新获取都加一，旧的轮询循环看到编号变了就退出。 */
let run = 0;

const view = computed(() => qrStatusView(status.value, scannerName.value));
const canRefresh = computed(() => !busy.value && (Boolean(errorMsg.value) || (Boolean(ticket.value) && view.value.overlay === "refresh")));
const countdown = computed(() =>
  ticket.value && !isFinalQrStatus(status.value) ? qrSecondsLeft(expiresAt.value, now.value, skew.value) : null
);

const cancelCurrent = () => {
  const current = ticket.value;
  if (current && !isFinalQrStatus(status.value)) {
    void api.cloudQrLoginCancel(current.sessionId).catch(() => undefined);
  }
};

const start = async () => {
  cancelCurrent();
  const mine = ++run;
  busy.value = true;
  errorMsg.value = "";
  ticket.value = null;
  status.value = "pending";
  scannerName.value = null;
  try {
    const next = await api.cloudQrLoginStart(props.serverUrl.trim());
    if (mine !== run) {
      void api.cloudQrLoginCancel(next.sessionId).catch(() => undefined);
      return;
    }
    ticket.value = next;
    expiresAt.value = next.expiresAt;
    skew.value = qrClockSkew(next.expiresAt, next.expiresInSeconds, Date.now());
  } catch (error) {
    if (mine === run) errorMsg.value = errorMessage(error);
    return;
  } finally {
    if (mine === run) busy.value = false;
  }
  await pollLoop(mine);
};

const pollLoop = async (mine: number) => {
  while (mine === run && ticket.value && !isFinalQrStatus(status.value)) {
    try {
      const progress = await api.cloudQrLoginPoll(ticket.value.sessionId, status.value);
      if (mine !== run) return;
      status.value = progress.status;
      scannerName.value = progress.scannerName ?? scannerName.value;
      if (progress.expiresAt) expiresAt.value = progress.expiresAt;
      if (progress.cloud) {
        emit("logged-in", progress.cloud);
        return;
      }
    } catch (error) {
      if (mine !== run) return;
      errorMsg.value = errorMessage(error);
      status.value = "expired";
      return;
    }
  }
};

onMounted(() => {
  clock = window.setInterval(() => (now.value = Date.now()), 1000);
  void start();
});

onBeforeUnmount(() => {
  window.clearInterval(clock);
  cancelCurrent();
  run += 1;
});
</script>

<style scoped>
.qr-login {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 14px;
  padding: 6px 0 2px;
}

.qr-login-frame {
  position: relative;
  display: grid;
  place-items: center;
  width: 196px;
  height: 196px;
  padding: 8px;
  border: 1px solid var(--border);
  border-radius: 14px;
  background: var(--qr-bg);
  box-shadow: var(--shadow-soft);
  cursor: default;
}

.qr-login-frame:not(:disabled) {
  cursor: pointer;
}

.qr-login-frame :deep(.qr-code) {
  transition: opacity 0.2s ease, filter 0.2s ease;
}

.qr-login-frame.is-dim :deep(.qr-code) {
  opacity: 0.12;
  filter: blur(1px);
}

.qr-login-placeholder {
  color: var(--qr-fg);
  font-size: var(--font-body);
  opacity: 0.6;
}

.qr-login-mask {
  position: absolute;
  inset: 0;
  border-radius: 13px;
  background: color-mix(in srgb, var(--qr-bg) 78%, transparent);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  border-radius: 14px;
  color: var(--qr-fg);
  font-size: var(--font-lead);
  font-weight: 600;
}

.qr-login-mask svg {
  width: 40px;
  height: 40px;
  padding: 8px;
  border-radius: 50%;
}

.qr-login-mask.is-scanned svg {
  background: var(--success);
  color: var(--qr-bg);
}

.qr-login-mask.is-refresh svg {
  background: var(--primary);
  color: var(--qr-bg);
}

.qr-login-text {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  text-align: center;
}

.qr-login-title {
  color: var(--text-title);
  font-size: var(--font-title);
}

.qr-login-detail {
  color: var(--text-muted);
  font-size: var(--font-body);
}

.qr-login-countdown {
  color: var(--text-faint);
  font-size: var(--font-meta);
  font-variant-numeric: tabular-nums;
}
</style>
