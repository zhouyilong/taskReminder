// 配色风格（晴空 / 松石 / 石墨）：与深浅模式相互独立，只存本机，所有窗口共用。
// 令牌取值在 styles.css（晴空，默认）与 skins.css（其余风格）。
import { ref } from "vue";
import { emit, listen } from "@tauri-apps/api/event";
import { safeStorage } from "./safeStorage";

export type SkinKey = "sky" | "teal" | "graphite";

export const SKINS: { key: SkinKey; label: string; hint: string }[] = [
  { key: "sky", label: "晴空", hint: "清爽的蓝色，默认" },
  { key: "teal", label: "松石", hint: "圆润、宽松" },
  { key: "graphite", label: "石墨", hint: "黑白灰、更紧凑" },
];

export const DEFAULT_SKIN: SkinKey = "sky";
const STORAGE_KEY = "appSkin";
const CHANGED_EVENT = "app-skin-changed";

/** 不认识的值（例如更新版本新增的风格）按默认处理。 */
export const parseSkin = (value: unknown): SkinKey =>
  SKINS.find(item => item.key === value)?.key ?? DEFAULT_SKIN;

export const skin = ref<SkinKey>(parseSkin(safeStorage.getItem(STORAGE_KEY)));

const applySkin = (value: unknown) => {
  skin.value = parseSkin(value);
  if (typeof document === "undefined") return;
  if (skin.value === DEFAULT_SKIN) delete document.documentElement.dataset.skin;
  else document.documentElement.dataset.skin = skin.value;
};

/** 切换风格：本窗口立即生效并保存，再通知其他已打开的窗口。 */
export const setSkin = (value: SkinKey) => {
  applySkin(value);
  safeStorage.setItem(STORAGE_KEY, skin.value);
  void emit(CHANGED_EVENT, skin.value).catch(error => console.warn("[skin] 通知其他窗口失败", error));
};

/** 每个窗口入口在挂载前调用一次。 */
export const installSkin = () => {
  applySkin(safeStorage.getItem(STORAGE_KEY));
  window.addEventListener("storage", event => {
    if (event.key === STORAGE_KEY) applySkin(event.newValue);
  });
  if (!("__TAURI_INTERNALS__" in window)) return;
  void listen<string>(CHANGED_EVENT, ({ payload }) => applySkin(payload)).catch(error => console.warn("[skin] 监听风格变化失败", error));
};
