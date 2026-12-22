import { createApp } from "vue";
import { installSkin } from "./skin";
import "./styles.css";
import { renderStartupError } from "./startupError";

installSkin();

// 主窗口心跳（v3.2.12）：后端显示主窗口后发来序号，页面还活着就立即回应；
// 几秒内没有回应时后端会重新加载页面。先于界面挂载注册，界面初始化失败也能回应。
const answerPings = async () => {
  if (!("__TAURI_INTERNALS__" in window)) return;
  try {
    const [{ listen }, { invoke }] = await Promise.all([import("@tauri-apps/api/event"), import("@tauri-apps/api/core")]);
    await listen<number>("main-window-ping", ({ payload }) => {
      void invoke("main_window_pong", { seq: payload }).catch(() => undefined);
    });
  } catch (error) {
    console.warn("[main] 注册主窗口心跳失败", error);
  }
};

const bootstrap = async () => {
  void answerPings();
  try {
    const { default: App } = await import("./App.vue");
    createApp(App).mount("#app");
  } catch (error) {
    renderStartupError("#app", "主界面初始化失败", error);
  }
};

void bootstrap();
