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
