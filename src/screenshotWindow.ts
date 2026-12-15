import { createApp } from "vue";
import { api } from "./api";
import { safeStorage } from "./safeStorage";
import "./styles.css";

document.documentElement.classList.add("screenshot-mode");
// 跟随应用主题；没有手动选过时跟随系统。
const stored = safeStorage.getItem("appTheme");
const light = stored ? stored === "light" : window.matchMedia?.("(prefers-color-scheme: light)").matches;
document.body.classList.toggle("light-theme", Boolean(light));

const bootstrap = async () => {
  const { default: ScreenshotApp } = await import("./ScreenshotApp.vue");
  createApp(ScreenshotApp).mount("#screenshot");
};

// 截图窗口铺满屏幕，出错时不能留在那里挡住桌面：直接取消。
void bootstrap().catch(error => {
  console.error("[screenshot] 初始化失败", error);
  void api.screenshotCancel();
});
