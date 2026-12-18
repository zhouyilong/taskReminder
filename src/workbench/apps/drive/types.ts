// 微盘（v3.2.18）数据类型，与 `task_reminder_core::drive` 一致。
import type { ChatAttachment, ChatConversationKind, ChatFileLimits } from "../../../types";

/** “我的微盘”的键；会话微盘的键是会话 ID。 */
export const PERSONAL_KEY = "personal";

export interface DriveStatus {
  cloud: boolean;
  userId: string;
  online: boolean;
  supported: boolean;
  fileLimits?: ChatFileLimits | null;
  /** 服务端支持分享链接（v3.2.23）。 */
  shareSupported?: boolean;
  /** 连接的服务器地址（不带末尾 `/`）。 */
  serverUrl?: string;
}

export interface DriveSpace {
  key: string;
  name: string;
  conversationKind?: ChatConversationKind | null;
  avatar?: string | null;
  fileCount: number;
  usedBytes: number;
  /** 0 为不限。 */
  quotaBytes: number;
  version: number;
}

export interface DriveSource {
  conversationId: string;
  messageId: number;
}

export interface DriveNode {
  id: string;
  parentId?: string | null;
  kind: "folder" | "file";
  name: string;
  size: number;
  file?: ChatAttachment | null;
  createdBy?: string | null;
  createdByName: string;
  createdAt: string;
  updatedAt: string;
  canManage: boolean;
  source?: DriveSource | null;
  deletedAt?: string | null;
  deletedByName?: string | null;
}

export interface DriveSnapshot {
  space: DriveSpace;
  nodes: DriveNode[];
}

export interface DriveMutation {
  version: number;
  ids: string[];
}

export interface DriveEventPayload {
  key: string;
  version: number;
}

/** 存入微盘的来源：聊天消息、本人的收藏，或另一个微盘里的文件。 */
export type DriveImportSource =
  | { type: "message"; conversationId: string; messageId: number }
  | { type: "favorite"; favoriteId: number }
  | { type: "node"; spaceKey: string; nodeId: string };

// ---------- 分享（v3.2.23），与 `task_reminder_core::drive_share` 一致 ----------

export type ShareStatus = "active" | "expired" | "invalid";

/** 我的分享里的一项。 */
export interface DriveShare {
  id: string;
  code: string;
  /** 服务端配置了对外地址时的完整链接；为空时用服务器地址拼出。 */
  url?: string | null;
  spaceKey: string;
  spaceName: string;
  title: string;
  itemCount: number;
  liveCount: number;
  folder: boolean;
  password?: string | null;
  expiresAt?: string | null;
  createdAt: string;
  status: ShareStatus;
  viewCount: number;
  downloadCount: number;
  saveCount: number;
}

export interface SharedInfo {
  code: string;
  title: string;
  sharerName: string;
  createdAt: string;
  expiresAt?: string | null;
  needsPassword: boolean;
  status: ShareStatus;
}

/** 分享里的一项：分享的那几项 `parentId` 为空。 */
export interface SharedNode {
  id: string;
  parentId?: string | null;
  kind: "folder" | "file";
  name: string;
  size: number;
  mime: string;
  /** 为空表示已被清理（或是文件夹）。 */
  sha256: string;
  thumbnailSha256?: string | null;
  updatedAt: string;
}

export interface SharedContent {
  info: SharedInfo;
  nodes: SharedNode[];
  token: string;
  /** 是否自己的分享。 */
  own: boolean;
}
