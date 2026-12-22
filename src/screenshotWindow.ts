import { createApp } from "vue";
import { api } from "./api";
import { errorMessage } from "./format";
import { safeStorage } from "./safeStorage";
import { installSkin } from "./skin";
import "./styles.css";

installSkin();

document.documentElement.classList.add("screenshot-mode");
// 跟随应用主题；没有手动选过时跟随系统。
const stored = safeStorage.getItem("appTheme");
const light = stored ? stored === "light" : window.matchMedia?.("(prefers-color-scheme: light)").matches;
document.body.classList.toggle("light-theme", Boolean(light));

const bootstrap = async () => {
  // 滚动截图的控制面板（v3.2.17）与截图窗口共用这个入口。
  const { default: App } = (window as { __SCREENSHOT_SCROLL__?: boolean }).__SCREENSHOT_SCROLL__
    ? await import("./ScreenshotScrollPanel.vue")
    : await import("./ScreenshotApp.vue");
  createApp(App).mount("#screenshot");
};

// 截图窗口铺满屏幕，出错时不能留在那里挡住桌面：交给后端关掉。
void bootstrap().catch(error => {
  console.error("[screenshot] 初始化失败", error);
  void api.screenshotFailed(`打开截图页面失败：${errorMessage(error)}`);
});
