import { API_BASE, ApiError, authorizedFetch, request, type QueryValue } from "./client";
import type {
  AdminWorkbenchApp,
  AdminWorkbenchAppPatch,
  AdminWorkbenchCategory,
  AdminWorkbenchStatusResponse,
  AdminChatFile,
  AdminChatFileStats,
  ChatFileDeleteResponse,
  AdminOverview,
  AdminUserSummary,
  AuditLogEntry,
  AuthTokenResponse,
  ChatContact,
  ChatConversation,
  ChatMessage,
  ChatMessagePage,
  ChatMessageType,
  ChatUploadedFile,
  HealthInfo,
  QrLoginCreateResponse,
  QrLoginPollResponse,
  QrLoginStatus,
  DataBatchAction,
  DataBatchResponse,
  PagedResponse,
  PermissionInfo,
  RecordRow,
  RecurringPatch,
  RecurringRow,
  ReleaseSummary,
  RoleSummary,
  SessionInfo,
  TaskPatch,
  TaskRow,
  UserDataSummary,
  UserInfo
} from "../types";

type Query = Record<string, QueryValue>;

// ---------- 认证与本人 ----------
export const authApi = {
  login: (username: string, password: string, deviceId: string, deviceName: string) =>
    request<AuthTokenResponse>("POST", "/auth/login", {
      anonymous: true,
      body: { username, password, deviceId, deviceName }
    }),
  refresh: (refreshToken: string) =>
    request<AuthTokenResponse>("POST", "/auth/refresh", { anonymous: true, body: { refreshToken } }),
  logout: (refreshToken: string | null) =>
    request<void>("POST", "/auth/logout", { body: { refreshToken } }),
  me: () => request<UserInfo>("GET", "/auth/me"),
  updateProfile: (nickname: string) => request<UserInfo>("PUT", "/auth/profile", { body: { nickname } }),
  changePassword: (currentPassword: string, newPassword: string) =>
    request<UserInfo>("PUT", "/auth/password", { body: { currentPassword, newPassword } }),
  sessions: () => request<SessionInfo[]>("GET", "/auth/sessions"),
  revokeSession: (id: string) => request<void>("DELETE", `/auth/sessions/${encodeURIComponent(id)}`),
  /** 扫码登录（v3.2.7）：创建会话、长轮询（最长 25 秒）、放弃。 */
  qrCreate: (deviceId: string, deviceName: string) =>
    request<QrLoginCreateResponse>("POST", "/auth/qr/sessions", { anonymous: true, body: { deviceId, deviceName } }),
  qrPoll: (sessionId: string, pollToken: string, knownStatus: QrLoginStatus | null, waitSeconds = 25) =>
    request<QrLoginPollResponse>("POST", "/auth/qr/poll", {
      anonymous: true,
      body: { sessionId, pollToken, knownStatus, waitSeconds }
    }),
  qrCancel: (sessionId: string, pollToken: string) =>
    request<unknown>("POST", "/auth/qr/cancel", { anonymous: true, body: { sessionId, pollToken } }),
  health: () => request<HealthInfo>("GET", "/health", { anonymous: true })
};

// ---------- 概览、权限点、角色 ----------
export const consoleApi = {
  overview: () => request<AdminOverview>("GET", "/admin/overview"),
  permissions: () => request<PermissionInfo[]>("GET", "/admin/permissions"),
  auditLogs: (query: Query) => request<PagedResponse<AuditLogEntry>>("GET", "/admin/audit-logs", { query })
};

export const rolesApi = {
  list: () => request<RoleSummary[]>("GET", "/admin/roles"),
  create: (body: { key: string; name: string; description: string; permissions: string[] }) =>
    request<RoleSummary>("POST", "/admin/roles", { body }),
  update: (key: string, body: { name?: string; description?: string; permissions?: string[] }) =>
    request<RoleSummary>("PATCH", `/admin/roles/${encodeURIComponent(key)}`, { body }),
  remove: (key: string) => request<void>("DELETE", `/admin/roles/${encodeURIComponent(key)}`)
};

// ---------- 账号 ----------
const userPath = (id: string) => `/admin/users/${encodeURIComponent(id)}`;

export const usersApi = {
  list: (query: Query) => request<PagedResponse<AdminUserSummary>>("GET", "/admin/users", { query }),
  get: (id: string) => request<AdminUserSummary>("GET", userPath(id)),
  create: (body: {
    username: string;
    nickname: string;
    roleKey: string;
    password: string;
    mustChangePassword: boolean;
  }) => request<AdminUserSummary>("POST", "/admin/users", { body }),
  update: (id: string, body: { nickname?: string; roleKey?: string; enabled?: boolean }) =>
    request<AdminUserSummary>("PATCH", userPath(id), { body }),
  resetPassword: (id: string, newPassword: string, mustChangePassword: boolean) =>
    request<AdminUserSummary>("POST", `${userPath(id)}/reset-password`, {
      body: { newPassword, mustChangePassword }
    }),
  remove: (id: string) => request<void>("DELETE", userPath(id)),
  sessions: (id: string) => request<SessionInfo[]>("GET", `${userPath(id)}/sessions`),
  revokeSession: (id: string, sid: string) =>
    request<{ revoked: number }>("DELETE", `${userPath(id)}/sessions/${encodeURIComponent(sid)}`),
  revokeAllSessions: (id: string) => request<{ revoked: number }>("DELETE", `${userPath(id)}/sessions`)
};

// ---------- 业务数据 ----------
export const dataApi = {
  summary: (userId: string) => request<UserDataSummary>("GET", `${userPath(userId)}/data/summary`),
  tasks: (userId: string, query: Query) =>
    request<PagedResponse<TaskRow>>("GET", `${userPath(userId)}/tasks`, { query }),
  task: (userId: string, id: string) =>
    request<TaskRow>("GET", `${userPath(userId)}/tasks/${encodeURIComponent(id)}`),
  updateTask: (userId: string, id: string, patch: TaskPatch) =>
    request<TaskRow>("PATCH", `${userPath(userId)}/tasks/${encodeURIComponent(id)}`, { body: patch }),
  batchTasks: (userId: string, ids: string[], action: DataBatchAction) =>
    request<DataBatchResponse>("POST", `${userPath(userId)}/tasks/batch`, { body: { ids, action } }),
  recurring: (userId: string, query: Query) =>
    request<PagedResponse<RecurringRow>>("GET", `${userPath(userId)}/recurring`, { query }),
  updateRecurring: (userId: string, id: string, patch: RecurringPatch) =>
    request<RecurringRow>("PATCH", `${userPath(userId)}/recurring/${encodeURIComponent(id)}`, {
      body: patch
    }),
  batchRecurring: (userId: string, ids: string[], action: DataBatchAction) =>
    request<DataBatchResponse>("POST", `${userPath(userId)}/recurring/batch`, { body: { ids, action } }),
  records: (userId: string, query: Query) =>
    request<PagedResponse<RecordRow>>("GET", `${userPath(userId)}/records`, { query }),
  batchRecords: (userId: string, ids: string[], action: DataBatchAction) =>
    request<DataBatchResponse>("POST", `${userPath(userId)}/records/batch`, { body: { ids, action } }),
  cleanupRecords: (userId: string, before: string) =>
    request<DataBatchResponse>("POST", `${userPath(userId)}/records/cleanup`, { body: { before } }),
  exportData: (userId: string) => request<Response>("GET", `${userPath(userId)}/export`, { raw: true })
};

// ---------- 更新包 ----------
export const releasesApi = {
  list: () => request<ReleaseSummary[]>("GET", "/admin/releases"),
  update: (id: string, body: { notes?: string; isPublished?: boolean }) =>
    request<ReleaseSummary>("PATCH", `/admin/releases/${encodeURIComponent(id)}`, { body }),
  remove: (id: string) => request<void>("DELETE", `/admin/releases/${encodeURIComponent(id)}`)
};

export interface UploadFields {
  file: File;
  version: string;
  platform: string;
  notes: string;
  isPublished: boolean;
  overwrite: boolean;
}

/** 上传 MSI（XHR 以获得上传进度）。 */
export function uploadRelease(
  fields: UploadFields,
  token: string | null,
  onProgress: (ratio: number) => void
): Promise<ReleaseSummary> {
  const form = new FormData();
  form.append("version", fields.version);
  form.append("platform", fields.platform);
  form.append("notes", fields.notes);
  form.append("is_published", String(fields.isPublished));
  form.append("overwrite", String(fields.overwrite));
  form.append("file", fields.file, fields.file.name);
  return new Promise((resolve, reject) => {
    const xhr = new XMLHttpRequest();
    xhr.open("POST", `${API_BASE}/admin/releases`);
    if (token) xhr.setRequestHeader("Authorization", `Bearer ${token}`);
    xhr.upload.onprogress = (event) => {
      if (event.lengthComputable) onProgress(event.loaded / event.total);
    };
    xhr.onload = () => {
      let body: { code?: string; message?: string } = {};
      try {
        body = JSON.parse(xhr.responseText || "{}");
      } catch {
        // ignore
      }
      if (xhr.status >= 200 && xhr.status < 300) {
        resolve(body as unknown as ReleaseSummary);
      } else {
        reject(new ApiError(xhr.status, body.code || "HTTP_ERROR", body.message || `上传失败（HTTP ${xhr.status}）`));
      }
    };
    xhr.onerror = () => reject(new ApiError(0, "NETWORK_ERROR", "上传失败：无法连接云端服务"));
    xhr.send(form);
  });
}

// ---------- 聊天文件（v3.2.6） ----------
const chatFilePath = (id: string) => `/admin/chat-files/${encodeURIComponent(id)}`;

export const chatFilesApi = {
  stats: () => request<AdminChatFileStats>("GET", "/admin/chat-files/stats"),
  list: (query: Query) => request<PagedResponse<AdminChatFile>>("GET", "/admin/chat-files", { query }),
  remove: (id: string) => request<ChatFileDeleteResponse>("DELETE", chatFilePath(id)),
  batchDelete: (ids: string[]) =>
    request<ChatFileDeleteResponse>("POST", "/admin/chat-files/batch-delete", { body: { ids } }),
  cleanup: () => request<ChatFileDeleteResponse>("POST", "/admin/chat-files/cleanup"),
  /** 原始字节流（预览与下载）。 */
  download: (id: string) => request<Response>("GET", `${chatFilePath(id)}/download`, { raw: true })
};

// ---------- 工作台应用（v3.2.8） ----------
const workbenchAppPath = (key: string) => `/admin/workbench/apps/${encodeURIComponent(key)}`;
const workbenchCategoryPath = (key: string) => `/admin/workbench/categories/${encodeURIComponent(key)}`;

export const workbenchApi = {
  apps: (query: Query = {}) => request<AdminWorkbenchApp[]>("GET", "/admin/workbench/apps", { query }),
  updateApp: (key: string, patch: AdminWorkbenchAppPatch) =>
    request<AdminWorkbenchApp>("PATCH", workbenchAppPath(key), { body: patch }),
  setStatus: (keys: string[], published: boolean) =>
    request<AdminWorkbenchStatusResponse>("POST", "/admin/workbench/apps/status", { body: { keys, published } }),
  categories: () => request<AdminWorkbenchCategory[]>("GET", "/admin/workbench/categories"),
  createCategory: (key: string, name: string, sortOrder: number) =>
    request<AdminWorkbenchCategory>("POST", "/admin/workbench/categories", { body: { key, name, sortOrder } }),
  updateCategory: (key: string, name: string, sortOrder: number) =>
    request<AdminWorkbenchCategory>("PATCH", workbenchCategoryPath(key), { body: { name, sortOrder } }),
  removeCategory: (key: string) => request<void>("DELETE", workbenchCategoryPath(key))
};

// ---------- 在线聊天（v3.2.5：以当前登录账号收发，便于联调测试） ----------
const conversationPath = (id: string) => `/chat/conversations/${encodeURIComponent(id)}`;

export const chatApi = {
  health: () => request<HealthInfo>("GET", "/health", { anonymous: true }),
  contacts: () => request<ChatContact[]>("GET", "/chat/contacts"),
  conversations: () => request<ChatConversation[]>("GET", "/chat/conversations"),
  messages: (id: string, query: { beforeId?: number; afterId?: number; limit?: number } = {}) =>
    request<ChatMessagePage>("GET", `${conversationPath(id)}/messages`, { query }),
  send: (
    id: string,
    content: string,
    clientMsgId: string,
    replyToId: number | null = null,
    file: { msgType: ChatMessageType; fileId: string } | null = null
  ) =>
    request<ChatMessage>("POST", `${conversationPath(id)}/messages`, {
      body: { content, clientMsgId, replyToId, ...(file ?? {}) }
    }),
  /** 秒传（v3.2.6）：服务端已有同一内容时直接返回，否则 404。 */
  lookupFile: (sha256: string, size: number, name: string) =>
    request<ChatUploadedFile>("POST", "/chat/files/lookup", { body: { sha256, size, name } }),
  /** 上传文件（multipart；`sha256` 可选，填写时服务端校验）。 */
  uploadFile: (file: Blob, name: string, sha256: string | null) => {
    const form = new FormData();
    if (sha256) form.append("sha256", sha256);
    form.append("file", file, name);
    return request<ChatUploadedFile>("POST", "/chat/files", { body: form });
  },
  /** 图片 / 文件消息的原始字节（须对本人可见、未撤回）。 */
  messageFile: (id: string, messageId: number, thumbnail = false) =>
    request<Response>("GET", `${conversationPath(id)}/messages/${messageId}/file${thumbnail ? "?thumbnail=true" : ""}`, { raw: true }),
  recall: (id: string, messageId: number) =>
    request<ChatMessage>("POST", `${conversationPath(id)}/messages/${messageId}/recall`),
  markRead: (id: string, lastReadMsgId: number) =>
    request<unknown>("POST", `${conversationPath(id)}/read`, { body: { lastReadMsgId } }),
  openDirect: (peerUserId: string) =>
    request<ChatConversation>("POST", "/chat/conversations/direct", { body: { peerUserId } }),
  createGroup: (name: string, memberIds: string[]) =>
    request<ChatConversation>("POST", "/chat/conversations/group", { body: { name, memberIds } }),
  /** 打开实时事件流（与桌面端同一条 `/sync/events`）。 */
  events: (signal: AbortSignal) =>
    authorizedFetch("/sync/events", { headers: { Accept: "text/event-stream" }, signal, cache: "no-store" })
};
