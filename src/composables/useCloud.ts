// 云端模式状态、登录拦截、模式切换引导与管理员弹窗（模块级单例）。
import { computed, ref, watch } from "vue";
import { api } from "../api";
import { buildModeBadge, supportsSyncFeature, totalBusinessCount } from "../cloudMode";
import { errorMessage } from "../format";
import type {
  CloudMergeFinished,
  CloudStatus,
  SwitchToCloudPreview,
  SwitchToLocalPreview
} from "../types";
import { useAppData } from "./useAppData";
import { useSettings } from "./useSettings";

const cloudStatus = ref<CloudStatus | null>(null);
const cloudSyncing = ref(false);

// 左上角全局同步状态：任意入口触发的同步（手动、写穿推送、SSE、托盘、启动）都会让后端状态变为 syncing；
// 动效至少保留一小段时间，避免极快的同步一闪而过。
const SYNC_INDICATOR_MIN_MS = 800;
const syncIndicator = ref(false);
let syncIndicatorStartedAt = 0;
let syncIndicatorTimer: ReturnType<typeof setTimeout> | null = null;

// 登录弹窗 / 阻断式登录界面
const authModalOpen = ref(false);
const pendingSwitchAfterLogin = ref(false);

// 模式切换引导弹窗
const modeSwitchOpen = ref(false);
const modeSwitchTarget = ref<"cloud" | "local">("cloud");
const cloudPreview = ref<SwitchToCloudPreview | null>(null);
const localPreview = ref<SwitchToLocalPreview | null>(null);
const modeSwitching = ref(false);
const modeSwitchError = ref("");

// 服务端经健康接口声明的同步字段（v3.2.0 syncFeatures）：按服务端地址缓存，尚未取到时为 null。
const syncFeatures = ref<string[] | null>(null);
let syncFeaturesServer: string | null = null;
let syncFeaturesLoading = false;

/** 云端模式下取一次当前服务端的 syncFeatures；离线或失败时保留上次结果，下次连上再取。 */
const refreshSyncFeatures = async () => {
  const status = cloudStatus.value;
  if (!status || status.mode !== "cloud" || syncFeaturesLoading) return;
  const server = status.serverUrl || status.defaultServerUrl;
  if (server !== syncFeaturesServer) {
    syncFeatures.value = null;
  } else if (syncFeatures.value) {
    return;
  }
  syncFeaturesLoading = true;
  try {
    const health = await api.cloudTestConnection(status.serverUrl);
    syncFeatures.value = health.syncFeatures ?? [];
    syncFeaturesServer = server;
  } catch {
    // 连不上服务端时不改结论，等状态变为 connected 再取。
  } finally {
    syncFeaturesLoading = false;
  }
};

/** 能否使用依赖某个同步字段的功能：本地模式总是可以；云端模式要服务端声明支持。 */
const canUseSyncFeature = (feature: string) =>
  supportsSyncFeature(cloudStatus.value?.mode ?? "local", syncFeatures.value, feature);

watch(
  () => [cloudStatus.value?.mode, cloudStatus.value?.serverUrl, cloudStatus.value?.state] as const,
  ([mode, , state]) => {
    if (mode === "cloud" && state === "connected") void refreshSyncFeatures();
  }
);

// 管理员账号管理弹窗与个人资料/改密弹窗
const adminUsersOpen = ref(false);
const profileModalOpen = ref(false);

const isCloudMode = computed(() => cloudStatus.value?.mode === "cloud");
const isAdmin = computed(
  () => Boolean(cloudStatus.value?.loggedIn) && cloudStatus.value?.role === "admin"
);
const cloudMerging = computed(() => Boolean(cloudStatus.value?.merge));
const syncActive = computed(
  () => cloudSyncing.value || (isCloudMode.value && cloudStatus.value?.state === "syncing")
);
watch(syncActive, active => {
  if (syncIndicatorTimer) {
    clearTimeout(syncIndicatorTimer);
    syncIndicatorTimer = null;
  }
  if (active) {
    if (!syncIndicator.value) syncIndicatorStartedAt = Date.now();
    syncIndicator.value = true;
    return;
  }
  const remaining = SYNC_INDICATOR_MIN_MS - (Date.now() - syncIndicatorStartedAt);
  if (remaining <= 0) {
    syncIndicator.value = false;
  } else {
    syncIndicatorTimer = setTimeout(() => {
      syncIndicatorTimer = null;
      syncIndicator.value = false;
    }, remaining);
  }
});
// 离线时每秒刷新一次，徽标提示里的“N 秒后自动重连”随之倒数。
const badgeNow = ref(Date.now());
let badgeTicker: ReturnType<typeof setInterval> | null = null;
watch(
  () => cloudStatus.value?.state === "offline" && Boolean(cloudStatus.value?.retryAt),
  ticking => {
    if (badgeTicker) clearInterval(badgeTicker);
    badgeTicker = ticking ? setInterval(() => (badgeNow.value = Date.now()), 1000) : null;
    badgeNow.value = Date.now();
  }
);
const modeBadge = computed(() =>
  buildModeBadge(cloudStatus.value, {
    syncing: syncIndicator.value && isCloudMode.value,
    now: badgeNow.value
  })
);

// 处于云端模式且未登录、认证失效或首次登录需改密时，展示阻断式界面
const isAuthBlocking = computed(() => {
  const s = cloudStatus.value;
  if (!s || s.mode !== "cloud") return false;
  return !s.loggedIn || s.state === "auth_required" || s.mustChangePassword;
});

const refreshCloudStatus = async () => {
  try {
    cloudStatus.value = await api.getCloudStatus();
  } catch (error) {
    console.error("[cloud] 获取云端状态失败", error);
  }
};

const syncCloudNow = async () => {
  if (cloudSyncing.value || !isCloudMode.value) return;
  cloudSyncing.value = true;
  try {
    cloudStatus.value = await api.cloudSyncNow();
    await useAppData().refreshAll();
  } finally {
    cloudSyncing.value = false;
  }
};

/** 立即重连云端（v3.2.4）：`force` 为假时只在离线时重连，供网络恢复、窗口激活时自动调用。 */
const reconnectCloud = async (force = true) => {
  if (!isCloudMode.value) return;
  cloudStatus.value = await api.cloudReconnect(force);
};

const AUTO_RECONNECT_THROTTLE_MS = 10_000;
let lastAutoReconnect = 0;
let autoReconnectInstalled = false;

/** 网络恢复、主窗口获得焦点或重新可见时，若处于离线则立即重连（10 秒内最多一次）。 */
const installAutoReconnect = () => {
  if (autoReconnectInstalled || typeof window === "undefined") return;
  autoReconnectInstalled = true;
  const trigger = () => {
    if (cloudStatus.value?.mode !== "cloud" || cloudStatus.value.state !== "offline") return;
    const now = Date.now();
    if (now - lastAutoReconnect < AUTO_RECONNECT_THROTTLE_MS) return;
    lastAutoReconnect = now;
    reconnectCloud(false).catch(error => console.warn("[cloud] 自动重连失败", error));
  };
  window.addEventListener("online", trigger);
  window.addEventListener("focus", trigger);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) trigger();
  });
};

const openLoginModal = (forSwitch = false) => {
  pendingSwitchAfterLogin.value = forSwitch;
  authModalOpen.value = true;
};

const closeLoginModal = () => {
  authModalOpen.value = false;
  pendingSwitchAfterLogin.value = false;
};

/** 发起「本地模式 → 云端模式」流程：先检测登录态，未登录先弹登录，再按本地数据条数决定直接切换或弹合并确认。 */
const startSwitchToCloud = async () => {
  modeSwitchError.value = "";
  const preview = await api.previewSwitchToCloud();
  cloudPreview.value = preview;
  if (!preview.loggedIn) {
    openLoginModal(true);
    return;
  }
  // 本地无业务数据时直接切换至云端模式
  if (totalBusinessCount(preview.localCounts) === 0) {
    modeSwitching.value = true;
    try {
      const result = await api.switchToCloud();
      cloudStatus.value = result.status;
      await useSettings().loadSettings();
      await useAppData().refreshAll();
    } finally {
      modeSwitching.value = false;
    }
    return;
  }
  modeSwitchTarget.value = "cloud";
  modeSwitchOpen.value = true;
};

/** 登录成功后若是由切换云端触发的，自动衔接后续合并确认流程。 */
const handleLoginCompleted = async (status: CloudStatus) => {
  cloudStatus.value = status;
  await useSettings().loadSettings();
  const shouldContinueSwitch = pendingSwitchAfterLogin.value;
  closeLoginModal();
  if (shouldContinueSwitch && status.mode === "local") {
    await startSwitchToCloud();
  } else if (status.mode === "cloud") {
    await useAppData().refreshAll();
  }
};

/**
 * 确认切换至云端模式。合并本地数据时交给后端后台执行并立即关闭弹窗，
 * 进度显示在左上角状态区，结束后由 `cloud-merge-finished` 事件收尾（见 handleMergeFinished）。
 */
const confirmSwitchToCloud = async (mergeLocal: boolean) => {
  modeSwitching.value = true;
  modeSwitchError.value = "";
  try {
    if (mergeLocal) {
      cloudStatus.value = await api.startCloudMerge();
      modeSwitchOpen.value = false;
      return;
    }
    const result = await api.switchToCloud();
    cloudStatus.value = result.status;
    modeSwitchOpen.value = false;
    await useSettings().loadSettings();
    await useAppData().refreshAll();
  } catch (error) {
    modeSwitchError.value = errorMessage(error);
    throw error;
  } finally {
    modeSwitching.value = false;
  }
};

/** 后台合并结束：刷新设置与数据；失败时提示原因（数据仍保留在本地模式）。 */
const handleMergeFinished = async (payload: CloudMergeFinished) => {
  if (payload.status) {
    cloudStatus.value = payload.status;
  } else {
    await refreshCloudStatus();
  }
  try {
    await useSettings().loadSettings();
    await useAppData().refreshAll();
  } catch (error) {
    console.error("[cloud] 合并完成后刷新数据失败", error);
  }
  if (!payload.success) {
    alert(`合并本地数据到云端失败：${payload.error || "未知错误"}\n本地数据保持不变，可稍后在设置中重试。`);
  }
};

/** 发起「云端模式 → 本地模式」流程。 */
const startSwitchToLocal = async () => {
  modeSwitchError.value = "";
  localPreview.value = await api.previewSwitchToLocal();
  modeSwitchTarget.value = "local";
  modeSwitchOpen.value = true;
};

const confirmSwitchToLocal = async (mergeCloud: boolean) => {
  modeSwitching.value = true;
  modeSwitchError.value = "";
  try {
    const result = await api.switchToLocal(mergeCloud);
    cloudStatus.value = result.status;
    modeSwitchOpen.value = false;
    await useSettings().loadSettings();
    await useAppData().refreshAll();
    return result;
  } catch (error) {
    modeSwitchError.value = errorMessage(error);
    throw error;
  } finally {
    modeSwitching.value = false;
  }
};

/** 逃生通道：在登录阻断页一键切回原本地数据（不合并）。 */
const escapeToLocalMode = async () => {
  modeSwitching.value = true;
  try {
    const result = await api.switchToLocal(false);
    cloudStatus.value = result.status;
    closeLoginModal();
    modeSwitchOpen.value = false;
    await useSettings().loadSettings();
    await useAppData().refreshAll();
  } finally {
    modeSwitching.value = false;
  }
};

const logoutCloud = async () => {
  const status = await api.cloudLogout();
  cloudStatus.value = status;
  await useSettings().loadSettings();
  await useAppData().refreshAll();
};

const openAdminUsers = () => {
  useSettings().settingsOpen.value = false;
  adminUsersOpen.value = true;
};

const openProfileModal = () => {
  profileModalOpen.value = true;
};

export const useCloud = () => ({
  cloudStatus,
  cloudSyncing,
  cloudMerging,
  syncIndicator,
  isCloudMode,
  isAdmin,
  modeBadge,
  isAuthBlocking,
  authModalOpen,
  modeSwitchOpen,
  modeSwitchTarget,
  cloudPreview,
  localPreview,
  modeSwitching,
  modeSwitchError,
  adminUsersOpen,
  profileModalOpen,
  refreshCloudStatus,
  syncFeatures,
  canUseSyncFeature,
  syncCloudNow,
  reconnectCloud,
  installAutoReconnect,
  openLoginModal,
  closeLoginModal,
  handleLoginCompleted,
  startSwitchToCloud,
  confirmSwitchToCloud,
  handleMergeFinished,
  startSwitchToLocal,
  confirmSwitchToLocal,
  escapeToLocalMode,
  logoutCloud,
  openAdminUsers,
  openProfileModal
});
