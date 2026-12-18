// 微盘状态（v3.2.18）：微盘列表、各微盘快照、上传队列与写操作。聊天页与工作台应用共用。
// 数据只在云端；收到 `drive-changed` 后整体重新拉取该微盘（数量有上限，不做增量）。
import { reactive } from "vue";
import { attachmentError, DEFAULT_FILE_LIMITS } from "../../../chat";
import { drive, DriveApiError } from "../../sdk";
import type { ChatSearchPage, PickedChatFile } from "../../../types";
import { inBatches } from "./logic";
import {
  PERSONAL_KEY,
  type DriveEventPayload,
  type DriveImportSource,
  type DriveMutation,
  type DriveNode,
  type DriveShare,
  type DriveSnapshot,
  type DriveSpace,
  type DriveStatus,
  type SharedContent
} from "./types";

export type Phase = "idle" | "loading" | "local" | "unsupported" | "ready" | "error";

export interface DriveUpload {
  id: string;
  key: string;
  name: string;
  size: number;
  /** 0–100，尚未开始时为空。 */
  progress: number | null;
  error: string;
}

export const errorText = (error: unknown) => (error instanceof Error ? error.message : String(error ?? "操作失败"));

export const state = reactive({
  phase: "idle" as Phase,
  status: null as DriveStatus | null,
  online: true,
  error: "",
  spaces: [] as DriveSpace[],
  snapshots: {} as Record<string, DriveSnapshot>,
  errors: {} as Record<string, string>,
  uploads: [] as DriveUpload[],
  /** 回收站、聊天文件等不在快照里的内容据此刷新。 */
  revision: 0
});

const request = async <T>(method: "GET" | "POST" | "PATCH", path: string, body?: unknown): Promise<T> => {
  try {
    const result = await drive.request<T>(method, path, body);
    state.online = true;
    return result;
  } catch (error) {
    if (!(error instanceof DriveApiError)) state.online = false;
    throw error;
  }
};

// ---------- 读取 ----------

/** 正在显示的微盘（按引用计数）：收到事件时只有它们立即重新拉取。 */
const watched = new Map<string, number>();
/** 每个微盘最近一次请求的序号，只采用最后一次的结果。 */
const requests = new Map<string, number>();
let epoch = 0;

export const loadSpaces = async () => {
  const current = epoch;
  const spaces = await request<DriveSpace[]>("GET", "spaces");
  if (current === epoch) state.spaces = spaces;
};

export const loadSnapshot = async (key: string) => {
  const current = epoch;
  const sequence = (requests.get(key) ?? 0) + 1;
  requests.set(key, sequence);
  const latest = () => current === epoch && requests.get(key) === sequence;
  try {
    const snapshot = await request<DriveSnapshot>("GET", `spaces/${key}/snapshot`);
    if (!latest()) return;
    state.snapshots[key] = snapshot;
    delete state.errors[key];
    const index = state.spaces.findIndex(space => space.key === key);
    if (index >= 0) state.spaces.splice(index, 1, snapshot.space);
  } catch (error) {
    if (!latest()) return;
    // 已退出会话或群已解散：不再显示旧内容。网络错误时保留已加载的内容。
    if (error instanceof DriveApiError && (error.status === 403 || error.status === 404)) {
      delete state.snapshots[key];
      void loadSpaces().catch(() => undefined);
    }
    state.errors[key] = errorText(error);
  }
};

/** 开始显示一个微盘，返回停止函数。 */
export const watchSpace = (key: string) => {
  watched.set(key, (watched.get(key) ?? 0) + 1);
  void loadSnapshot(key);
  return () => {
    const left = (watched.get(key) ?? 1) - 1;
    if (left > 0) watched.set(key, left);
    else {
      watched.delete(key);
      delete state.snapshots[key];
      delete state.errors[key];
    }
  };
};

let spacesTimer: ReturnType<typeof setTimeout> | undefined;
const refreshSpacesSoon = () => {
  if (!state.spaces.length) return;
  clearTimeout(spacesTimer);
  spacesTimer = setTimeout(() => void loadSpaces().catch(() => undefined), 400);
};

const onChanged = (payload: DriveEventPayload | null) => {
  state.revision += 1;
  refreshSpacesSoon();
  if (!payload) {
    state.online = true;
    for (const key of watched.keys()) void loadSnapshot(key);
    return;
  }
  const loaded = state.snapshots[payload.key];
  if (watched.has(payload.key) && !(loaded && loaded.space.version >= payload.version)) void loadSnapshot(payload.key);
};

let listening: Promise<unknown> | null = null;
const listen = () =>
  (listening ??= Promise.all([
    drive.onChanged(onChanged),
    drive.onConversationsChanged(refreshSpacesSoon),
    drive.onUploadProgress((id, sent, total) => {
      const upload = state.uploads.find(item => item.id === id);
      if (upload && total > 0) upload.progress = Math.floor((sent * 100) / total);
    })
  ]).catch(error => {
    listening = null;
    console.warn("[drive] 监听事件失败", error);
  }));

/** 换了账号：丢弃全部数据。 */
const clear = () => {
  epoch += 1;
  requests.clear();
  state.spaces = [];
  state.snapshots = {};
  state.errors = {};
  state.uploads = [];
};

/** 判断模式与服务端能力并加载微盘列表；每次打开微盘界面都调用。 */
export const init = async () => {
  if (state.phase !== "ready") state.phase = "loading";
  state.error = "";
  try {
    const status = await drive.status();
    if (state.status && state.status.userId !== status.userId) clear();
    state.status = status;
    state.online = status.online;
    if (!status.cloud) {
      state.phase = "local";
      return;
    }
    if (status.online && !status.supported) {
      state.phase = "unsupported";
      return;
    }
    await listen();
    await loadSpaces();
    state.phase = "ready";
  } catch (error) {
    state.error = errorText(error);
    if (state.phase !== "ready") state.phase = "error";
  }
};

// ---------- 写操作（成功后重新拉取该微盘） ----------

const write = async (method: "POST" | "PATCH", key: string, path: string, body: unknown) => {
  const mutation = await request<DriveMutation>(method, `spaces/${key}/${path}`, body);
  state.revision += 1;
  const loaded = state.snapshots[key];
  if (watched.has(key) && !(loaded && loaded.space.version >= mutation.version)) await loadSnapshot(key);
  else refreshSpacesSoon();
  return mutation;
};

export const createFolder = (key: string, parentId: string | null, name: string) =>
  write("POST", key, "folders", { parentId, name: name.trim() });

export const renameNode = (key: string, id: string, name: string) =>
  write("PATCH", key, `nodes/${id}`, { name: name.trim() });

export const moveNodes = (key: string, ids: string[], parentId: string | null) =>
  inBatches(ids, batch => write("POST", key, "nodes/move", { ids: batch, parentId }));

export const deleteNodes = (key: string, ids: string[]) =>
  inBatches(ids, batch => write("POST", key, "nodes/delete", { ids: batch }));

export const importFiles = (key: string, parentId: string | null, sources: DriveImportSource[]) =>
  inBatches(sources, batch => write("POST", key, "import", { parentId, sources: batch }));

export const loadTrash = (key: string) => request<DriveNode[]>("GET", `spaces/${key}/trash`);

export const restoreNodes = (key: string, ids: string[]) =>
  inBatches(ids, batch => write("POST", key, "trash/restore", { ids: batch }));

export const purgeNodes = (key: string, ids: string[]) =>
  inBatches(ids, batch => write("POST", key, "trash/purge", { ids: batch }));

export const loadChatFiles = (key: string, query: { q: string; kind: "" | "image" | "file"; beforeId?: number }) => {
  const params = new URLSearchParams();
  if (query.q.trim()) params.set("q", query.q.trim());
  if (query.kind) params.set("kind", query.kind);
  if (query.beforeId) params.set("beforeId", String(query.beforeId));
  // 后端只放行 %XX 形式的编码，空格不能写成 +。
  const text = params.toString().replace(/\+/g, "%20").replace(/\*/g, "%2A");
  return request<ChatSearchPage>(
    "GET",
    `spaces/${key}/chat-files${text ? `?${text}` : ""}`
  );
};

// ---------- 上传 ----------

let uploading = Promise.resolve();

/** 逐个上传并放进文件夹；失败的留在队列里显示原因。 */
export const uploadFiles = (key: string, parentId: string | null, files: PickedChatFile[]) => {
  const limits = state.status?.fileLimits ?? DEFAULT_FILE_LIMITS;
  const entries = files.map(file => {
    // 微盘不区分图片与文件，都按文件上限检查。
    const error = attachmentError("file", file.size, limits);
    state.uploads.push({ id: crypto.randomUUID(), key, name: file.name, size: file.size, progress: null, error });
    return { upload: state.uploads[state.uploads.length - 1], file };
  });
  const current = epoch;
  uploading = uploading.then(async () => {
    for (const { upload, file } of entries) {
      if (upload.error || current !== epoch) continue;
      upload.progress = 0;
      try {
        const saved = await drive.uploadPath(file.path, upload.id);
        if (current !== epoch) return;
        await write("POST", key, "files", { parentId, files: [{ fileId: saved.id, name: file.name }] });
        dismissUpload(upload.id);
      } catch (error) {
        upload.progress = null;
        upload.error = errorText(error);
      }
    }
  });
  return uploading;
};

export const dismissUpload = (id: string) => {
  state.uploads = state.uploads.filter(item => item.id !== id);
};

// ---------- 存入位置 ----------

/** 上次存到哪里：我的微盘，还是会话微盘。 */
export const preferredTarget = (conversationId: string | null) =>
  conversationId && drive.storage.get<string>("saveTo", "conversation") !== PERSONAL_KEY ? conversationId : PERSONAL_KEY;
export const rememberTarget = (key: string) =>
  drive.storage.set("saveTo", key === PERSONAL_KEY ? PERSONAL_KEY : "conversation");

// ---------- 分享（v3.2.23） ----------

/** 新建分享：`expiresInDays` 为空时永久，`password` 为空时不设提取码。 */
export const createShare = (key: string, ids: string[], expiresInDays: number | null, password: string | null) =>
  request<DriveShare>("POST", `spaces/${key}/shares`, { ids, expiresInDays, password });

export const loadShares = () => request<DriveShare[]>("GET", "shares");

/** 修改提取码或有效期：省略的字段不变。 */
export const updateShare = (id: string, patch: { expiresInDays?: number | null; password?: string | null }) =>
  request<DriveShare>("PATCH", `shares/${id}`, patch);

export const cancelShares = (ids: string[]) => inBatches(ids, batch => request("POST", "shares/cancel", { ids: batch }));

/** 应用内打开别人的分享（自己的分享不需要提取码）。 */
export const openShared = (code: string, password: string) =>
  request<SharedContent>("POST", `shared/${code}/open`, { password: password || null });

/** 把分享里选中的项（为空时全部）保存到微盘。 */
export const saveShared = (key: string, parentId: string | null, code: string, password: string, ids: string[]) =>
  write("POST", key, "save-share", { code, password: password || null, ids, parentId });
