// 与 crates/core（protocol.rs / console.rs / permissions.rs）的 DTO 保持一致（camelCase）。

export type LegacyRole = "admin" | "user";

export interface UserInfo {
  id: string;
  username: string;
  nickname: string;
  role: LegacyRole;
  enabled: boolean;
  mustChangePassword: boolean;
  lastLoginAt: string | null;
  createdAt: string;
  roleKey: string;
  roleName: string;
  permissions: string[];
}

export interface AuthTokenResponse {
  accessToken: string;
  refreshToken: string;
  expiresInSeconds: number;
  user: UserInfo;
}

export interface AdminUserSummary {
  id: string;
  username: string;
  nickname: string;
  role: LegacyRole;
  enabled: boolean;
  mustChangePassword: boolean;
  lastLoginAt: string | null;
  createdAt: string;
  taskCount: number;
  recurringCount: number;
  recordCount: number;
  roleKey: string;
  roleName: string;
  activeSessionCount: number;
}

export interface PagedResponse<T> {
  items: T[];
  total: number;
  page: number;
  pageSize: number;
}

export interface PermissionInfo {
  key: string;
  name: string;
  group: string;
  description: string;
  implies: string[];
}

export interface RoleSummary {
  key: string;
  name: string;
  description: string;
  permissions: string[];
  isSystem: boolean;
  userCount: number;
  createdAt: string;
  updatedAt: string;
}

export interface SessionInfo {
  id: string;
  deviceId: string;
  deviceName: string;
  createdAt: string;
  lastUsedAt: string;
  expiresAt: string;
  isCurrent: boolean;
}

export interface OverviewRelease {
  version: string;
  platform: string;
  publishedAt: string;
}

export interface AdminOverview {
  serverVersion: string;
  schemaVersion: string;
  startedAt: string;
  uptimeSeconds: number;
  dataAccessEnabled: boolean;
  businessTimezone: string;
  userCount: number;
  enabledUserCount: number;
  disabledUserCount: number;
  adminCount: number;
  activeUsers7d: number;
  onlineSessionCount: number;
  taskCount: number;
  recurringCount: number;
  recordCount: number;
  latestReleases: OverviewRelease[];
  /** v3.2.9 物品收纳统计（服务端关闭收纳或旧服务端时没有）。 */
  inventory?: InventoryStats;
  /** v3.2.14：阅读成长统计（不含阅读内容）。 */
  reading?: ReadingStats;
}

export interface ReadingStats {
  readers: number;
  managedReaders: number;
  plans: number;
  logs: number;
  coverFiles: number;
  coverBytes: number;
}

export interface InventoryStats {
  personalSpaces: number;
  familySpaces: number;
  items: number;
  photoFiles: number;
  photoBytes: number;
}

/** 账号所在的收纳家庭（v3.2.9，不含物品内容）。 */
export interface UserFamilyInfo {
  spaceId: string;
  name: string;
  role: string;
  memberCount: number;
}

export interface UserDataSummary {
  taskCount: number;
  completedTaskCount: number;
  recurringCount: number;
  pausedRecurringCount: number;
  recordCount: number;
  trashTaskCount: number;
  trashRecurringCount: number;
  trashRecordCount: number;
  lastUpdatedAt: string | null;
  syncSeq: number;
  inventoryFamilies?: UserFamilyInfo[];
}

export interface TaskRow {
  id: string;
  description: string;
  type: string;
  status: string;
  createdAt: string;
  completedAt: string | null;
  reminderTime: string | null;
  updatedAt: string | null;
  deletedAt: string | null;
  stickyContent: string;
  stickyPosX: number;
  stickyPosY: number;
  stickyIsOpen: boolean;
  stickyWidth: number;
  stickyHeight: number;
  tags: string;
  priority: number;
  dueAt: string | null;
  stickyColor: string;
  sortOrder: number | null;
  project: string;
  urgent: boolean;
}

export interface RecurringRow {
  id: string;
  description: string;
  type: string;
  status: string;
  createdAt: string;
  completedAt: string | null;
  intervalMinutes: number;
  lastTriggered: string | null;
  nextTrigger: string;
  isPaused: boolean;
  startTime: string | null;
  endTime: string | null;
  updatedAt: string | null;
  deletedAt: string | null;
  repeatMode: string;
  scheduleTime: string | null;
  scheduleWeekday: number | null;
  scheduleDay: number | null;
  cronExpression: string | null;
  scheduleWeekdays: number | null;
  tags: string;
  endsOn: string | null;
  remainingCount: number | null;
  tempTrigger: string | null;
  tempReplaces: string | null;
  /** v3.2.0：新重复规则的附加参数（JSON 文本，服务端原样存放）；旧服务端不返回。 */
  repeatOptions?: string | null;
}

export interface RecordRow {
  id: string;
  reminderId: string;
  description: string;
  type: string;
  triggerTime: string;
  closeTime: string | null;
  action: string;
  updatedAt: string | null;
  deletedAt: string | null;
}

export interface TaskPatch {
  expectedUpdatedAt?: string | null;
  description?: string;
  completed?: boolean;
  reminderTime?: string;
  dueAt?: string;
  tags?: string[];
  project?: string;
  priority?: number;
  urgent?: boolean;
  stickyColor?: string;
  stickyContent?: string;
}

export interface RecurringPatch {
  expectedUpdatedAt?: string | null;
  description?: string;
  tags?: string[];
  isPaused?: boolean;
}

export type DataBatchAction = "complete" | "uncomplete" | "pause" | "resume" | "delete" | "restore" | "purge";

export interface DataBatchResponse {
  affected: number;
  serverSeq: number;
}

export interface AuditLogEntry {
  id: number;
  actorUserId: string | null;
  actorUsername: string;
  action: string;
  targetType: string;
  targetUserId: string | null;
  targetUsername: string | null;
  targetId: string | null;
  summary: unknown;
  ip: string;
  userAgent: string;
  createdAt: string;
}

export interface ReleaseSummary {
  id: string;
  version: string;
  platform: string;
  fileName: string;
  fileSize: number;
  sha256: string;
  notes: string;
  publishedAt: string;
  downloadUrl: string;
  isPublished: boolean;
  isLatestPublished: boolean;
  downloadCount: number;
}

export interface ApiErrorBody {
  code: string;
  message: string;
}

// ---------- 在线聊天（v3.2.5 后台聊天页，与 task_reminder_core::chat 一致） ----------
export type ChatConversationKind = "direct" | "group" | "channel" | "transfer";
export type ChatMessageType = "text" | "system" | "image" | "file";

/** 图片 / 文件消息的附件（v3.2.6）。 */
export interface ChatAttachment {
  id: string;
  name: string;
  size: number;
  mime: string;
  sha256: string;
  thumbnailSha256?: string | null;
  available: boolean;
}

/** 后台“聊天文件”（v3.2.6）。 */
export interface AdminChatFile {
  id: string;
  name: string;
  size: number;
  mime: string;
  kind: "image" | "file";
  sha256: string;
  uploadedBy: string | null;
  uploaderName: string | null;
  createdAt: string;
  lastUploadedAt: string;
  refCount: number;
  lastReferencedAt: string | null;
}

export interface AdminChatFileStats {
  totalCount: number;
  totalBytes: number;
  imageCount: number;
  /** v3.2.7：图片占用；旧服务端不返回。 */
  imageBytes?: number;
  /** v3.2.7：近 7 天上传的文件数与大小。 */
  recentCount?: number;
  recentBytes?: number;
  /** v3.2.7：最近一次上传时间。 */
  lastUploadedAt?: string | null;
  orphanCount: number;
  orphanBytes: number;
  cleanableCount: number;
  cleanableBytes: number;
  imageMaxBytes: number;
  fileMaxBytes: number;
}

export interface ChatFileDeleteResponse {
  deletedCount: number;
  freedBytes: number;
}

export interface ChatContact {
  id: string;
  username: string;
  nickname: string;
  online: boolean;
  lastActiveAt: string | null;
}

export interface ChatReplyPreview {
  id: number;
  senderId: string | null;
  senderName: string;
  content: string;
  recalled: boolean;
}

export interface ChatMessage {
  id: number;
  conversationId: string;
  senderId: string | null;
  senderName: string;
  msgType: ChatMessageType;
  content: string;
  replyToId: number | null;
  replyTo: ChatReplyPreview | null;
  clientMsgId: string | null;
  createdAt: string;
  recalledAt: string | null;
  recalledBy: string | null;
  attachment?: ChatAttachment | null;
}

export interface ChatConversation {
  id: string;
  kind: ChatConversationKind;
  name: string;
  ownerId: string | null;
  peer: ChatContact | null;
  memberCount: number;
  lastMessage: ChatMessage | null;
  lastMessageAt: string | null;
  unreadCount: number;
  lastReadMsgId: number;
  muted: boolean;
  myRole: "owner" | "member";
  createdAt: string;
}

export interface ChatMessagePage {
  messages: ChatMessage[];
  hasMore: boolean;
  hasNewer?: boolean;
}

export interface HealthInfo {
  status: string;
  version: string;
  chatEnabled?: boolean;
  chatFeatures?: string[];
  /** v3.2.6：聊天图片与文件的大小上限。 */
  chatFileLimits?: { imageMaxBytes: number; fileMaxBytes: number };
  /** v3.2.7：认证能力（`auth.qr` = 扫码登录）。 */
  authFeatures?: string[];
}

/** 聊天上传或秒传后的文件（v3.2.6）。 */
export interface ChatUploadedFile {
  id: string;
  name: string;
  size: number;
  mime: string;
  kind: "image" | "file";
  sha256: string;
  deduplicated: boolean;
}

/** 扫码登录（v3.2.7）。 */
export type QrLoginStatus = "pending" | "scanned" | "confirmed" | "cancelled" | "expired";

export interface QrLoginCreateResponse {
  sessionId: string;
  pollToken: string;
  code: string;
  qrContent: string;
  expiresAt: string;
  expiresInSeconds: number;
}

export interface QrLoginPollResponse {
  status: QrLoginStatus;
  expiresAt?: string | null;
  scannerName?: string | null;
  auth?: AuthTokenResponse | null;
}

/** SSE `event: chat` 的载荷（只列出后台页用到的字段）。 */
export type ChatEvent =
  | { type: "message_created"; conversationId: string; message: ChatMessage }
  | { type: "message_recalled"; conversationId: string; messageId: number; recalledBy: string; recalledAt: string }
  | { type: "conversation_updated"; conversationId: string; change: string }
  | { type: "conversation_read"; conversationId: string; userId: string; lastReadMsgId: number }
  | { type: "presence_changed"; userId: string; online: boolean }
  | { type: "messages_hidden"; conversationId: string; messageIds: number[]; forEveryone?: boolean }
  | { type: "conversation_cleared"; conversationId: string; clearedBeforeId: number };

// ---------- 工作台应用（v3.2.8） ----------
export interface AdminWorkbenchApp {
  key: string;
  kind: string;
  name: string;
  description: string;
  keywords: string[];
  category: string;
  icon: string;
  color: string;
  sortOrder: number;
  featured: boolean;
  minClientVersion: string | null;
  published: boolean;
  /** 是否在当前服务端版本的内置清单中。 */
  builtin: boolean;
  updatedAt: string;
  updatedBy: string | null;
}

export interface AdminWorkbenchAppPatch {
  name?: string;
  description?: string;
  keywords?: string[];
  category?: string;
  icon?: string;
  color?: string;
  sortOrder?: number;
  featured?: boolean;
  published?: boolean;
  /** 空字符串表示清除。 */
  minClientVersion?: string;
  expectedUpdatedAt?: string;
}

export interface AdminWorkbenchCategory {
  key: string;
  name: string;
  sortOrder: number;
  appCount: number;
}

export interface AdminWorkbenchStatusResponse {
  changed: number;
  catalogVersion: number;
}
