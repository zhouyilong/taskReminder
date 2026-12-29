import { createApp } from "vue";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "./api";
import { useCloud } from "./composables/useCloud";
import { useUiPrefs } from "./composables/useUiPrefs";
import { useUpdater } from "./composables/useUpdater";
import { renderStartupError } from "./startupError";
import type { CloudStatus, UiStatePayload, UpdaterSnapshot } from "./types";
import { installSkin } from "./skin";
import "./styles.css";

installSkin();

const bootstrap = async () => {
  const { cloudStatus } = useCloud();
  const { isLightTheme } = useUiPrefs();
  const { setAppVersion, applyStatus, initializeUpdater } = useUpdater();
  const label = getCurrentWindow().label;
  const scope = (s: CloudStatus) => JSON.stringify([s.mode, s.serverUrl, s.userId, s.loggedIn, s.mustChangePassword]);
  await listen<CloudStatus>("cloud-status", ({ payload }) => {
    // 新登录、换账号或换服务器时释放整个旧页面，包括收纳快照和未发送的附件。
    if (cloudStatus.value && scope(payload) !== scope(cloudStatus.value)) {
      cloudStatus.value = null;
      location.reload();
      return;
    }
    cloudStatus.value = payload;
  });
  const status = await api.getCloudStatus();
  cloudStatus.value ??= status;
  await listen<UiStatePayload>("ui-state-changed", ({ payload }) => {
    isLightTheme.value = payload.theme === "light";
  }).catch(error => console.warn("监听主题失败", error));
  try {
    const { getVersion } = await import("@tauri-apps/api/app");
    setAppVersion(await getVersion());
  } catch (error) {
    console.warn("获取应用版本失败", error);
  }
  await listen<UpdaterSnapshot>("updater-status", ({ payload }) => applyStatus(payload)).catch(error =>
    console.warn("监听更新状态失败", error)
  );
  void initializeUpdater();
  const App = label === "chat"
    ? (await import("./StandaloneChat.vue")).default
    : (await import("./StandaloneTool.vue")).default;
  createApp(App, { label }).mount("#standalone");
};

void bootstrap().catch(error => renderStartupError("#standalone", "独立窗口初始化失败", error));
