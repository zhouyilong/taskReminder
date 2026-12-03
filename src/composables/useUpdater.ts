import { computed, ref, shallowRef } from "vue";
import { api } from "../api";
import { errorMessage, formatBytes } from "../format";
import { safeStorage } from "../safeStorage";
import type { ReleaseInfo, UpdaterSnapshot } from "../types";
import type { VersionBadgeFeedback } from "../update";

const status = shallowRef<UpdaterSnapshot | null>(null);
const actionError = ref("");
const dialog = ref<"notes" | "install" | null>(null);
const dialogRelease = shallowRef<ReleaseInfo | null>(null);
const confirmingInstall = ref(false);
const adminReleasesOpen = ref(false);
const badgeFeedback = ref<VersionBadgeFeedback>(null);
const BADGE_FEEDBACK_MS = 4000;
let badgeFeedbackTimer: ReturnType<typeof setTimeout> | null = null;

const ready = computed(() => status.value?.phase === "ready" && Boolean(status.value.release));
const downloadProgress = computed(() => {
  const total = status.value?.release?.fileSize ?? 0;
  const downloaded = status.value?.downloadedBytes ?? 0;
  return {
    percent: total ? Math.min(100, Math.round(downloaded * 100 / total)) : 0,
    bytes: `${formatBytes(downloaded)} / ${formatBytes(total)}`
  };
});

function applyStatus(snapshot: UpdaterSnapshot) {
  if (status.value && snapshot.revision < status.value.revision) return;
  if (snapshot.revision > (status.value?.revision ?? -1)) actionError.value = "";
  status.value = snapshot;
}

async function runAction(invoke: () => Promise<UpdaterSnapshot>) {
  actionError.value = "";
  try {
    applyStatus(await invoke());
  } catch (error) {
    actionError.value = errorMessage(error);
  }
}

function initializeUpdater() {
  for (const key of ["autoCheckEnabled", "ignoredVersion", "lastCheckAt", "proxyUrl"]) {
    safeStorage.removeItem(`update.${key}`);
  }
  return runAction(api.getUpdaterStatus);
}

function openUpdateDialog(kind: "notes" | "install") {
  if (!status.value?.release || (kind === "install" && !ready.value)) return;
  actionError.value = "";
  dialogRelease.value = status.value.release;
  dialog.value = kind;
}

function closeUpdateDialog() {
  if (!confirmingInstall.value) {
    dialog.value = null;
    dialogRelease.value = null;
  }
}

async function confirmInstall() {
  if (!ready.value || !dialogRelease.value || confirmingInstall.value
    || status.value?.release?.id !== dialogRelease.value.id) return;
  confirmingInstall.value = true;
  actionError.value = "";
  try {
    await api.installReadyUpdate(dialogRelease.value.id);
    dialog.value = null;
  } catch (error) {
    actionError.value = errorMessage(error);
  } finally {
    confirmingInstall.value = false;
  }
}

function showBadgeFeedback(feedback: VersionBadgeFeedback) {
  if (badgeFeedbackTimer) clearTimeout(badgeFeedbackTimer);
  badgeFeedbackTimer = null;
  badgeFeedback.value = feedback;
  if (feedback) {
    badgeFeedbackTimer = setTimeout(() => {
      badgeFeedback.value = null;
      badgeFeedbackTimer = null;
    }, BADGE_FEEDBACK_MS);
  }
}

/** 标题栏版本标识的点击：主动检查一次，有新版本就接着下载（进度显示在标识上），不支持一键安装的平台改为查看更新内容。 */
async function checkAndDownload() {
  showBadgeFeedback(null);
  await runAction(api.checkForUpdates);
  const snapshot = status.value;
  if (actionError.value || snapshot?.phase === "error") {
    showBadgeFeedback("failed");
  } else if (snapshot?.phase === "available" && snapshot.release) {
    if (snapshot.platformSupported) {
      await runAction(api.downloadUpdate);
    } else {
      openUpdateDialog("notes");
    }
  } else if (snapshot?.phase === "idle") {
    showBadgeFeedback("latest");
  }
}

export const useUpdater = () => ({
  status, actionError, ready, downloadProgress, badgeFeedback,
  dialog, dialogRelease, confirmingInstall, adminReleasesOpen, applyStatus, initializeUpdater, checkAndDownload,
  checkForUpdates: () => runAction(api.checkForUpdates),
  downloadUpdate: () => runAction(api.downloadUpdate),
  cancelUpdateDownload: () => runAction(api.cancelUpdateDownload),
  openUpdateDialog, closeUpdateDialog, confirmInstall
});
