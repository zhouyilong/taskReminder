// 应用设置草稿与快速添加快捷键（模块级单例）。
import { computed, reactive, ref } from "vue";
import { api } from "../api";
import { errorMessage } from "../format";
import type { AppSettings } from "../types";
import { safeStorage } from "../safeStorage";
import { isSettingsTab, parseSettingsTab, type SettingsTab } from "../settingsTabs";
import { useUiPrefs } from "./useUiPrefs";

const settingsDraft = reactive<AppSettings>({
  autoStartEnabled: false,
  soundEnabled: true,
  snoozeMinutes: 5,
  stickyNoteEnabled: false,
  stickyNoteContent: "",
  stickyNoteWidth: 360,
  stickyNoteHeight: 520,
  stickyNoteX: null,
  stickyNoteY: null,
  stickyNoteOpacity: 1.0,
  windowOpacity: 1.0,
  deviceId: "",
  notificationTheme: "app",
  quickAddEnabled: true,
  quickAddShortcut: "CommandOrControl+Alt+N",
  quietHoursEnabled: false,
  quietHoursStart: "22:00",
  quietHoursEnd: "08:00",
  nativeNotificationEnabled: false,
  stickyToggleShortcut: "",
  mainWindowShortcut: "CommandOrControl+Alt+T",
  chatShortcut: "CommandOrControl+Alt+C",
  screenshotShortcut: "CommandOrControl+Alt+X",
  stickySnapEnabled: true,
  holidayAutoUpdate: true,
  autoUpdateEnabled: true,
  completedRetentionDays: 30,
  autoBackupKeep: 7,
  attentionEffect: "banner",
  attentionUntilHandled: false,
  attentionIntensity: 2,
  attentionColor: "",
  attentionRepeatMinutes: 0,
  attentionRepeatLimit: 0,
  notificationScreen: "cursor",
  notificationScale: 100,
  appMode: "local",
  cloudServerUrl: "",
  cloudUserId: "",
  cloudUsername: "",
  cloudNickname: "",
  cloudUserRole: "",
  cloudMustChangePassword: false,
  lastMergedAccountId: "",
  lastMergedUsername: ""
});
const quickAddShortcutError = ref("");
const settingsOpen = ref(false);
const dataOpen = ref(false);

const loadSettings = async () => {
  const data = await api.getSettings();
  Object.assign(settingsDraft, data);
  useUiPrefs().windowOpacity.value = data.windowOpacity;
  useUiPrefs().stickyNoteOpacity.value = data.stickyNoteOpacity;
};

// 按已保存的设置重新注册快速添加快捷键，并记录失败原因（如被其他程序占用）。
const applyQuickAddShortcut = async () => {
  try {
    await api.applyQuickAddShortcut();
    quickAddShortcutError.value = "";
    return true;
  } catch (error) {
    quickAddShortcutError.value = errorMessage(error);
    return false;
  }
};

// 设置分页（v3.2.6）：记住上次停留的分页。
const SETTINGS_TAB_KEY = "settingsTab";
const settingsTabState = ref<SettingsTab>(parseSettingsTab(safeStorage.getItem(SETTINGS_TAB_KEY)));
const settingsTab = computed<SettingsTab>({
  get: () => settingsTabState.value,
  set: tab => {
    settingsTabState.value = tab;
    safeStorage.setItem(SETTINGS_TAB_KEY, tab);
  },
});

/** 打开设置；指定 `tab` 时直接切到该分页。 */
const openSettings = async (tab?: SettingsTab) => {
  await loadSettings();
  // 直接绑定到点击事件时参数是事件对象，只认合法的分页。
  if (isSettingsTab(tab)) settingsTab.value = tab;
  settingsOpen.value = true;
};

const openData = () => {
  settingsOpen.value = false;
  dataOpen.value = true;
};

export const useSettings = () => ({
  settingsOpen,
  dataOpen,
  openData,
  openSettings,
  settingsTab,
  settingsDraft,
  quickAddShortcutError,
  loadSettings,
  applyQuickAddShortcut
});
