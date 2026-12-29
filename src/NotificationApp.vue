<template>
  <div class="notification-shell" :class="{ 'light-theme': isLightTheme, 'linux-platform': isLinuxPlatform }">
    <!-- 提醒卡片（v3.2.12 起为紧凑布局）：一行标题、正文、一行计时与操作。 -->
    <div
      v-if="visible && payload"
      class="notification-window"
      :class="{ 'is-nudging': nudging, 'is-missed': Boolean(missedLabel), 'is-advance': Boolean(payload?.advanceOf) }"
      role="alert"
    >
      <div class="notification-header">
        <div class="notification-title">
          <span class="notification-pulse-dot" aria-hidden="true"></span>
          <span class="notification-kind">{{ reminderTitle }}</span>
          <span v-if="payload?.anniversary" class="notification-advance">第 {{ payload.anniversary }} 周年</span>
          <span v-if="payload?.pointIndex && payload?.pointCount" class="notification-advance">
            第 {{ payload.pointIndex }}/{{ payload.pointCount }} 次
          </span>
          <span v-if="payload?.family && !missedLabel" class="notification-advance">{{ payload.family.spaceName }}</span>
          <span v-if="advanceLabel" class="notification-advance">{{ advanceLabel }}</span>
          <span v-else-if="missedLabel" class="notification-missed">{{ missedLabel }}</span>
          <span v-if="queue.length > 1" class="notification-queue-count" :title="`还有 ${queue.length - 1} 条待处理`">
            {{ queuePositionLabel }}
          </span>
        </div>
        <div class="notification-header-actions">
          <button
            v-if="queue.length > 1"
            class="notification-dismiss-all"
            type="button"
            title="关闭队列中的全部提醒"
            @click="handleDismissAll"
          >
            全部知道了
          </button>
          <button class="notification-close" type="button" title="关闭" aria-label="关闭" @click="handleDismiss">
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </div>
      </div>
      <div class="notification-body" :class="{ 'is-compact': snoozePickerOpen || familyDetail }" :title="notificationDescription">{{ notificationDescription }}</div>
      <div v-if="familyDetail && !snoozePickerOpen" class="notification-family" :title="familyDetail">{{ familyDetail }}</div>
      <div v-if="snoozePickerOpen" class="notification-custom-snooze">
        <input
          ref="customSnoozeInput"
          v-model="customSnoozeText"
          class="input"
          placeholder="输入时间：明天下午3点、30分钟后…"
          @keydown.enter.prevent="handleCustomSnooze"
          @keydown.esc.prevent="snoozePickerOpen = false"
        />
        <span class="notification-custom-hint" :class="{ 'is-error': customSnooze.error }">{{ customSnoozeHint }}</span>
      </div>
      <div v-else class="notification-meta">
        <span v-if="actionError" class="notification-custom-hint is-error" role="alert" :title="actionError">{{ actionError }}</span>
        <span v-else class="notification-meta-text">
          <svg class="notification-meta-icon" viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="12" cy="12" r="8" />
            <path d="M12 8v4l2.5 2" />
          </svg>
          已停留 <strong class="notification-meta-value">{{ elapsedLabel }}</strong>
          <template v-if="!persistUntilHandled">
            <span class="notification-meta-sep" aria-hidden="true">·</span>
            剩余 <strong class="notification-meta-value">{{ remainingLabel }}</strong>
          </template>
        </span>
        <span class="notification-chips">
          <!-- 同时有聊天新消息（v3.2.4）：提醒优先，这里给个入口。 -->
          <button
            v-if="chatUnread"
            class="notification-chip notification-chat-chip"
            type="button"
            :title="`有 ${chatUnread} 条聊天新消息，点击查看`"
            @click="openChat(null)"
          >
            新消息 {{ chatUnread > 99 ? "99+" : chatUnread }}
          </button>
          <!-- 循环提醒到点生成了便签待办（v3.2.8）：点击打开那张便签。 -->
          <button
            v-if="payload?.generatedTodo"
            class="notification-chip notification-todo-chip"
            type="button"
            :title="generatedTodoTitle"
            @click="openGeneratedTodo"
          >
            已生成待办
          </button>
        </span>
      </div>
      <div v-if="snoozePickerOpen" class="notification-actions is-snooze">
        <button
          v-for="option in snoozeOptions"
          :key="option.label"
          class="button secondary"
          @click="handleSnooze(option)"
        >
          {{ option.label }}
        </button>
        <button class="button secondary notification-snooze-back" title="返回" aria-label="返回" @click="snoozePickerOpen = false">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 6l-6 6 6 6" /></svg>
        </button>
      </div>
      <div v-else class="notification-actions">
        <button
          v-if="payload?.reminderType === 'TASK' || payload?.family?.kind === 'todo'"
          class="button secondary notification-complete"
          :title="payload?.family ? '标记为已完成，家人的提醒也会消失' : '将该待办标记为已完成'"
          :disabled="completing"
          @click="handleComplete"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5" /></svg>
          完成
        </button>
        <button class="button secondary" @click="handleAcknowledge">知道了</button>
        <!-- 提前提醒（v3.2.0）只需知道即可，到原定时间还会正常提醒。 -->
        <button v-if="!payload?.advanceOf" class="button" title="选择推迟时长" @click="openSnoozePicker">稍后提醒</button>
      </div>
      <div v-if="!snoozePickerOpen && !persistUntilHandled" class="notification-progress" aria-hidden="true">
        <div class="notification-progress-bar" :style="{ width: `${100 - progressPercent}%` }"></div>
      </div>
    </div>

    <!-- 聊天“新消息”卡片（v3.2.4）：没有待处理的提醒时复用这个窗口显示，按会话合并。 -->
    <div
      v-else-if="visible && chatCardVisible && chatDigest"
      class="notification-window is-chat"
      :class="{ 'has-image': largeImage }"
      role="alert"
    >
      <div class="notification-header">
        <div class="notification-title">
          <span class="notification-pulse-dot" aria-hidden="true"></span>
          <span class="notification-kind">{{ chatDigest.totalMessages }} 条新消息</span>
          <span v-if="chatDigest.totalConversations > 1" class="notification-queue-count">
            {{ chatDigest.totalConversations }} 个会话
          </span>
        </div>
        <div class="notification-header-actions">
          <button class="notification-close" type="button" title="忽略" aria-label="忽略" @click="dismissChat">
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <path d="M6 6l12 12M18 6L6 18" />
            </svg>
          </button>
        </div>
      </div>
      <div class="chat-alert-list">
        <button
          v-for="item in chatDigest.items"
          :key="item.conversationId"
          class="chat-alert-item"
          type="button"
          :title="`打开「${item.name}」`"
          @click="openChat(item.conversationId)"
        >
          <strong class="chat-alert-name">{{ item.kind === "channel" ? `# ${item.name}` : item.name }}</strong>
          <span class="chat-alert-preview">{{ item.preview }}</span>
          <img
            v-if="!largeImage && chatImages[item.conversationId]"
            class="chat-alert-thumb"
            :src="chatImages[item.conversationId]"
            alt="图片缩略图"
          />
          <span v-if="item.count > 1" class="chat-alert-count">{{ item.count > 99 ? "99+" : item.count }}</span>
        </button>
        <!-- 只有一个会话且最后一条是图片（v3.2.16）：窗口加高，显示大一些的缩略图。 -->
        <button
          v-if="largeImage"
          class="chat-alert-image"
          type="button"
          :title="`打开「${largeImage.name}」`"
          @click="openChat(largeImage.conversationId)"
        >
          <img v-if="chatImages[largeImage.conversationId]" :src="chatImages[largeImage.conversationId]" alt="图片缩略图" />
          <span v-else>{{ chatImageFailed ? "图片加载失败" : "正在加载图片…" }}</span>
        </button>
      </div>
      <div class="notification-actions">
        <span v-if="moreConversations" class="chat-alert-more">还有 {{ moreConversations }} 个会话有新消息</span>
        <button class="button secondary" type="button" title="收起，2 分钟内不再弹出" @click="dismissChat">忽略</button>
        <button class="button" type="button" @click="openChat(null)">查看</button>
      </div>
    </div>

    <!-- 设置中预览弹窗大小（v3.2.19）：示例内容，几秒后自动收起，点一下立即收起。 -->
    <div v-else-if="previewing" class="notification-window is-preview" role="status" title="点击收起" @click="endPreview">
      <div class="notification-header">
        <div class="notification-title">
          <span class="notification-pulse-dot" aria-hidden="true"></span>
          <span class="notification-kind">任务提醒</span>
        </div>
      </div>
      <div class="notification-body">这是提醒弹窗的大小预览，文字与按钮会一起缩放</div>
      <div class="notification-meta"><span class="notification-meta-text">几秒后自动收起，不写提醒记录</span></div>
      <div class="notification-actions">
        <button class="button secondary" type="button">知道了</button>
        <button class="button" type="button">稍后提醒</button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, TauriEvent } from "@tauri-apps/api/event";
import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow, type Window as TauriWindow } from "@tauri-apps/api/window";
import { api } from "./api";
import { chatFileUrl } from "./chatFileCache";
import { markdownToPreviewText, stripLeadingListMarker } from "./markdown";
import { safeStorage } from "./safeStorage";
import type { ChatDigestView, NotificationPayload } from "./types";
import { nextSoundState, playChime } from "./notificationSound";
import { parseRescheduleTime } from "./nlp";
import { isMac } from "./platform";
import { formatAdvanceLabel, formatTempTime } from "./recurring";

type NotificationThemeMode = "system" | "app" | "light" | "dark";

const AUTO_CLOSE_MS = 15 * 60 * 1000;
// 弹出时间比原定时间晚超过该值，视为“错过的提醒”（如关机期间到点、启动后补发）。
const MISSED_THRESHOLD_MS = 2 * 60 * 1000;
// 待处理的提醒队列，由后端维护；弹窗始终展示队首一条。
const queue = ref<NotificationPayload[]>([]);
const payload = computed<NotificationPayload | null>(() => queue.value[0] ?? null);
const visible = ref(false);
const isLightTheme = ref(false);
const notificationTheme = ref<NotificationThemeMode>("app");
const shownAt = ref<number | null>(null);
// “持续到处理”：弹窗不自动关闭，也不显示倒计时。
const persistUntilHandled = ref(false);
// 自动关闭倒计时的起点：一般与弹出时间相同，弹出后才关掉“持续到处理”时从那一刻算起。
const autoCloseFrom = ref<number | null>(null);
const nowTick = ref(Date.now());
const isLinuxPlatform =
  typeof navigator !== "undefined" && /linux/i.test(navigator.userAgent);
const resolveCurrentWindow = (): TauriWindow | null => {
  try {
    return getCurrentWindow();
  } catch {
    return null;
  }
};
const appWindow = resolveCurrentWindow();
let timer: number | null = null;
let elapsedTicker: number | null = null;
let unlistenTheme: (() => void) | null = null;
let unlistenThemeEvent: (() => void) | null = null;
let unlistenDataUpdated: (() => void) | null = null;
let unlistenSettings: (() => void) | null = null;
let unlistenQueue: (() => void) | null = null;
let unlistenNudge: (() => void) | null = null;
let unlistenChatDigest: (() => void) | null = null;

// 聊天“新消息”摘要（v3.2.4），由后端合并后推送。
const chatDigest = ref<ChatDigestView | null>(null);
const chatUnread = computed(() => (chatDigest.value?.items.length ? chatDigest.value.totalMessages : 0));
const chatCardVisible = computed(() => Boolean(chatDigest.value?.popup && chatDigest.value.items.length));
// 设置中的弹窗大小预览（v3.2.19）：窗口的显示、大小与收起都由后端负责。
const previewing = ref(false);
let unlistenPreview: (() => void) | null = null;
const startPreview = async () => {
  previewing.value = true;
  await loadNotificationSettings();
  await applyThemeByMode();
};
const endPreview = async () => {
  try {
    await api.endNotificationPreview();
  } catch (error) {
    console.error("[notification] 结束预览失败", error);
  }
};

const moreConversations = computed(() =>
  chatDigest.value ? Math.max(0, chatDigest.value.totalConversations - chatDigest.value.items.length) : 0
);
// v3.2.16：最后一条是图片的会话显示缩略图（会话 ID → 对象 URL）。没有缩略图的小图直接用原图。
const chatImages = ref<Record<string, string>>({});
const chatImageFailed = ref(false);
const largeImage = computed(() => {
  const items = chatDigest.value?.items ?? [];
  return items.length === 1 && items[0].image ? items[0] : null;
});
let imageSequence = 0;
const loadChatImages = async (view: ChatDigestView | null) => {
  const sequence = ++imageSequence;
  chatImageFailed.value = false;
  const items = (view?.items ?? []).filter(item => item.image);
  const loaded = await Promise.all(
    items.map(async item => {
      const { conversationId, messageId, image } = item;
      try {
        return [conversationId, await chatFileUrl({ conversationId, messageId }, image!, Boolean(image!.thumbnailSha256))] as const;
      } catch (error) {
        console.warn("[notification] 加载聊天缩略图失败", error);
        return null;
      }
    })
  );
  // 等待期间摘要又变了：以最后一次为准。
  if (sequence !== imageSequence) return;
  chatImages.value = Object.fromEntries(loaded.filter(entry => entry !== null));
  chatImageFailed.value = loaded.some(entry => entry === null);
};
watch(chatDigest, view => void loadChatImages(view));

let nudgeTimer: number | null = null;
let mediaQuery: MediaQueryList | null = null;
let mediaHandler: ((event: MediaQueryListEvent) => void) | null = null;
let themePoll: number | null = null;
let storageHandler: ((event: StorageEvent) => void) | null = null;

const formatDuration = (totalMs: number) => {
  const totalSeconds = Math.max(0, Math.floor(totalMs / 1000));
  const hours = Math.floor(totalSeconds / 3600);
  const minutes = Math.floor((totalSeconds % 3600) / 60);
  const seconds = totalSeconds % 60;

  if (hours > 0) {
    return `${hours}:${minutes.toString().padStart(2, "0")}:${seconds.toString().padStart(2, "0")}`;
  }

  return `${minutes.toString().padStart(2, "0")}:${seconds.toString().padStart(2, "0")}`;
};

const elapsedMs = computed(() => {
  if (!shownAt.value) {
    return 0;
  }
  return Math.max(0, nowTick.value - shownAt.value);
});

const countedMs = computed(() => {
  if (!autoCloseFrom.value) {
    return 0;
  }
  return Math.max(0, nowTick.value - autoCloseFrom.value);
});

const remainingMs = computed(() => Math.max(0, AUTO_CLOSE_MS - countedMs.value));
const elapsedLabel = computed(() => formatDuration(elapsedMs.value));
const remainingLabel = computed(() => formatDuration(remainingMs.value));
const notificationDescription = computed(() => {
  const text = stripLeadingListMarker(markdownToPreviewText(payload.value?.description, ""));
  return text || "-";
});
const queuePositionLabel = computed(() => `1 / ${queue.value.length}`);
const snoozePickerOpen = ref(false);

type SnoozeOption = { label: string; minutes: number; until?: () => string };

const pad = (value: number) => value.toString().padStart(2, "0");
const formatLocalDateTime = (date: Date) =>
  `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(
    date.getMinutes()
  )}:00`;

// “明早 9:00”：凌晨 6 点前视为当天早上，否则为次日早上。
const nextMorning = () => {
  const target = new Date();
  if (target.getHours() >= 6) {
    target.setDate(target.getDate() + 1);
  }
  target.setHours(9, 0, 0, 0);
  return formatLocalDateTime(target);
};

const formatMinutes = (minutes: number) =>
  minutes % 60 === 0 ? `${minutes / 60} 小时` : `${minutes} 分钟`;

const snoozeOptions = computed<SnoozeOption[]>(() => {
  const preferred = Math.max(1, payload.value?.snoozeMinutes ?? 5);
  const minutes = [...new Set([preferred, 15, 60])].sort((a, b) => a - b);
  return [
    ...minutes.map(value => ({ label: formatMinutes(value), minutes: value })),
    { label: "明早 9:00", minutes: preferred, until: nextMorning }
  ];
});
const reminderTitle = computed(() =>
  payload.value?.family
    ? payload.value.family.kind === "todo" ? "家庭待办" : "家庭日程"
    : payload.value?.advanceOf ? "提前提醒" : payload.value?.reminderType === "RECURRING" ? "循环提醒" : "任务提醒"
);
const advanceLabel = computed(() =>
  payload.value?.advanceOf ? formatAdvanceLabel(payload.value.advanceOf, new Date(nowTick.value)) : ""
);

const parseLocalDateTime = (value?: string | null): Date | null => {
  if (!value) {
    return null;
  }
  // 后端时间为不带时区的本地时间（YYYY-MM-DDTHH:mm[:ss]），按本地时间解析。
  const parsed = new Date(value);
  return Number.isNaN(parsed.getTime()) ? null : parsed;
};

const formatScheduledTime = (date: Date) => {
  const now = new Date();
  const time = `${date.getHours().toString().padStart(2, "0")}:${date
    .getMinutes()
    .toString()
    .padStart(2, "0")}`;
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  return sameDay ? time : `${date.getMonth() + 1}月${date.getDate()}日 ${time}`;
};

const missedLabel = computed(() => {
  const scheduled = parseLocalDateTime(payload.value?.scheduledTime);
  if (!scheduled || !shownAt.value) {
    return "";
  }
  if (shownAt.value - scheduled.getTime() < MISSED_THRESHOLD_MS) {
    return "";
  }
  return `原定 ${formatScheduledTime(scheduled)}`;
});

// 家庭日历的提醒（v3.2.27）：正文下面一行写时间与地点；错过的提醒占了标题里的位置，家庭名也写在这里。
const familyDetail = computed(() => {
  const family = payload.value?.family;
  if (!family) return "";
  const allDay = !family.startsAt.includes("T");
  const start = parseLocalDateTime(allDay ? `${family.startsAt}T00:00` : family.startsAt);
  const today = new Date(nowTick.value).toDateString() === start?.toDateString();
  const day = !start ? "" : today ? "今天" : `${start.getMonth() + 1}月${start.getDate()}日`;
  const when = allDay ? day : `${day} ${family.startsAt.slice(11, 16)}`;
  return [when, family.location, missedLabel.value ? family.spaceName : ""].filter(Boolean).join(" · ");
});

const progressPercent = computed(() => Math.min(100, (countedMs.value / AUTO_CLOSE_MS) * 100));

const stopAutoClose = () => {
  if (timer !== null) {
    clearTimeout(timer);
    timer = null;
  }
};

const stopElapsedTicker = () => {
  if (elapsedTicker !== null) {
    clearInterval(elapsedTicker);
    elapsedTicker = null;
  }
};

const startElapsedTicker = () => {
  stopElapsedTicker();
  nowTick.value = Date.now();
  elapsedTicker = window.setInterval(() => {
    nowTick.value = Date.now();
  }, 1000);
};

const startAutoClose = () => {
  stopAutoClose();
  if (persistUntilHandled.value) {
    autoCloseFrom.value = null;
    return;
  }
  autoCloseFrom.value = Date.now();
  nowTick.value = autoCloseFrom.value;
  timer = window.setTimeout(() => {
    void handleDismiss();
  }, AUTO_CLOSE_MS);
};

const setThemeClass = (useLight: boolean) => {
  isLightTheme.value = useLight;
  document.documentElement.classList.toggle("light-theme", useLight);
  document.body.classList.toggle("light-theme", useLight);
};

const applyTheme = (theme?: string | null) => {
  if (!theme) {
    return;
  }
  setThemeClass(theme === "light");
};

const readSystemTheme = async () => {
  if (!appWindow) {
    if (mediaQuery) {
      setThemeClass(mediaQuery.matches);
    }
    return;
  }
  try {
    const theme = await appWindow.theme();
    if (theme) {
      applyTheme(theme);
      return;
    }
  } catch {
    // 忽略主题读取失败
  }
  if (mediaQuery) {
    setThemeClass(mediaQuery.matches);
  }
};

const syncThemeFromBackend = async () => {
  try {
    const theme = await invoke<string>("get_current_theme");
    applyTheme(theme);
  } catch {
    // 忽略主题同步失败
  }
};

const loadNotificationSettings = async () => {
  try {
    const settings = await api.getSettings();
    notificationTheme.value = settings.notificationTheme ?? "app";
    persistUntilHandled.value = settings.attentionUntilHandled === true;
  } catch {
    // 忽略设置读取失败
  }
};

const applyAppTheme = () => {
  const stored = safeStorage.getItem("appTheme");
  if (stored === "light") {
    setThemeClass(true);
    return true;
  }
  if (stored === "dark") {
    setThemeClass(false);
    return true;
  }
  return false;
};

const applyThemeByMode = async () => {
  if (notificationTheme.value === "light") {
    stopThemePolling();
    setThemeClass(true);
    return;
  }
  if (notificationTheme.value === "dark") {
    stopThemePolling();
    setThemeClass(false);
    return;
  }
  if (notificationTheme.value === "app") {
    stopThemePolling();
    if (!applyAppTheme()) {
      await syncThemeFromBackend();
      await readSystemTheme();
    }
    return;
  }
  await syncThemeFromBackend();
  await readSystemTheme();
  if (visible.value) {
    startThemePolling();
  }
};

const setupThemeListeners = async () => {
  mediaQuery = window.matchMedia?.("(prefers-color-scheme: light)") ?? null;
  if (mediaQuery) {
    mediaHandler = event => {
      if (notificationTheme.value === "system") {
        setThemeClass(event.matches);
      }
    };
    if (typeof mediaQuery.addEventListener === "function") {
      mediaQuery.addEventListener("change", mediaHandler);
    } else {
      mediaQuery.addListener?.(mediaHandler);
    }
  }

  if (appWindow) {
    try {
      unlistenTheme = await appWindow.onThemeChanged(({ payload: theme }) => {
        if (notificationTheme.value === "system") {
          applyTheme(theme);
        }
      });
    } catch {
      // 忽略主题监听失败
    }
  }

  try {
    unlistenThemeEvent = await listen<string>(TauriEvent.WINDOW_THEME_CHANGED, event => {
      if (notificationTheme.value === "system") {
        applyTheme(event.payload);
      }
    });
  } catch {
    // 忽略事件监听失败
  }
};

const startThemePolling = () => {
  if (themePoll !== null || notificationTheme.value !== "system") {
    return;
  }
  themePoll = window.setInterval(() => {
    void syncThemeFromBackend();
  }, 2000);
};

const stopThemePolling = () => {
  if (themePoll !== null) {
    clearInterval(themePoll);
    themePoll = null;
  }
};

// 每次展示或隐藏都换一个序号：`show` 等待设置与主题期间队列又变化时，让旧的那次作废，
// 避免把已清空的弹窗重新显示出来，或用过期的一次覆盖当前计时。
let showSequence = 0;

const show = async () => {
  const sequence = ++showSequence;
  shownAt.value = Date.now();
  nowTick.value = shownAt.value;
  visible.value = true;
  stopAutoClose();
  await loadNotificationSettings();
  await applyThemeByMode();
  if (sequence !== showSequence) {
    return;
  }
  if (appWindow && !isMac) {
    await appWindow.show();
  }
  if (sequence !== showSequence) {
    return;
  }
  startElapsedTicker();
  startAutoClose();
};

const hide = async () => {
  showSequence += 1;
  visible.value = false;
  shownAt.value = null;
  autoCloseFrom.value = null;
  stopAutoClose();
  stopElapsedTicker();
  stopThemePolling();
  if (appWindow && !previewing.value) {
    await appWindow.hide();
  }
};

// 应用后端下发的最新队列：队列为空则隐藏；队首变化时重新计时并展示新的一条。
let soundSeen: ReadonlySet<string> = new Set();

const applyQueue = async (items: NotificationPayload[] | null | undefined) => {
  const previousHead = payload.value?.recordId ?? null;
  queue.value = Array.isArray(items) ? items : [];
  const sound = nextSoundState(soundSeen, queue.value);
  soundSeen = sound.seen;
  if (sound.play) {
    void playChime();
  }
  if (!payload.value) {
    // 提醒都处理完了，但还有聊天新消息卡片：换成卡片，不隐藏窗口。
    if (chatCardVisible.value) {
      await showChat();
    } else {
      await hide();
    }
    return;
  }
  if (!visible.value || payload.value.recordId !== previousHead) {
    snoozePickerOpen.value = false;
    await show();
  }
};

// 显示聊天“新消息”卡片：不自动关闭、不计时、不抢焦点。
const showChat = async () => {
  const sequence = ++showSequence;
  stopAutoClose();
  stopElapsedTicker();
  shownAt.value = null;
  autoCloseFrom.value = null;
  const wasVisible = visible.value;
  visible.value = true;
  if (wasVisible) return;
  await loadNotificationSettings();
  await applyThemeByMode();
  if (sequence !== showSequence) return;
  if (appWindow && !isMac) {
    await appWindow.show();
  }
};

const applyChatDigest = async (view: ChatDigestView | null | undefined) => {
  chatDigest.value = view ?? null;
  // 有提醒时提醒优先，头部的“新消息”入口随之更新即可。
  if (payload.value) return;
  if (chatCardVisible.value) {
    await showChat();
  } else if (visible.value) {
    await hide();
  }
};

const openChat = async (conversationId: string | null) => {
  try {
    await api.chatAlertOpen(conversationId);
  } catch (error) {
    console.error("[notification] 打开聊天失败", error);
  }
};

const generatedTodoTitle = computed(() => {
  const todo = payload.value?.generatedTodo;
  return todo ? `已生成便签待办（${formatTempTime(todo.dueAt)} 截止），点击打开便签` : "";
});

const openGeneratedTodo = async () => {
  const todo = payload.value?.generatedTodo;
  if (!todo) return;
  try {
    await api.openStickyNote({ taskId: todo.taskId, focus: true });
  } catch (error) {
    console.error("[notification] 打开便签失败", error);
  }
};

const dismissChat = async () => {
  try {
    await api.chatAlertDismiss();
  } catch (error) {
    console.error("[notification] 忽略聊天新消息失败", error);
  }
};

// 提醒未处理、到了再次提醒的时间：轻摇一下，按提示音设置再响一次。
const nudging = ref(false);
const nudge = (sound: boolean) => {
  if (sound) {
    void playChime();
  }
  nudging.value = false;
  if (nudgeTimer !== null) {
    clearTimeout(nudgeTimer);
  }
  // 先移除再加回，连续两次再次提醒时动画也会重播。
  requestAnimationFrame(() => {
    nudging.value = true;
    nudgeTimer = window.setTimeout(() => {
      nudging.value = false;
      nudgeTimer = null;
    }, 900);
  });
};

const runAction = async (action: () => Promise<NotificationPayload[] | void>) => {
  try {
    const remaining = await action();
    if (Array.isArray(remaining)) {
      await applyQueue(remaining);
      return;
    }
    await applyQueue(await api.getNotificationQueue());
  } catch (error) {
    console.error("[notification] 处理提醒失败", error);
  }
};

const handleDismiss = async () => {
  const current = payload.value;
  if (!current) {
    return;
  }
  await runAction(() =>
    api.acknowledgeNotification({
      recordId: current.recordId,
      action: "DISMISSED"
    })
  );
};

const handleAcknowledge = handleDismiss;

const handleDismissAll = async () => {
  await runAction(async () => {
    await api.acknowledgeAllNotifications();
    return [];
  });
};

const handleSnooze = async (option?: SnoozeOption) => {
  const current = payload.value;
  if (!current) {
    return;
  }
  await runAction(() =>
    api.snoozeNotification({
      recordId: current.recordId,
      reminderId: current.reminderId,
      reminderType: current.reminderType,
      minutes: option?.minutes ?? current.snoozeMinutes,
      until: option?.until ? option.until() : null
    })
  );
};

// 自定义稍后提醒：输入自然语言时间，识别后改到该时间（后端已支持 until）。
const customSnoozeText = ref("");
const customSnoozeInput = ref<HTMLInputElement | null>(null);
const customSnooze = computed(() => parseRescheduleTime(customSnoozeText.value));
const customSnoozeHint = computed(() => {
  if (customSnooze.value.error) return customSnooze.value.error;
  const time = customSnooze.value.time;
  if (time) return `回车改到 ${formatScheduledTime(time)}`;
  return "也可以点下方的常用时长";
});

const openSnoozePicker = async () => {
  customSnoozeText.value = "";
  snoozePickerOpen.value = true;
  await nextTick();
  customSnoozeInput.value?.focus();
};

watch(snoozePickerOpen, open => {
  if (!open) customSnoozeText.value = "";
});

// 弹窗显示期间改了“持续到处理”：立即停掉或重新开始自动关闭。
watch(persistUntilHandled, () => {
  if (visible.value) {
    startAutoClose();
  }
});

const handleCustomSnooze = async () => {
  const time = customSnooze.value.time;
  if (!time) return;
  await handleSnooze({ label: "自定义", minutes: 1, until: () => formatLocalDateTime(time) });
};

// 没有办成时留在弹窗里的说明（v3.2.27）；换了一条提醒就清掉。
const actionError = ref("");
const completing = ref(false);
watch(() => payload.value?.recordId, () => (actionError.value = ""));

const completeFamily = async (recordId: string) => {
  completing.value = true;
  actionError.value = "";
  try {
    await applyQueue(await api.completeFamilyNotification(recordId));
  } catch (error) {
    actionError.value = error instanceof Error ? error.message : String(error);
  } finally {
    completing.value = false;
  }
};

const handleComplete = async () => {
  const current = payload.value;
  if (!current) {
    return;
  }
  if (current.family) {
    await completeFamily(current.recordId);
    return;
  }
  await runAction(() =>
    api.completeNotification({
      recordId: current.recordId,
      reminderId: current.reminderId
    })
  );
};

const reloadNotificationSettings = async () => {
  await loadNotificationSettings();
  await applyThemeByMode();
};

onMounted(async () => {
  await setupThemeListeners();
  await loadNotificationSettings();
  await applyThemeByMode();
  try {
    unlistenPreview = await listen<boolean>("notification-preview", event => {
      if (event.payload) void startPreview();
      else previewing.value = false;
    });
    if (await api.isNotificationPreviewing()) previewing.value = true;
  } catch (error) {
    console.error("[notification] 读取弹窗预览状态失败", error);
  }
  try {
    chatDigest.value = await api.chatAlertSnapshot();
  } catch (error) {
    console.error("[notification] 读取聊天新消息失败", error);
  }
  try {
    await applyQueue(await api.getNotificationQueue());
  } catch (error) {
    console.error("[notification] 读取提醒队列失败", error);
  }
  try {
    unlistenChatDigest = await listen<ChatDigestView>("chat-digest", async event => {
      await applyChatDigest(event.payload);
    });
  } catch (error) {
    console.error("[notification] 监听 chat-digest 失败", error);
  }
  try {
    unlistenQueue = await listen<NotificationPayload[]>("notification-queue", async event => {
      await applyQueue(event.payload);
    });
  } catch (error) {
    console.error("[notification] 监听 notification-queue 失败", error);
  }
  try {
    unlistenNudge = await listen<{ sound?: boolean }>("notification-nudge", event => {
      nudge(event.payload?.sound === true);
    });
  } catch (error) {
    console.error("[notification] 监听 notification-nudge 失败", error);
  }
  try {
    unlistenDataUpdated = await listen("data-updated", reloadNotificationSettings);
  } catch (error) {
    console.error("[notification] 监听 data-updated 失败", error);
  }
  try {
    unlistenSettings = await listen("settings-updated", reloadNotificationSettings);
  } catch (error) {
    console.error("[notification] 监听 settings-updated 失败", error);
  }
  storageHandler = event => {
    if (event.key === "appTheme" && notificationTheme.value === "app") {
      void applyThemeByMode();
    }
  };
  window.addEventListener("storage", storageHandler);
});

onBeforeUnmount(() => {
  if (unlistenTheme) {
    unlistenTheme();
  }
  if (unlistenThemeEvent) {
    unlistenThemeEvent();
  }
  if (unlistenDataUpdated) {
    unlistenDataUpdated();
  }
  if (unlistenQueue) {
    unlistenQueue();
  }
  unlistenNudge?.();
  unlistenChatDigest?.();
  unlistenPreview?.();
  unlistenSettings?.();
  if (nudgeTimer !== null) {
    clearTimeout(nudgeTimer);
  }
  if (mediaQuery && mediaHandler) {
    if (typeof mediaQuery.removeEventListener === "function") {
      mediaQuery.removeEventListener("change", mediaHandler);
    } else {
      mediaQuery.removeListener?.(mediaHandler);
    }
  }
  if (storageHandler) {
    window.removeEventListener("storage", storageHandler);
  }
  stopAutoClose();
  stopElapsedTicker();
  stopThemePolling();
});
</script>
