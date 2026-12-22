import { createApp } from "vue";
import { api } from "./api";
import { safeStorage } from "./safeStorage";
import { installSkin } from "./skin";
import "./styles.css";

installSkin();

// 跟随应用主题；没有手动选过时跟随系统。
const stored = safeStorage.getItem("appTheme");
const light = stored ? stored === "light" : window.matchMedia?.("(prefers-color-scheme: light)").matches;
document.body.classList.toggle("light-theme", Boolean(light));

const bootstrap = async () => {
  const { default: CallApp } = await import("./CallApp.vue");
  createApp(CallApp).mount("#call");
};

// 打不开时不能让对方一直响铃：关掉窗口即挂断。
void bootstrap().catch(error => {
  console.error("[call] 初始化失败", error);
  void api.callClose();
});
