// 专注计时状态（v3.2.2，模块级单例）：计时在后端进行，这里保存最近一次快照，
// 计时中每秒按收到快照后经过的时间推算显示，并在 `focus-status` 事件到来时更新。
import { computed, ref, shallowRef } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import { liveElapsed, liveRemaining, timerProgress } from "../focus";
import { errorMessage } from "../format";
import type { FocusMode, FocusPrefs, FocusSnapshot } from "../types";

const snapshot = shallowRef<FocusSnapshot | null>(null);
const receivedAt = ref(Date.now());
const clock = ref(Date.now());
let ticker: number | null = null;
let initialized = false;

const applySnapshot = (next: FocusSnapshot) => {
  snapshot.value = next;
  receivedAt.value = Date.now();
  clock.value = receivedAt.value;
  if (next.status === "running" && ticker === null) {
    ticker = window.setInterval(() => (clock.value = Date.now()), 1000);
  } else if (next.status !== "running" && ticker !== null) {
    window.clearInterval(ticker);
    ticker = null;
  }
};

const elapsed = computed(() => liveElapsed(snapshot.value, receivedAt.value, clock.value));
const remaining = computed(() => liveRemaining(snapshot.value, elapsed.value));
const progress = computed(() => timerProgress(snapshot.value, elapsed.value));
const status = computed(() => snapshot.value?.status ?? "idle");
const phase = computed(() => snapshot.value?.state.phase ?? "idle");
const isActive = computed(() => status.value !== "idle");

const run = async (action: () => Promise<FocusSnapshot>) => {
  try {
    applySnapshot(await action());
  } catch (error) {
    alert(errorMessage(error));
  }
};

const initializeFocus = async () => {
  if (initialized) return;
  initialized = true;
  try {
    await listen<FocusSnapshot>("focus-status", event => applySnapshot(event.payload));
    applySnapshot(await api.getFocusState());
  } catch (error) {
    console.error("[focus] 读取计时状态失败", error);
  }
};

export const useFocus = () => ({
  snapshot,
  elapsed,
  remaining,
  progress,
  status,
  phase,
  isActive,
  initializeFocus,
  start: (mode: FocusMode, taskId?: string | null, description = "") =>
    run(() => api.focusStart({ mode, taskId: taskId ?? null, description })),
  pause: () => run(() => api.focusPause()),
  resume: () => run(() => api.focusResume()),
  stop: () => run(() => api.focusStop()),
  skipBreak: () => run(() => api.focusSkipBreak()),
  savePrefs: (prefs: FocusPrefs) => run(() => api.saveFocusPrefs(prefs)),
});
