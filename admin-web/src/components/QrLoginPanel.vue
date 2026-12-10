<template>
  <div class="qr-login">
    <button
      type="button"
      class="qr-frame"
      :class="{ 'is-dim': view.overlay !== 'none' || !session }"
      :disabled="!canRefresh"
      :title="canRefresh ? '重新获取二维码' : ''"
      @click="start"
    >
      <QrCode v-if="session" :value="session.qrContent" label="扫码登录二维码" />
      <span v-else class="qr-placeholder">{{ errorMsg ? "获取失败" : "正在获取二维码…" }}</span>
      <span v-if="session && view.overlay === 'scanned'" class="qr-mask is-scanned">
        <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
          <polyline points="20 6 9 17 4 12" />
        </svg>
        <span>已扫码</span>
      </span>
      <span v-else-if="canRefresh" class="qr-mask is-refresh">
        <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">
          <path d="M21 12a9 9 0 1 1-2.64-6.36" />
          <polyline points="21 3 21 9 15 9" />
        </svg>
        <span>点击刷新</span>
      </span>
    </button>
    <div class="qr-text" aria-live="polite">
      <strong class="qr-title">{{ errorMsg ? "扫码登录失败" : view.title }}</strong>
      <span class="qr-detail">{{ errorMsg || view.detail }}</span>
      <span v-if="countdown !== null && !errorMsg" class="qr-countdown">
        {{ countdown > 0 ? `${countdown} 秒后过期` : "即将过期" }}
      </span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import QrCode from "./QrCode.vue";
import { errorMessage } from "../api/client";
import { authApi } from "../api/endpoints";
import type { AuthTokenResponse, QrLoginCreateResponse, QrLoginStatus } from "../types";
import { consoleDeviceId, consoleDeviceName } from "../utils/device";
import { isFinalQrStatus, qrClockSkew, qrSecondsLeft, qrStatusView } from "../utils/qrLogin";

const emit = defineEmits<{ authorized: [response: AuthTokenResponse] }>();
/** 登录收尾失败（如没有后台权限）时由父组件调用，显示错误并允许刷新。 */
defineExpose({ fail: (message: string) => fail(message) });

const session = ref<QrLoginCreateResponse | null>(null);
const status = ref<QrLoginStatus>("pending");
const scannerName = ref<string | null>(null);
const expiresAt = ref<string | null>(null);
/** 服务端与本机的时钟差，倒计时按本机时间计算。 */
const skew = ref(0);
const errorMsg = ref("");
const busy = ref(false);
const now = ref(Date.now());
let clock: ReturnType<typeof setInterval> | undefined;
let run = 0;

const view = computed(() => qrStatusView(status.value, scannerName.value));
const canRefresh = computed(
  () => !busy.value && (Boolean(errorMsg.value) || (Boolean(session.value) && view.value.overlay === "refresh"))
);
const countdown = computed(() =>
  session.value && !isFinalQrStatus(status.value) ? qrSecondsLeft(expiresAt.value, now.value, skew.value) : null
);

function fail(message: string) {
  run += 1;
  errorMsg.value = message;
  status.value = "expired";
}

function cancelCurrent() {
  const current = session.value;
  if (current && !isFinalQrStatus(status.value)) {
    void authApi.qrCancel(current.sessionId, current.pollToken).catch(() => undefined);
  }
}

async function start() {
  cancelCurrent();
  const mine = ++run;
  busy.value = true;
  errorMsg.value = "";
  session.value = null;
  status.value = "pending";
  scannerName.value = null;
  try {
    const created = await authApi.qrCreate(consoleDeviceId(), consoleDeviceName(navigator.userAgent));
    if (mine !== run) {
      void authApi.qrCancel(created.sessionId, created.pollToken).catch(() => undefined);
      return;
    }
    session.value = created;
    expiresAt.value = created.expiresAt;
    skew.value = qrClockSkew(created.expiresAt, created.expiresInSeconds, Date.now());
  } catch (error) {
    if (mine === run) errorMsg.value = errorMessage(error);
    return;
  } finally {
    if (mine === run) busy.value = false;
  }
  await pollLoop(mine);
}

async function pollLoop(mine: number) {
  while (mine === run && session.value && !isFinalQrStatus(status.value)) {
    const current = session.value;
    try {
      const result = await authApi.qrPoll(current.sessionId, current.pollToken, status.value);
      if (mine !== run) return;
      status.value = result.status;
      scannerName.value = result.scannerName ?? scannerName.value;
      if (result.expiresAt) expiresAt.value = result.expiresAt;
      if (result.auth) {
        emit("authorized", result.auth);
        return;
      }
    } catch (error) {
      if (mine !== run) return;
      fail(errorMessage(error));
      return;
    }
  }
}

onMounted(() => {
  clock = setInterval(() => (now.value = Date.now()), 1000);
  void start();
});

onBeforeUnmount(() => {
  if (clock) clearInterval(clock);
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
  padding: 4px 0;
}

.qr-frame {
  position: relative;
  display: grid;
  place-items: center;
  width: 204px;
  height: 204px;
  padding: 8px;
  border: 1px solid var(--border);
  border-radius: 14px;
  background: var(--qr-bg);
  box-shadow: var(--shadow-soft);
  cursor: default;
}

.qr-frame:not(:disabled) {
  cursor: pointer;
}

.qr-frame :deep(.qr-code) {
  transition: opacity 0.2s ease, filter 0.2s ease;
}

.qr-frame.is-dim :deep(.qr-code) {
  opacity: 0.12;
  filter: blur(1px);
}

.qr-placeholder {
  color: var(--qr-fg);
  font-size: 13px;
  opacity: 0.6;
}

.qr-mask {
  position: absolute;
  inset: 0;
  border-radius: 13px;
  background: color-mix(in srgb, var(--qr-bg) 78%, transparent);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 8px;
  color: var(--qr-fg);
  font-size: 14px;
  font-weight: var(--weight-semibold);
}

.qr-mask svg {
  width: 40px;
  height: 40px;
  padding: 8px;
  border-radius: 50%;
  color: var(--qr-bg);
}

.qr-mask.is-scanned svg {
  background: var(--success);
}

.qr-mask.is-refresh svg {
  background: var(--primary);
}

.qr-text {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 4px;
  text-align: center;
}

.qr-title {
  color: var(--text-title);
  font-size: 15px;
}

.qr-detail {
  color: var(--text-muted);
  font-size: 13px;
}

.qr-countdown {
  color: var(--text-faint);
  font-size: var(--font-meta);
  font-variant-numeric: tabular-nums;
}
</style>
