import { computed, ref, shallowRef } from "vue";
import { api } from "../api";
import { errorMessage, formatBytes } from "../format";
import { safeStorage } from "../safeStorage";
import type { ReleaseInfo, UpdaterSnapshot } from "../types";

const status = shallowRef<UpdaterSnapshot | null>(null);
const actionError = ref("");
const dismissedReleaseId = ref("");
const dialog = ref<"notes" | "install" | null>(null);
const dialogRelease = shallowRef<ReleaseInfo | null>(null);
const confirmingInstall = ref(false);
const adminReleasesOpen = ref(false);

const ready = computed(() => status.value?.phase === "ready" && Boolean(status.value.release));
const bannerVisible = computed(() => status.value?.phase === "installing"
  || (ready.value && status.value?.release?.id !== dismissedReleaseId.value));
const capsuleVisible = computed(() => ready.value && !bannerVisible.value);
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
  if (snapshot.release?.id !== status.value?.release?.id && snapshot.phase !== "checking") {
    dismissedReleaseId.value = "";
  }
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

function dismissBanner() {
  dismissedReleaseId.value = status.value?.release?.id ?? "";
}

function showBanner() {
  dismissedReleaseId.value = "";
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

export const useUpdater = () => ({
  status, actionError, ready, bannerVisible, capsuleVisible, downloadProgress,
  dialog, dialogRelease, confirmingInstall, adminReleasesOpen, applyStatus, initializeUpdater,
  checkForUpdates: () => runAction(api.checkForUpdates),
  downloadUpdate: () => runAction(api.downloadUpdate),
  cancelUpdateDownload: () => runAction(api.cancelUpdateDownload),
  dismissBanner, showBanner, openUpdateDialog, closeUpdateDialog, confirmInstall
});
