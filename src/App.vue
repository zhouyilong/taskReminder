<template>
  <div class="app" :class="{ 'light-theme': isLightTheme, 'is-linux': isLinuxPlatform }">
    <AppTitlebar
      :app-version="appVersion"
      :is-dev-mode="isDevMode"
      :creating-quick-sticky-note="creatingQuickStickyNote"
      @create-sticky-note="handleCreateStickyNote"
    />

    <div class="main" :style="{ zoom: uiScale, opacity: windowOpacity }">
      <AppSidebar v-model="activeTab" />

      <section class="content">
        <Transition name="fade" mode="out-in">
          <!-- 工作台（v3.2.8）切走再回来保留已打开的子应用及其状态。 -->
          <KeepAlive include="WorkbenchView">
            <component :is="activeView" :key="activeTab" @navigate="activeTab = $event" />
          </KeepAlive>
        </Transition>
      </section>
    </div>

    <SettingsModal :app-version="appVersion" />
    <DataModal />
    <TagProjectManager />
    <SearchPalette @navigate="activeTab = $event" />
    <ModeSwitchModal />
    <AdminUsersModal />
    <AdminReleasesModal />
    <AccountProfileModal />
    <ChatCreateGroupModal />
    <ChatGroupModal />
    <AvatarEditModal />
    <ReviewModal />
    <CloudAuthOverlay />
    <!-- 放在最后：确认框需要叠在设置类弹窗之上。 -->
    <SharedDialogs />
    <UpdateDialogs />
    <ChangelogModal />
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch, type Component } from "vue";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import AppTitlebar from "./components/AppTitlebar.vue";
import AppSidebar from "./components/AppSidebar.vue";
import SharedDialogs from "./components/SharedDialogs.vue";
import SettingsModal from "./components/SettingsModal.vue";
import DataModal from "./components/DataModal.vue";
import TagProjectManager from "./components/TagProjectManager.vue";
import SearchPalette from "./components/SearchPalette.vue";
import CloudAuthOverlay from "./components/CloudAuthOverlay.vue";
import ModeSwitchModal from "./components/ModeSwitchModal.vue";
import AdminUsersModal from "./components/AdminUsersModal.vue";
import AdminReleasesModal from "./components/AdminReleasesModal.vue";
import UpdateDialogs from "./components/UpdateDialogs.vue";
import ChangelogModal from "./components/ChangelogModal.vue";
import { useChangelog } from "./composables/useChangelog";
import type { CloudMergeFinished, UpdaterSnapshot } from "./types";
import AccountProfileModal from "./components/AccountProfileModal.vue";
import ChatCreateGroupModal from "./components/ChatCreateGroupModal.vue";
import ChatGroupModal from "./components/ChatGroupModal.vue";
import AvatarEditModal from "./components/AvatarEditModal.vue";
import ChatView from "./views/ChatView.vue";
import { useChat } from "./composables/useChat";
import "./chat.css";
import TodayView from "./views/TodayView.vue";
import CalendarView from "./views/CalendarView.vue";
import TasksView from "./views/TasksView.vue";
import CompletedView from "./views/CompletedView.vue";
import RecurringView from "./views/RecurringView.vue";
import StickiesView from "./views/StickiesView.vue";
import RecordsView from "./views/RecordsView.vue";
import StatsView from "./views/StatsView.vue";
import TrashView from "./views/TrashView.vue";
import QuadrantView from "./views/QuadrantView.vue";
import FocusView from "./views/FocusView.vue";
import WorkbenchView from "./views/WorkbenchView.vue";
import ReviewModal from "./components/ReviewModal.vue";
import { useFocus } from "./composables/useFocus";
import { useNavigation } from "./composables/useNavigation";
import { useReview } from "./composables/useReview";
import { playChime } from "./notificationSound";
import { api } from "./api";
import { errorMessage, isLinuxPlatform } from "./format";
import { resolveShortcut, VIEW_SHORTCUT_EVENT, type ShortcutAction } from "./keyboard";
import { closeTopModal, hasOpenModal } from "./modalStack";
import { isTabKey, type TabKey } from "./navigation";
import { safeStorage } from "./safeStorage";
import { useAttention } from "./composables/useAttention";
import { openFamilyApp } from "./composables/useFamily";
import { useAppData } from "./composables/useAppData";
import { useCloud } from "./composables/useCloud";
import { useSettings } from "./composables/useSettings";
import { useUiPrefs } from "./composables/useUiPrefs";
import { useUpdater } from "./composables/useUpdater";
import { useSearchPalette } from "./composables/useSearchPalette";
import type { CloudStatus } from "./types";
import type { WorkbenchTarget } from "./workbench/attention";

const VIEWS: Record<TabKey, Component> = {
  today: TodayView,
  calendar: CalendarView,
  tasks: TasksView,
  completed: CompletedView,
  recurring: RecurringView,
  stickies: StickiesView,
  records: RecordsView,
  stats: StatsView,
  trash: TrashView,
  chat: ChatView,
  quadrant: QuadrantView,
  focus: FocusView,
  workbench: WorkbenchView,
};

const storedTab = safeStorage.getItem("activeTab");
const activeTab = ref<TabKey>(isTabKey(storedTab) ? storedTab : "today");
const activeView = computed(() => VIEWS[activeTab.value]);
watch(activeTab, tab => {
  safeStorage.setItem("activeTab", tab);
});

const appVersion = ref("");
const { initChangelog } = useChangelog();
const isDevMode = ref(false);
const creatingQuickStickyNote = ref(false);

const { refreshAll, loadHolidayYears } = useAppData();
const { isLightTheme, uiScale, windowOpacity, emitCurrentUiState } = useUiPrefs();
const { loadSettings, applyQuickAddShortcut, openSettings } = useSettings();
const { cloudStatus, refreshCloudStatus, handleMergeFinished, installAutoReconnect } = useCloud();
const { openSearch } = useSearchPalette();
const { initializeChat } = useChat();
const { initializeFocus } = useFocus();
const { startAttention } = useAttention();
const { maybeShowReview } = useReview();
const { requestedTab } = useNavigation();

// 其他组件请求切换页签（如右键“开始专注”、回顾卡片的“去四象限”）。
watch(requestedTab, tab => {
  if (tab) {
    activeTab.value = tab;
    requestedTab.value = null;
  }
});

// 主窗口重新获得焦点时（例如第二天早上打开）检查是否该弹出回顾。
const handleWindowFocus = () => {
  void maybeShowReview();
};
window.addEventListener("focus", handleWindowFocus);

// 切回本地模式时聊天入口消失，停在聊天页则回到“今天”。状态尚未读到时不处理。
watch(
  () => cloudStatus.value?.mode,
  mode => {
    if (mode === "local" && activeTab.value === "chat") activeTab.value = "today";
  }
);
const { initializeUpdater, applyStatus, checkForUpdates, openUpdateDialog } = useUpdater();

const handleCreateStickyNote = async () => {
  if (creatingQuickStickyNote.value) {
    return;
  }
  creatingQuickStickyNote.value = true;
  try {
    await api.createStickyNote({});
    await refreshAll();
  } catch (error) {
    console.error("[main] 快速新建便签失败", error);
    alert(`新建便签失败：${errorMessage(error)}`);
  } finally {
    creatingQuickStickyNote.value = false;
  }
};

const unlisteners: Array<() => void> = [];

// 各监听互不影响：单个失败只记录日志。
const listenSafely = async <T>(event: string, handler: (payload: T) => void | Promise<void>) => {
  try {
    unlisteners.push(await listen<T>(event, item => handler(item.payload)));
  } catch (error) {
    console.error(`[main] 监听 ${event} 失败`, error);
  }
};

// 主窗口快捷键（见 keyboard.ts）：Esc 先关闭最上层弹窗；其余在有弹窗时不生效。
const focusShortcutTarget = async (kind: "new" | "search") => {
  const selector = `.content [data-shortcut="${kind}"]`;
  // 优先可见的那个（工作台打开子应用时首页的搜索框被隐藏，v3.2.9）。
  const find = () => {
    const all = [...document.querySelectorAll<HTMLInputElement | HTMLButtonElement>(selector)];
    return all.find(element => element.offsetParent !== null) ?? all[0] ?? null;
  };
  let target = find();
  if (!target && activeTab.value !== "tasks") {
    activeTab.value = "tasks";
    for (let attempt = 0; attempt < 20 && !target; attempt += 1) {
      await nextTick();
      await new Promise(resolve => setTimeout(resolve, 25));
      target = find();
    }
  }
  // 循环提醒页的新建是按钮：直接打开弹窗，由弹窗聚焦描述框。
  if (target instanceof HTMLButtonElement) {
    target.click();
    return;
  }
  target?.focus();
  target?.select();
};

const handleShortcut = (event: KeyboardEvent) => {
  const action = resolveShortcut(event);
  if (!action) return;
  if (action.type === "escape") {
    if (closeTopModal()) {
      event.preventDefault();
      return;
    }
  } else if (hasOpenModal()) {
    return;
  }
  switch (action.type) {
    case "tab":
      activeTab.value = action.tab;
      break;
    case "new":
      void focusShortcutTarget(action.type);
      break;
    case "search":
      // 先让当前视图准备（如聊天左栏收起时展开，v3.2.15），下一帧再找搜索框。
      window.dispatchEvent(new CustomEvent<ShortcutAction>(VIEW_SHORTCUT_EVENT, { detail: action }));
      void nextTick().then(() => focusShortcutTarget("search"));
      break;
    case "palette":
      openSearch();
      break;
    case "escape":
    case "delete":
      window.dispatchEvent(new CustomEvent<ShortcutAction>(VIEW_SHORTCUT_EVENT, { detail: action }));
      if (action.type === "escape") return;
      break;
  }
  event.preventDefault();
};

window.addEventListener("keydown", handleShortcut);

onMounted(async () => {
  // 聊天自行随云端账号加载，不排在下面的初始化后面。
  void initializeChat();
  void initializeFocus();
  try {
    const { getVersion } = await import("@tauri-apps/api/app");
    appVersion.value = await getVersion();
    initChangelog(appVersion.value);
    isDevMode.value = await api.isDevMode();
  } catch {
    // 浏览器直接访问 http://127.0.0.1:5173/ 时没有 Tauri API，忽略即可。
  }
  try {
    await refreshAll();
    await loadSettings();
    await refreshCloudStatus();
  } catch (error) {
    console.error("[main] 初始化数据失败", error);
  }
  try {
    await emitCurrentUiState();
  } catch (error) {
    console.error("[main] 初始化广播 UI 状态失败", error);
  }
  try {
    await loadHolidayYears();
  } catch (error) {
    console.error("[main] 读取节假日数据范围失败", error);
  }
  await applyQuickAddShortcut();
  await listenSafely<UpdaterSnapshot>("updater-status", applyStatus);
  await initializeUpdater();
  await listenSafely<CloudStatus>("cloud-status", payload => {
    cloudStatus.value = payload;
  });
  installAutoReconnect();
  await listenSafely<CloudMergeFinished>("cloud-merge-finished", handleMergeFinished);
  await listenSafely("data-updated", async () => {
    await refreshAll();
    await loadSettings();
    await refreshCloudStatus();
  });
  await listenSafely("holidays-updated", () => loadHolidayYears());
  // 全局快捷键“呼出聊天”时主窗口已在最前面（v3.2.14）：正在看聊天就隐藏，否则切到聊天页。
  await listenSafely("chat-shortcut", () => {
    if (cloudStatus.value?.mode !== "cloud") return;
    if (activeTab.value === "chat" && !hasOpenModal()) void getCurrentWindow().hide();
    else activeTab.value = "chat";
  });
  // 便签集合、家庭便签里的“在家庭日历中查看”（v3.2.27）；用独立窗口打开时不必显示主窗口。
  await listenSafely<WorkbenchTarget>("family-open-target", async target => {
    if ((await openFamilyApp(target)) !== "window") await api.showMainWindow();
  });
  await listenSafely("open-settings", () => openSettings());
  await listenSafely("tray-create-sticky-note", () => handleCreateStickyNote());
  await listenSafely("tray-check-update", async () => {
    await openSettings("update");
    await nextTick();
    document.getElementById("software-update-settings")?.focus();
    await checkForUpdates();
  });
  await listenSafely("tray-ready-update", () => openUpdateDialog("install"));
  // 专注计时到点（v3.2.2）：系统通知由后端发出，提示音在这里播放。
  await listenSafely<{ sound?: boolean }>("focus-alert", payload => {
    if (payload?.sound) playChime();
  });
  // 下班时间到点（v3.2.2）：后端已显示主窗口，这里决定弹出哪张回顾。
  await listenSafely("review-due", () => maybeShowReview());
  startAttention();
  await maybeShowReview();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", handleShortcut);
  window.removeEventListener("focus", handleWindowFocus);
  unlisteners.forEach(unlisten => unlisten());
});
</script>
