export type TaskStatus = "PENDING" | "COMPLETED";
export type TaskType = "ONE_TIME" | "RECURRING";
export type ReminderType = "TASK" | "RECURRING" | "FAMILY";
export type UserAction = "DISMISSED" | "SNOOZED" | "COMPLETED" | "PENDING";
export type RecurringMode =
  | "INTERVAL_RANGE"
  | "DAILY"
  | "WORKDAY"
  | "WEEKLY"
  | "MONTHLY"
  | "MONTHLY_LAST_DAY"
  | "MONTHLY_LAST_WORKDAY"
  | "YEARLY"
  | "LUNAR_YEARLY"
  | "EVERY_N_WEEKS"
  | "EVERY_N_MONTHS"
  | "CRON";

/**
 * 循环提醒的附加参数（v3.2.0，`repeatOptions`）。日、时间、周几仍在 scheduleDay / scheduleTime /
 * scheduleWeekdays。整个对象原样保存，不认识的键（更新版本加入的参数）要原样带回。
 */
export interface RepeatOptions {
  /** 月（1–12）：每年（公历 / 农历）。 */
  month?: number;
  /** 目标为农历闰月。 */
  leap?: boolean;
  /** 农历闰月也提醒。 */
  includeLeap?: boolean;
  /** 间隔：每隔几周 / 每隔几个月。 */
  interval?: number;
  /** 起始周的周一（YYYY-MM-DD）或起始月（YYYY-MM）。 */
  anchor?: string;
  /** 仅法定工作日生效（v3.2.3）：落在非工作日的那一次跳过。 */
  workdayOnly?: boolean;
  /** 休息时段（v3.2.19）：区间间隔模式在这些时段内不提醒。 */
  restPeriods?: RestPeriod[];
  [key: string]: unknown;
}

/** 一段休息时间（HH:mm），含开始、不含结束；结束早于开始表示跨午夜。 */
export interface RestPeriod {
  start: string;
  end: string;
}

export type AppMode = "local" | "cloud";
export type UserRole = "admin" | "user";
export type CloudSyncState = "local" | "connected" | "syncing" | "offline" | "auth_required";

export interface Task {
  id: string;
  description: string;
  stickyContent?: string | null;
  type: TaskType;
  status: TaskStatus;
  createdAt: string;
  completedAt?: string | null;
  reminderTime?: string | null;
  updatedAt?: string | null;
  deletedAt?: string | null;
  /** 标签（已去重、不含 #）。 */
  tags?: string[];
  /** 优先级：0 无、1 低、2 中、3 高。 */
  priority?: number;
  /** 截止时间（v2.1）；提醒时间仍是 reminderTime（= 截止时间 - 提前量）。 */
  dueAt?: string | null;
  /** 便签颜色（v2.1），空为默认颜色。 */
  stickyColor?: string;
  /** 记事便签（v3.2.5）：不是待办，不进入便签集合、待办、今天与四象限。 */
  isNote?: boolean;
  /** 手动排序位置（v2.1），越小越靠前。 */
  sortOrder?: number | null;
  /** 项目（v2.2），空为未分组。 */
  project?: string;
  /** 加急（v2.2.5）。 */
  urgent?: boolean;
  /**
   * 多次提醒（v3.2.0）：截止时间前的各提醒点（分钟，降序，至少两个）。有值时 reminderTime 是
   * 下一个待触发的提醒点，由后端维护；为空时只有单一的 reminderTime。
   */
  reminderOffsets?: number[] | null;
}

export interface RecurringTask {
  id: string;
  description: string;
  type: TaskType;
  status: TaskStatus;
  createdAt: string;
  completedAt?: string | null;
  reminderTime?: string | null;
  updatedAt?: string | null;
  deletedAt?: string | null;
  intervalMinutes: number;
  lastTriggered?: string | null;
  nextTrigger: string;
  isPaused: boolean;
  startTime?: string | null;
  endTime?: string | null;
  repeatMode: RecurringMode;
  scheduleTime?: string | null;
  scheduleWeekday?: number | null;
  /** 每周多天位掩码：周一 = bit0 … 周日 = bit6。 */
  scheduleWeekdays?: number | null;
  scheduleDay?: number | null;
  cronExpression?: string | null;
  /** 标签（v2.1），与待办相同的规范化。 */
  tags?: string[];
  /** 结束日期（v2.2，YYYY-MM-DD，含当天）；空为不限。 */
  endsOn?: string | null;
  /** 剩余提醒次数（v2.2），每次触发减一，到 0 时结束；空为不限。 */
  remainingCount?: number | null;
  /** 临时提醒时间（v2.2.4）：到点提醒一次后清空，暂停时也提醒；空为没有。 */
  tempTrigger?: string | null;
  /** 临时提醒替代的那一次常规提醒的原定时间（v2.2.4）；空为不替代，只多提醒一次。 */
  tempReplaces?: string | null;
  /** 新重复规则的附加参数（v3.2.0）。 */
  repeatOptions?: RepeatOptions | null;
}

export interface ReminderRecord {
  id: string;
  reminderId: string;
  description: string;
  type: ReminderType;
  triggerTime: string;
  closeTime?: string | null;
  action: UserAction;
  updatedAt?: string | null;
  deletedAt?: string | null;
}

export interface StickyNote {
  taskId: string;
  title: string;
  noteType: "TASK" | "CUSTOM";
  content: string;
  posX: number;
  posY: number;
  width: number;
  height: number;
  isOpen: boolean;
  isPinned: boolean;
  createdAt: string;
  updatedAt: string;
  reminderTime?: string | null;
  /** 便签颜色（v2.1），空为默认颜色。 */
  color?: string;
  /** 截止时间（v3.2.5 起在便签窗口显示）。 */
  dueAt?: string | null;
  /** 记事便签（v3.2.5）。 */
  isNote?: boolean;
  /** 优先级 0–3（v3.2.7）。 */
  priority?: number;
  /** 加急（v3.2.7）。 */
  urgent?: boolean;
}

/** 便签管理列表的一行：便签加上窗口此刻是否可见。 */
export interface StickyNoteSummary extends StickyNote {
  visible: boolean;
  /** 家庭便签（v3.2.27）：`taskId` 为家庭日历的内容 ID，不是待办。 */
  family?: { spaceId: string; spaceName: string; occurrence: string | null; date: string | null };
}

export interface AppSettings {
  autoStartEnabled: boolean;
  soundEnabled: boolean;
  snoozeMinutes: number;
  stickyNoteEnabled: boolean;
  stickyNoteContent: string;
  stickyNoteWidth: number;
  stickyNoteHeight: number;
  stickyNoteX?: number | null;
  stickyNoteY?: number | null;
  stickyNoteOpacity: number;
  windowOpacity: number;
  deviceId: string;
  notificationTheme: "system" | "app" | "light" | "dark";
  quickAddEnabled: boolean;
  /** Tauri 加速键格式，如 CommandOrControl+Alt+N。 */
  quickAddShortcut: string;
  /** 勿扰时段（HH:mm，支持跨午夜）：期间提醒只记录不弹窗，结束后一次性弹出。 */
  quietHoursEnabled: boolean;
  quietHoursStart: string;
  quietHoursEnd: string;
  /** 弹出提醒时同时发送系统原生通知。 */
  nativeNotificationEnabled: boolean;
  /** 显示/隐藏全部便签的全局快捷键，为空表示不启用。 */
  stickyToggleShortcut: string;
  /** v3.2.6：显示/隐藏主窗口的全局快捷键，空字符串为不使用。 */
  mainWindowShortcut: string;
  /** v3.2.14：呼出聊天的全局快捷键，空字符串为不使用。 */
  chatShortcut: string;
  /** 截图的全局快捷键（v3.2.16），空字符串为不启用。 */
  screenshotShortcut: string;
  /** 拖动便签后贴边吸附（屏幕边缘与其他便签，仅 Windows）。 */
  stickySnapEnabled: boolean;
  /** 每天从项目仓库检查节假日数据更新（本机设置）。 */
  holidayAutoUpdate: boolean;
  autoUpdateEnabled: boolean;
  /** 已完成待办的保留天数：30（默认，另限最近 100 条）/ 90 / 365 / 0（永久），本机设置。 */
  completedRetentionDays: number;
  /** 每日自动备份保留的份数：7（默认）/ 14 / 30，本机设置。 */
  autoBackupKeep: number;
  /** 到点时在每块屏幕上播放的全屏注意效果（本机设置，仅 Windows）。 */
  attentionEffect: AttentionEffect;
  /** 全屏效果持续到提醒处理完；否则约 6 秒后淡出。 */
  attentionUntilHandled: boolean;
  /** 光晕强度：1 柔和 / 2 标准（默认）/ 3 较强 / 4 强烈 / 5 最强。 */
  attentionIntensity: number;
  /** 光晕颜色 `#rrggbb`，空字符串为默认。 */
  attentionColor: string;
  /** 提醒未处理时每隔几分钟再次提醒：0（不重复）/ 2 / 5 / 10。 */
  attentionRepeatMinutes: number;
  /** 最多再次提醒几次（v3.2.0），0 为不限。 */
  attentionRepeatLimit: number;
  /** 提醒弹窗大小的百分比（v3.2.19）：80–200，100 为默认大小。 */
  notificationScale: number;
  /** 提醒弹窗出现的屏幕：鼠标所在屏幕 / 主屏幕。 */
  notificationScreen: NotificationScreen;
  /** 凭据存放位置（只读）：keyring 为 Windows 凭据管理器，db 为本机数据库。 */
  secretStorage?: "db" | "keyring" | string;
  /** 当前运行模式：本地模式 / 云端模式。 */
  appMode: AppMode;
  /** 自定义服务端地址（空字符串为内置官方服务地址）。 */
  cloudServerUrl: string;
  cloudUserId: string;
  cloudUsername: string;
  cloudNickname: string;
  cloudUserRole: string;
  cloudMustChangePassword: boolean;
  lastMergedAccountId: string;
  lastMergedUsername: string;
}

export type AttentionEffect = "off" | "edge" | "banner";
export type NotificationScreen = "cursor" | "primary";

export interface UiStatePayload {
  uiScale: number;
  theme: string;
  windowOpacity: number;
  /** 便签透明度（v3.2.18 起独立于主窗口）。 */
  stickyNoteOpacity: number;
}

export interface CloudStatus {
  mode: AppMode;
  state: CloudSyncState | string;
  loggedIn: boolean;
  userId: string;
  username: string;
  nickname: string;
  role: UserRole | string;
  mustChangePassword: boolean;
  serverUrl: string;
  defaultServerUrl: string;
  pendingCount: number;
  lastSyncTime?: string | null;
  error?: string | null;
  /** 后台合并本地数据到云端的进度；未在合并时为空。 */
  merge?: CloudMergeProgress | null;
  /** 登录失效的原因与时间（v3.2.3）；已登录时为空。 */
  authLostReason?: string;
  /** 离线时下次自动重连的时间（Unix 毫秒，v3.2.4）。 */
  retryAt?: number | null;
}

export interface CloudMergeProgress {
  done: number;
  total: number;
}

export interface CloudMergeFinished {
  success: boolean;
  error?: string | null;
  mergeSummary?: SyncMergeSummary | null;
  status?: CloudStatus | null;
}

export interface CloudHealthResponse {
  status: string;
  version: string;
  schemaVersion: string;
  /** v3.1.1：服务端是否开启在线聊天；旧服务端不返回。 */
  chatEnabled?: boolean;
  /** v3.2.0：服务端支持的同步字段（见 `cloudMode.ts` 的 `SYNC_FEATURE_*`）；旧服务端不返回。 */
  syncFeatures?: string[];
  /** v3.2.7：服务端支持的认证能力（`auth.qr` = 扫码登录）；旧服务端不返回。 */
  authFeatures?: string[];
}

/** 扫码登录的二维码（v3.2.7）。 */
export interface QrLoginTicket {
  sessionId: string;
  qrContent: string;
  expiresAt: string;
  expiresInSeconds: number;
}

/** 扫码登录的一次轮询结果；确认后 `cloud` 为登录后的云端状态。 */
export interface QrLoginProgress {
  status: import("./qrLogin").QrLoginStatus;
  expiresAt?: string | null;
  scannerName?: string | null;
  cloud?: CloudStatus | null;
}

export interface CloudUserInfo {
  id: string;
  username: string;
  nickname: string;
  role: UserRole;
  enabled: boolean;
  mustChangePassword: boolean;
  lastLoginAt?: string | null;
  createdAt: string;
  /** v3.1.0 服务端：真实角色 key（含自定义角色）；旧字段 role 只区分 admin / user。 */
  roleKey?: string;
  /** v3.1.0 服务端：角色显示名。 */
  roleName?: string;
}

export interface AdminUserSummary extends CloudUserInfo {
  taskCount: number;
  recurringCount: number;
  recordCount: number;
  /** v3.1.0 服务端：在线设备数。 */
  activeSessionCount?: number;
}

export interface BusinessDataCounts {
  activeTasks: number;
  completedTasks: number;
  recurringTasks: number;
  reminderRecords: number;
}

export interface SyncMergeSummary {
  uploaded: number;
  updatedOnServer: number;
  serverWins: number;
  serverOnly: number;
}

export interface SwitchToCloudPreview {
  loggedIn: boolean;
  userId: string;
  username: string;
  nickname: string;
  localCounts: BusinessDataCounts;
  lastMergedAccountId: string;
  lastMergedUsername: string;
  crossAccountWarning: boolean;
}

export interface SwitchToCloudResult {
  status: CloudStatus;
  mergeSummary?: SyncMergeSummary | null;
}

export interface SwitchToLocalPreview {
  isOnline: boolean;
  pendingCount: number;
  cloudCounts: BusinessDataCounts;
  localCounts: BusinessDataCounts;
}

export interface SwitchToLocalResult {
  status: CloudStatus;
  merged: boolean;
}

export interface NotificationPayload {
  recordId: string;
  reminderId: string;
  reminderType: ReminderType;
  description: string;
  snoozeMinutes: number;
  /** 原定触发时间；明显早于弹出时间时视为“错过的提醒”。 */
  scheduledTime?: string | null;
  /** 弹出时是否播放提示音（入队时按设置决定，勿扰期间为 false）。 */
  sound?: boolean;
  /** 循环提醒的提前提醒（v3.2.0）：被提前的那一次的原定时间；普通提醒没有。 */
  advanceOf?: string | null;
  /** 每年类循环提醒这一次是第几周年（v3.2.0）。 */
  anniversary?: number | null;
  /** 待办多次提醒（v3.2.0）：第几个提醒点、共几个。 */
  pointIndex?: number | null;
  pointCount?: number | null;
  /** 循环提醒到点生成的便签待办（v3.2.8）。 */
  generatedTodo?: { taskId: string; dueAt: string } | null;
  /** 家庭日历的提醒（v3.2.27）。`startsAt` 为 `YYYY-MM-DDTHH:mm`，全天为 `YYYY-MM-DD`。 */
  family?: {
    spaceId: string;
    spaceName: string;
    kind: "event" | "todo";
    entryId: string;
    occurrence: string;
    startsAt: string;
    location: string;
  } | null;
}

export interface TrashPayload {
  tasks: Task[];
  recurringTasks: RecurringTask[];
  /** 墓碑保留天数：超过后自动永久删除。 */
  retentionDays: number;
}

export interface RecurringPreview {
  taskId: string;
  /** 预估的触发时间（本地时间），按先后排列；含临时提醒，不含被它替代的那一次。 */
  times: string[];
  /** 其中的临时提醒（v2.2.4）。 */
  tempTime?: string | null;
  /** 还没到的提前提醒（v3.2.0），不在 times 中。 */
  advanceTime?: string | null;
}

/** 待办清单便签（v2.2.4）的窗口状态，本机设置。 */
export interface TodoStickyState {
  open: boolean;
  x?: number | null;
  y?: number | null;
  width: number;
  height: number;
  /** 锚定：置顶（v2.2.6 起不再锁定位置）。 */
  pinned: boolean;
  /** 清单颜色（v2.2.5），取值同便签颜色，空为默认颜色。 */
  color?: string;
  /** 不显示家庭待办（v3.2.27）。 */
  hideFamily?: boolean;
}

export interface ExportResult {
  path: string;
  /** 导出日历时无法表达而跳过的循环提醒数量。 */
  skipped: number;
}

export interface ImportSummary {
  inserted: number;
  updated: number;
  skipped: number;
}

export interface BackupInfo {
  name: string;
  size: number;
  createdAt: string;
}

export interface BackupListPayload {
  dir: string;
  backups: BackupInfo[];
}

/** 待办批量操作（与后端 `TaskBatchPayload` 对应）。 */
export type TaskBatchPayload =
  | { action: "complete" }
  | { action: "delete" }
  | { action: "addTags"; tags: string[] }
  | { action: "setPriority"; priority: number }
  | { action: "setProject"; project: string }
  | { action: "setReminder"; reminderTime: string | null };


export interface ReleaseInfo {
  id: string;
  version: string;
  platform: string;
  fileName: string;
  fileSize: number;
  sha256: string;
  notes: string;
  publishedAt: string;
  downloadUrl: string;
}

export interface AdminReleaseSummary extends ReleaseInfo {
  isPublished: boolean;
  isLatestPublished: boolean;
  downloadCount: number;
}

export interface PickedReleaseFile {
  path: string;
  fileName: string;
  fileSize: number;
  guessedVersion: string | null;
}

export type ReleaseUpload = {
  filePath: string;
  version: string;
  platform: string;
  notes: string;
  isPublished: boolean;
  overwrite: boolean;
};

export type ReleaseUploadProgress = { uploadedBytes: number; totalBytes: number };

export type UpdaterPhase =
  | "idle" | "checking" | "available" | "downloading"
  | "verifying" | "ready" | "installing" | "error";

export interface UpdaterSnapshot {
  revision: number;
  phase: UpdaterPhase;
  release: ReleaseInfo | null;
  currentVersion: string;
  platformSupported: boolean;
  serverUrl: string;
  secureTransport: boolean;
  lastCheckAt: string | null;
  downloadedBytes: number;
  error: string | null;
}

// ---------- 在线聊天（v3.1.1，对应 crates/core/src/chat.rs） ----------

/** `transfer` 为文件传输助手（v3.2.21），只有本人一个成员。 */
export type ChatConversationKind = "direct" | "group" | "channel" | "transfer" | "unknown";

export type ChatMessageType = "text" | "system" | "image" | "file" | "call" | "unknown";

/** 通话结果（v3.2.17）。 */
export type ChatCallResult = "completed" | "declined" | "cancelled" | "missed";

export interface ChatCallRecord {
  result: ChatCallResult;
  durationSeconds: number;
}

/** 图片 / 文件消息的附件（v3.2.6）。 */
export interface ChatAttachment {
  id: string;
  name: string;
  size: number;
  mime: string;
  sha256: string;
  thumbnailSha256?: string | null;
  /** 文件已被后台清理时为 false。 */
  available: boolean;
}

/** 上传或秒传后的文件（v3.2.6）。 */
export interface ChatUploadedFile {
  id: string;
  name: string;
  size: number;
  mime: string;
  kind: "image" | "file";
  sha256: string;
  deduplicated: boolean;
}

/** 选择或拖入的本机文件（v3.2.6）。 */
export interface PickedChatFile {
  path: string;
  name: string;
  size: number;
}

export interface ChatFileLimits {
  imageMaxBytes: number;
  fileMaxBytes: number;
}

export type ChatMemberRole = "owner" | "member";

export interface ChatContact {
  id: string;
  username: string;
  nickname: string;
  online: boolean;
  lastActiveAt?: string | null;
  /** v3.2.16：头像的 SHA-256，没有设置时为空。 */
  avatar?: string | null;
}

export interface ChatMember {
  userId: string;
  username: string;
  nickname: string;
  role: ChatMemberRole;
  online: boolean;
  enabled: boolean;
  avatar?: string | null;
}

export interface ChatReplyPreview {
  id: number;
  senderId?: string | null;
  senderName: string;
  content: string;
  recalled: boolean;
}

export interface ChatMessage {
  id: number;
  conversationId: string;
  /** 账号被删除后为空。 */
  senderId?: string | null;
  senderName: string;
  msgType: ChatMessageType;
  content: string;
  replyToId?: number | null;
  replyTo?: ChatReplyPreview | null;
  clientMsgId?: string | null;
  /** UTC 时间（RFC 3339）。 */
  createdAt: string;
  recalledAt?: string | null;
  recalledBy?: string | null;
  /** v3.2.6：图片 / 文件消息的附件，撤回后为空。 */
  attachment?: ChatAttachment | null;
  /** v3.2.17：通话记录的结果。 */
  call?: ChatCallRecord | null;
}

/** 会话内置顶的一条消息（v3.2.17）。 */
export interface ChatPinnedMessage {
  message: ChatMessage;
  pinnedBy?: string | null;
  pinnedByName: string;
  pinnedAt: string;
  canUnpin: boolean;
}

/** 收藏的一条消息（v3.2.17），内容是收藏时的快照。 */
export interface ChatFavorite {
  id: number;
  messageId: number;
  conversationId: string;
  conversationKind: ChatConversationKind;
  conversationName: string;
  senderId?: string | null;
  senderName: string;
  msgType: ChatMessageType;
  content: string;
  attachment?: ChatAttachment | null;
  messageAt: string;
  favoritedAt: string;
}

export interface ChatFavoritePage {
  items: ChatFavorite[];
  hasMore: boolean;
}

/** 图片或文件从哪里取：会话里的消息，或本人的收藏（v3.2.17）。 */
export type ChatFileSource =
  | { conversationId: string; messageId: number }
  | { favoriteId: number }
  /** 微盘（v3.2.18）：`driveKey` 为 `personal` 或会话 ID。 */
  | { driveKey: string; nodeId: string }
  /** 别人分享的链接（v3.2.23）：`token` 为输对提取码后拿到的访问令牌。 */
  | { shareCode: string; nodeId: string; token: string };

/** 一通语音通话（v3.2.17）。 */
export interface ChatCall {
  id: string;
  conversationId: string;
  callerId: string;
  callerName: string;
  callerAvatar?: string | null;
  calleeId: string;
  calleeName: string;
  calleeAvatar?: string | null;
  state: "ringing" | "active" | "ended";
  ringSeconds: number;
}

export interface ChatCallSession {
  call: ChatCall;
  iceServers: { urls: string[]; username?: string; credential?: string }[];
}

/** 通话窗口收到的事件（v3.2.17）。 */
export type ChatCallEvent =
  | { type: "call_accepted"; callId: string }
  | { type: "call_signal"; callId: string; kind: string; data: string }
  | { type: "call_ended"; callId: string; result: ChatCallResult; durationSeconds: number };

export interface ChatConversation {
  id: string;
  kind: ChatConversationKind;
  name: string;
  ownerId?: string | null;
  peer?: ChatContact | null;
  memberCount: number;
  lastMessage?: ChatMessage | null;
  lastMessageAt?: string | null;
  unreadCount: number;
  lastReadMsgId: number;
  muted: boolean;
  myRole: ChatMemberRole;
  createdAt: string;
  /** v3.2.16：群头像；私聊看 `peer.avatar`。 */
  avatar?: string | null;
  /** v3.2.17：本人在会话列表里置顶的时间，没有置顶时为空。 */
  pinnedAt?: string | null;
}

export interface ChatConversationDetail {
  conversation: ChatConversation;
  members: ChatMember[];
}

export interface ChatMessagePage {
  messages: ChatMessage[];
  hasMore: boolean;
  /** v3.2.4：按 `aroundId` 取上下文时，后面是否还有更新的消息。 */
  hasNewer?: boolean;
}

/** v3.2.4：历史消息搜索结果，最新的在前。 */
export interface ChatSearchPage {
  messages: ChatMessage[];
  hasMore: boolean;
}

/** 服务端的聊天能力（v3.2.4）。 */
export interface ChatServerInfo {
  enabled: boolean;
  /** `chat.hide`（删除、清空）、`chat.delete_for_everyone`（同时从对方的记录中删除）、`chat.search`（历史搜索与上下文定位）、`chat.files`、`chat.typing`、`chat.avatars`，v3.2.17 起另有置顶、收藏与通话。 */
  features: string[];
  /** v3.2.6：图片与文件的大小上限；旧服务端为空。 */
  fileLimits?: ChatFileLimits | null;
}

/** 聊天“新消息”卡片中的一个会话（v3.2.4）。 */
export interface ChatDigestItem {
  conversationId: string;
  name: string;
  kind: ChatConversationKind;
  count: number;
  preview: string;
  /** 最后一条消息的 ID。 */
  messageId: number;
  /** v3.2.16：最后一条是图片时的附件，用来显示缩略图。 */
  image?: ChatAttachment | null;
}

export interface ChatDigestView {
  items: ChatDigestItem[];
  totalMessages: number;
  totalConversations: number;
  /** 是否显示“新消息”卡片。 */
  popup: boolean;
}

export interface ChatReadState {
  conversationId: string;
  lastReadMsgId: number;
  unreadCount: number;
}

export interface ChatPreferences {
  notificationEnabled: boolean;
  soundEnabled: boolean;
  /** 弹出提醒与系统通知里显示消息内容（v3.2.19），默认只提示有新消息。 */
  showContent: boolean;
  /** 从新消息提醒打开聊天时用主窗口（v3.2.21），默认打开独立聊天窗口。 */
  openInMain: boolean;
}

export type ChatConversationChange =
  | "created"
  | "renamed"
  | "members_changed"
  | "removed"
  | "dissolved"
  | "preferences"
  | "avatar_changed"
  | "unknown";

export type ChatEvent =
  | {
      type: "message_created";
      conversationId: string;
      conversationKind: ChatConversationKind;
      conversationName: string;
      muted: boolean;
      message: ChatMessage;
    }
  | { type: "message_recalled"; conversationId: string; messageId: number; recalledBy: string; recalledAt: string }
  | { type: "conversation_updated"; conversationId: string; change: ChatConversationChange }
  | { type: "conversation_read"; conversationId: string; userId: string; lastReadMsgId: number }
  | { type: "presence_changed"; userId: string; online: boolean }
  | { type: "messages_hidden"; conversationId: string; messageIds: number[]; forEveryone?: boolean }
  | { type: "conversation_cleared"; conversationId: string; clearedBeforeId: number }
  | { type: "typing"; conversationId: string; userId: string; userName: string }
  | { type: "user_avatar_changed"; userId: string; avatar?: string | null }
  | { type: "pins_changed"; conversationId: string }
  | { type: "favorites_changed"; messageId: number; favorited: boolean };

/** 计时记录（v3.2.2）：一个已结束的番茄钟专注段或正计时。 */
export type TimeSessionKind = "POMODORO" | "STOPWATCH" | string;

export interface TimeSession {
  id: string;
  taskId?: string | null;
  /** 开始时待办标题的快照；未关联待办时为说明（可为空）。 */
  description: string;
  kind: TimeSessionKind;
  startedAt: string;
  endedAt: string;
  /** 实际计时秒数（不含暂停）。 */
  durationSeconds: number;
  /** 番茄钟的计划秒数；正计时为空。 */
  plannedSeconds?: number | null;
  /** 番茄是否完整结束（中途停止为 false）。 */
  completed: boolean;
  updatedAt?: string | null;
  deletedAt?: string | null;
}

export type FocusPhase = "idle" | "focus" | "short_break" | "long_break" | "stopwatch";
export type FocusMode = "pomodoro" | "stopwatch";
export type FocusStatus = "idle" | "running" | "paused" | "waiting";

export interface FocusPrefs {
  focusMinutes: number;
  shortBreakMinutes: number;
  longBreakMinutes: number;
  longBreakEvery: number;
  autoStartBreak: boolean;
  autoStartFocus: boolean;
  /** 正计时连续多少分钟提醒休息，0 为关闭。 */
  restReminderMinutes: number;
  breakEffect: boolean;
  notify: boolean;
}

export interface FocusState {
  phase: FocusPhase;
  taskId?: string | null;
  description: string;
  startedAt?: string | null;
  runningSince?: string | null;
  elapsedBefore: number;
  targetSeconds: number;
  cycleCount: number;
  restNudges: number;
  heartbeat?: string | null;
}

/** 后端计时快照（`focus-status` 事件与各计时命令的返回值）。 */
export interface FocusSnapshot {
  state: FocusState;
  prefs: FocusPrefs;
  status: FocusStatus;
  elapsedSeconds: number;
  remainingSeconds?: number | null;
}

export interface ReviewPrefs {
  onFirstOpen: boolean;
  weekly: boolean;
  /** 下班时间 HH:MM，空为不设置。 */
  offworkTime: string;
  workdaysOnly: boolean;
}

export interface ReviewState {
  /** 看过的最近一天的回顾（YYYY-MM-DD）。 */
  daily: string;
  /** 看过的最近一周回顾的周一（YYYY-MM-DD）。 */
  weekly: string;
}

export interface ReviewStatus {
  prefs: ReviewPrefs;
  state: ReviewState;
  todayIsWorkday: boolean;
  today: string;
}

/** 本地接口（v3.2.3）的本机设置。 */
export interface LocalApiConfig {
  enabled: boolean;
  port: number;
  /** 允许新建、修改、完成（关闭后只读）。 */
  allowWrite: boolean;
  /** 允许删除（删除只进回收站）。 */
  allowDelete: boolean;
  /** 物品管理的访问范围（v3.2.10）：none 不允许、personal 仅个人空间、all 个人空间和家庭。 */
  inventoryScope: LocalApiInventoryScope;
  /** 阅读成长的访问范围（v3.2.15）：none 不允许、self 仅我自己、all 我管理的全部读者。 */
  readingScope: LocalApiReadingScope;
  /** 家庭日历的访问范围（v3.2.27）：none 不允许、all 所在的全部家庭。 */
  familyScope: LocalApiFamilyScope;
}

export type LocalApiInventoryScope = "none" | "personal" | "all";
export type LocalApiFamilyScope = "none" | "all";
export type LocalApiReadingScope = "none" | "self" | "all";

export interface LocalApiStatus extends LocalApiConfig {
  running: boolean;
  /** 无法启动的原因（如端口被占用）。 */
  error?: string | null;
  baseUrl: string;
  mcpUrl: string;
  hasToken: boolean;
}

/** 本地接口的一次调用（设置页“最近调用”）。 */
export interface LocalApiCall {
  time: string;
  /** MCP 客户端名称，REST 调用为 “REST”。 */
  client: string;
  tool: string;
  target: string;
  ok: boolean;
  error?: string | null;
}

/** 网络代理模式（v3.2.5）：跟随系统 / 不使用代理。 */
export type ProxyMode = "system" | "none";

export interface NetworkStatus {
  proxyMode: ProxyMode;
  /** 访问云端服务时实际使用的代理（如 `http://127.0.0.1:7890`），直连为 null。 */
  effectiveProxy: string | null;
  serverUrl: string;
}

// ---- 工作台（v3.2.8） ----
export interface WorkbenchCategory {
  key: string;
  name: string;
  sortOrder: number;
}

export interface WorkbenchAppInfo {
  key: string;
  /** 本版只有 builtin（代码随客户端发布）。 */
  kind: string;
  name: string;
  description: string;
  keywords: string[];
  category: string;
  icon: string;
  color: string;
  sortOrder: number;
  featured: boolean;
  minClientVersion?: string | null;
}

export interface WorkbenchCatalog {
  catalogVersion: number;
  categories: WorkbenchCategory[];
  apps: WorkbenchAppInfo[];
}

export interface WorkbenchCatalogResult {
  /** server：服务端下发；builtin：内置清单（本地模式或旧服务端）。 */
  source: "server" | "builtin";
  prefsSupported: boolean;
  catalog: WorkbenchCatalog;
}

export interface WorkbenchPrefs {
  favorites: string[];
  /** 为空表示从未保存过（此时 favorites 是推荐应用）。 */
  updatedAt?: string | null;
}
