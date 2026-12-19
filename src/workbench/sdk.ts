// 子应用可用的公共能力（v3.2.8）：子应用只经这里与外部交互，不直接 invoke 后端命令。
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { api } from "../api";
import { useWorkbench } from "../composables/useWorkbench";
import type { DriveEventPayload } from "./apps/drive/types";
import type { InventoryEventPayload, TodoKind } from "./apps/inventory/types";
import type { ReadingEventPayload } from "./apps/reading/types";
import { chatFileUrl } from "../chatFileCache";
import { copyText } from "../clipboard";
import { safeStorage } from "../safeStorage";
import type { ChatAttachment, ChatConversation, ChatEvent, ChatFileSource } from "../types";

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

/** 物品管理（v3.2.9）：只给 `apps/inventory` 使用的云端能力。 */
export const inventory = {
  status: () => api.inventoryStatus(),
  async request<T>(method: "GET" | "POST" | "PATCH" | "PUT" | "DELETE", path: string, body?: unknown): Promise<T> {
    const response = await api.inventoryApi(method, `inventory/${path.replace(/^\/+/, "")}`, body);
    if (!response.ok) throw new InventoryApiError(errorMessage(response.body, response.status), response.status);
    return response.body as T;
  },
  uploadPhoto: (bytes: Uint8Array) => api.inventoryUploadPhoto(bytes),
  photoBytes: (spaceId: string, sha256: string) => api.inventoryPhoto(spaceId, sha256),
  copyPhoto: (spaceId: string, sha256: string) => api.inventoryCopyPhoto(spaceId, sha256),
  savePhoto: (spaceId: string, sha256: string, name: string) => api.inventorySavePhoto(spaceId, sha256, name),
  readImage: (path: string) => api.inventoryReadImage(path),
  cacheLoad: (key: string) => api.inventoryCacheLoad(key),
  cacheSave: (key: string, json: string) => api.inventoryCacheSave(key, json),
  cacheRemove: (key: string) => api.inventoryCacheRemove(key),
  createTodo: (payload: { itemId: string; kind: TodoKind; date: string | null; title: string; content?: string | null }) =>
    api.inventoryCreateTodo(payload),
  saveText: (defaultName: string, content: string) => api.inventorySaveText(defaultName, content),
  /** 用系统浏览器打开采购项的商品链接（只接受 http / https，v3.2.24）。 */
  openLink: (url: string) => api.chatOpenLink(url),
  /** 家人改了数据（`payload` 为空表示重新连上，全部补拉）。 */
  onChanged: (handler: (payload: InventoryEventPayload | null) => void): Promise<UnlistenFn> =>
    listen<InventoryEventPayload | null>("inventory-changed", event => handler(event.payload ?? null)),
  /** 拖入窗口的文件（Windows WebView 拦截 HTML 拖放，只能拿到路径）。 */
  onFileDrop: (handler: (paths: string[]) => void): Promise<UnlistenFn> =>
    getCurrentWebview().onDragDropEvent(event => {
      if (event.payload.type === "drop") handler(event.payload.paths);
    })
};

/** 阅读接口返回的业务错误（带 HTTP 状态码）。 */
export class ReadingApiError extends Error {
  constructor(
    message: string,
    readonly status: number
  ) {
    super(message);
    this.name = "ReadingApiError";
  }
}

/** 阅读成长（v3.2.14）：只给 `apps/reading` 使用的云端能力。 */
export const reading = {
  status: () => api.readingStatus(),
  async request<T>(method: "GET" | "POST" | "PATCH" | "DELETE", path: string, body?: unknown): Promise<T> {
    const response = await api.readingApi(method, `reading/${path.replace(/^\/+/, "")}`, body);
    if (!response.ok) throw new ReadingApiError(errorMessage(response.body, response.status), response.status);
    return response.body as T;
  },
  uploadCover: (bytes: Uint8Array) => api.readingUploadCover(bytes),
  coverBytes: (readerId: string, sha256: string) => api.readingCover(readerId, sha256),
  /** 读取拖入窗口的图片文件（与物品管理共用后端命令）。 */
  readImage: (path: string) => api.inventoryReadImage(path),
  /** 拖入窗口的文件（Windows WebView 拦截 HTML 拖放，只能拿到路径）。 */
  onFileDrop: (handler: (paths: string[]) => void) => inventory.onFileDrop(handler),
  /** 读者有改动（`payload` 为空表示重新连上，全部重新拉取）。 */
  onChanged: (handler: (payload: ReadingEventPayload | null) => void): Promise<UnlistenFn> =>
    listen<ReadingEventPayload | null>("reading-changed", event => handler(event.payload ?? null)),
  /**
   * 在当前账号自己的循环提醒里新建“每日阅读提醒”（到计划结束日自动停止）。
   * `time` 为 `HH:MM`；`workdayOnly` 时只在法定工作日提醒。
   */
  createDailyReminder: (options: { description: string; time: string; workdayOnly: boolean; endsOn: string | null }) =>
    api.createRecurringTask({
      description: options.description,
      intervalMinutes: 1440,
      repeatMode: options.workdayOnly ? "WORKDAY" : "DAILY",
      scheduleTime: options.time,
      tags: ["阅读"],
      endsOn: options.endsOn,
      remainingCount: null,
      repeatOptions: null
    })
};

/** 微盘接口返回的业务错误（带 HTTP 状态码）。 */
export class DriveApiError extends Error {
  constructor(
    message: string,
    readonly status: number
  ) {
    super(message);
    this.name = "DriveApiError";
  }
}

/** 微盘（v3.2.18）：`apps/drive` 使用的云端能力，文件的上传、下载与聊天共用。 */
export const drive = {
  storage: appStorage("drive"),
  status: () => api.driveStatus(),
  async request<T>(method: "GET" | "POST" | "PATCH", path: string, body?: unknown): Promise<T> {
    const response = await api.driveApi(method, `drive/${path}`, body);
    if (!response.ok) throw new DriveApiError(errorMessage(response.body, response.status), response.status);
    return response.body as T;
  },
  pickFiles: () => api.chatPickFiles(false),
  /** 拖入的文件：补上大小，去掉目录。 */
  inspectFiles: (paths: string[]) => api.chatInspectFiles(paths),
  uploadPath: (path: string, uploadId: string) => api.chatUploadPath(path, uploadId),
  /** 图片的对象 URL，`thumbnail` 时优先用服务端缩略图。 */
  fileUrl: (source: ChatFileSource, file: ChatAttachment, thumbnail = false) => chatFileUrl(source, file, thumbnail),
  saveFile: (source: ChatFileSource, sha256: string, name: string) => api.chatSaveFile(source, sha256, name),
  openFolder: (source: ChatFileSource, sha256: string, name: string) => api.chatOpenFolder(source, sha256, name),
  copyImage: (source: ChatFileSource, sha256: string) => api.chatCopyImage(source, sha256),
  conversations: (): Promise<ChatConversation[]> => api.chatListConversations(),
  sendFile: (conversationId: string, file: ChatAttachment, name: string, kind: "image" | "file", clientMsgId: string) =>
    api.chatSendMessage(conversationId, { content: name, msgType: kind, fileId: file.id, clientMsgId }),
  /** 发一条文字消息（分享链接，v3.2.23）。 */
  sendText: (conversationId: string, content: string, clientMsgId: string) =>
    api.chatSendMessage(conversationId, { content, clientMsgId }),
  /** 用系统浏览器打开（仅 http/https）。 */
  openInBrowser: (url: string) => api.chatOpenLink(url),
  /** 打开聊天并定位到原消息。 */
  locateMessage: (conversationId: string, messageId: number) => api.chatLocateMessage(conversationId, messageId),
  /** 微盘有改动（`payload` 为空表示重新连上，全部重新拉取）。 */
  onChanged: (handler: (payload: DriveEventPayload | null) => void): Promise<UnlistenFn> =>
    listen<DriveEventPayload | null>("drive-changed", event => handler(event.payload ?? null)),
  /** 会话增减、改名或换头像。 */
  onConversationsChanged: (handler: () => void): Promise<UnlistenFn> =>
    listen<ChatEvent>("chat-event", event => {
      if (event.payload?.type === "conversation_updated") handler();
    }),
  /** 会话里发了图片、文件，或撤回、删除了消息。 */
  onChatFilesChanged: (conversationId: string, handler: () => void): Promise<UnlistenFn> =>
    listen<ChatEvent>("chat-event", ({ payload }) => {
      if (payload?.type === "message_created") {
        if (payload.message.conversationId === conversationId && payload.message.attachment) handler();
      } else if (
        (payload?.type === "message_recalled" || payload?.type === "messages_hidden" || payload?.type === "conversation_cleared") &&
        payload.conversationId === conversationId
      ) {
        handler();
      }
    }),
  onUploadProgress: (handler: (id: string, sent: number, total: number) => void): Promise<UnlistenFn> =>
    listen<[string, number, number]>("chat-upload-progress", event => handler(...event.payload)),
  onFileDrop: (handler: (event: { type: "over" | "leave" } | { type: "drop"; paths: string[] }) => void): Promise<UnlistenFn> =>
    getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "drop") handler({ type: "drop", paths: payload.paths });
      else handler({ type: payload.type === "leave" ? "leave" : "over" });
    })
};

/** 打开（并聚焦）某条待办的便签。 */
export const openStickyNote = (taskId: string) => api.openStickyNote({ taskId, focus: true });

/** 工作台首页上该应用图标的角标数字（0 为不显示），只在本次运行中有效。 */
export const setAppBadge = (appKey: string, count: number) => useWorkbench().setBadge(appKey, count);
