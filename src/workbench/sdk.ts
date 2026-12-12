// 子应用可用的公共能力（v3.2.8）：子应用只经这里与外部交互，不直接 invoke 后端命令。
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "../api";
import { useWorkbench } from "../composables/useWorkbench";
import type { InventoryEventPayload, TodoKind } from "./apps/inventory/types";
import { copyText } from "../clipboard";
import { safeStorage } from "../safeStorage";

/** 子应用自己的本机存储：键名带 `workbench:<应用>:` 前缀，不进业务库、不同步、不进备份。 */
export const appStorage = (appKey: string) => {
  const full = (name: string) => `workbench:${appKey}:${name}`;
  return {
    get<T>(name: string, fallback: T): T {
      const raw = safeStorage.getItem(full(name));
      if (raw === null) return fallback;
      try {
        return JSON.parse(raw) as T;
      } catch {
        return fallback;
      }
    },
    set(name: string, value: unknown) {
      safeStorage.setItem(full(name), JSON.stringify(value));
    },
    remove(name: string) {
      safeStorage.removeItem(full(name));
    },
  };
};

export { copyText };
export { useContextMenu } from "../composables/useContextMenu";

/** 法定工作日标记（工作日计算），见 `api.getWorkdayFlags`。 */
export const workdayFlags = (start: string, days: number) => api.getWorkdayFlags(start, days);

/** 加密安全的 [0, max) 随机整数。 */
export const secureRandomInt = (max: number) => {
  if (max <= 0) return 0;
  const limit = Math.floor(0x1_0000_0000 / max) * max;
  const buffer = new Uint32Array(1);
  for (;;) {
    crypto.getRandomValues(buffer);
    if (buffer[0] < limit) return buffer[0] % max;
  }
};

/** 收纳接口返回的业务错误（带 HTTP 状态码，410 表示本机数据过期须重新加载）。 */
export class InventoryApiError extends Error {
  constructor(
    message: string,
    readonly status: number
  ) {
    super(message);
    this.name = "InventoryApiError";
  }
}

const errorMessage = (body: unknown, status: number) => {
  const message = (body as { message?: unknown } | null)?.message;
  return typeof message === "string" && message ? message : `服务端返回错误（HTTP ${status}）`;
};

/** 物品收纳（v3.2.9）：只给 `apps/inventory` 使用的云端能力。 */
export const inventory = {
  status: () => api.inventoryStatus(),
  async request<T>(method: "GET" | "POST" | "PATCH" | "PUT" | "DELETE", path: string, body?: unknown): Promise<T> {
    const response = await api.inventoryApi(method, `inventory/${path.replace(/^\/+/, "")}`, body);
    if (!response.ok) throw new InventoryApiError(errorMessage(response.body, response.status), response.status);
    return response.body as T;
  },
  uploadPhoto: (bytes: Uint8Array) => api.inventoryUploadPhoto(bytes),
  photoBytes: (spaceId: string, sha256: string) => api.inventoryPhoto(spaceId, sha256),
  readImage: (path: string) => api.inventoryReadImage(path),
  cacheLoad: (key: string) => api.inventoryCacheLoad(key),
  cacheSave: (key: string, json: string) => api.inventoryCacheSave(key, json),
  cacheRemove: (key: string) => api.inventoryCacheRemove(key),
  createTodo: (payload: { itemId: string; kind: TodoKind; date: string | null; title: string; content?: string | null }) =>
    api.inventoryCreateTodo(payload),
  saveText: (defaultName: string, content: string) => api.inventorySaveText(defaultName, content),
  /** 家人改了数据（`payload` 为空表示重新连上，全部补拉）。 */
  onChanged: (handler: (payload: InventoryEventPayload | null) => void): Promise<UnlistenFn> =>
    listen<InventoryEventPayload | null>("inventory-changed", event => handler(event.payload ?? null)),
  /** 拖入窗口的文件（Windows WebView 拦截 HTML 拖放，只能拿到路径）。 */
  onFileDrop: (handler: (paths: string[]) => void): Promise<UnlistenFn> =>
    getCurrentWebview().onDragDropEvent(event => {
      if (event.payload.type === "drop") handler(event.payload.paths);
    })
};

/** 打开（并聚焦）某条待办的便签。 */
export const openStickyNote = (taskId: string) => api.openStickyNote({ taskId, focus: true });

/** 工作台首页上该应用图标的角标数字（0 为不显示），只在本次运行中有效。 */
export const setAppBadge = (appKey: string, count: number) => useWorkbench().setBadge(appKey, count);
