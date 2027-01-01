import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isMac } from "./platform";
import type {
  LocalApiCall,
  NetworkStatus,
  ProxyMode,
  LocalApiConfig,
  LocalApiStatus,
  FocusMode,
  FocusPrefs,
  FocusSnapshot,
  ReviewPrefs,
  ReviewStatus,
  TimeSession,
  TaskBatchPayload,
  Task,
  RecurringTask,
  RecurringMode,
  RepeatOptions,
  ReminderRecord,
  StickyNote,
  StickyNoteSummary,
  AppSettings,
  CloudStatus,
  CloudHealthResponse,
  CloudUserInfo,
  AdminUserSummary,
  SwitchToCloudPreview,
  SwitchToCloudResult,
  SwitchToLocalPreview,
  SwitchToLocalResult,
  UserRole,
  NotificationPayload,
  UiStatePayload,
  TrashPayload,
  RecurringPreview,
  ExportResult,
  ImportSummary,
  BackupListPayload,
  AttentionEffect,
  NotificationScreen,
  TodoStickyState,
  UpdaterSnapshot,
  AdminReleaseSummary,
  PickedReleaseFile,
  ReleaseUpload,
  ChatCallEvent,
  ChatCallSession,
  ChatContact,
  ChatConversation,
  ChatConversationDetail,
  ChatFavorite,
  ChatFavoritePage,
  ChatFileSource,
  ChatMessage,
  ChatPinnedMessage,
  ChatUploadedFile,
  PickedChatFile,
  ChatMessagePage,
  ChatSearchPage,
  ChatServerInfo,
  ChatDigestView,
  ChatPreferences,
  ChatReadState,
  QrLoginProgress,
  QrLoginTicket,
} from "./types";
import type { QrLoginStatus } from "./qrLogin";
import type { WorkbenchCatalogResult, WorkbenchPrefs } from "./types";
import type {
  InventoryApiResponse,
  InventoryStatus,
  InventoryTodoResult,
  InventoryUploadedFile,
  TodoKind
} from "./workbench/apps/inventory/types";
import type { WorkbenchTarget } from "./workbench/attention";
import type { DriveStatus } from "./workbench/apps/drive/types";
import type {
  FamilyOccurrenceRow,
  FamilyState,
  FamilyStatus,
  FamilyStickyNote,
  FamilyStickyRow,
  FamilyStickyTodos
} from "./workbench/apps/family/types";
import type { ReadingStatus } from "./workbench/apps/reading/types";

/** 新建循环提醒、按草稿预览时提交的字段（见 `recurring.ts` 的 `buildRecurringPayload`）。 */
export interface RecurringPayload {
  description: string;
  intervalMinutes: number;
  startTime?: string | null;
  endTime?: string | null;
  repeatMode?: RecurringMode;
  scheduleTime?: string | null;
  scheduleWeekday?: number | null;
  scheduleWeekdays?: number | null;
  scheduleDay?: number | null;
  cronExpression?: string | null;
  tags?: string[];
  endsOn?: string | null;
  remainingCount?: number | null;
  /** 新重复规则的附加参数（v3.2.0）。 */
  repeatOptions?: RepeatOptions | null;
}

export const api = {
  /** `target` 为打开后要到达的位置（v3.2.26），只用于工作台应用。 */
  async openStandalone(appKey: string | null, conversationId: string | null = null, target?: WorkbenchTarget): Promise<void> {
    return invoke("open_standalone", { appKey, conversationId, target });
  },
  /** 当前独立窗口是否锚定（v3.2.21）。 */
  async standalonePinned(): Promise<boolean> {
    return invoke("standalone_pinned");
  },
  /** 锚定（置顶，仍可拖动）或取消，下次打开时保持。 */
  async setStandalonePinned(pinned: boolean): Promise<boolean> {
    return invoke("set_standalone_pinned", { pinned });
  },
  async getUpdaterStatus(): Promise<UpdaterSnapshot> {
    return invoke("get_updater_status");
  },
  async checkForUpdates(downloadIfAvailable = false): Promise<UpdaterSnapshot> {
    return invoke("check_for_updates", { downloadIfAvailable });
  },
  async downloadUpdate(): Promise<UpdaterSnapshot> {
    return invoke("download_update");
  },
  async cancelUpdateDownload(): Promise<UpdaterSnapshot> {
    return invoke("cancel_update_download");
  },
  async installReadyUpdate(releaseId: string): Promise<void> {
    return invoke("install_ready_update", { releaseId });
  },
  async acknowledgeUpdaterQuit(id: string, saved: boolean): Promise<void> {
    return invoke("acknowledge_updater_quit", { id, saved });
  },
  async adminListReleases(): Promise<AdminReleaseSummary[]> {
    return invoke("admin_list_releases");
  },
  async adminPickReleaseFile(): Promise<PickedReleaseFile | null> {
    return invoke("admin_pick_release_file");
  },
  async adminUploadRelease(upload: ReleaseUpload): Promise<AdminReleaseSummary> {
    return invoke("admin_upload_release", { upload });
  },
  async adminUpdateRelease(id: string, update: { notes?: string; isPublished?: boolean }): Promise<AdminReleaseSummary> {
    return invoke("admin_update_release", { id, update });
  },
  async adminDeleteRelease(id: string): Promise<void> {
    return invoke("admin_delete_release", { id });
  },
  async listActiveTasks(): Promise<Task[]> {
    return invoke("list_active_tasks");
  },
  async listCompletedTasks(): Promise<Task[]> {
    return invoke("list_completed_tasks");
  },
  async listRecurringTasks(): Promise<RecurringTask[]> {
    return invoke("list_recurring_tasks");
  },
  async listReminderRecords(): Promise<ReminderRecord[]> {
    return invoke("list_reminder_records");
  },
  async createTask(payload: {
    description: string;
    stickyContent?: string | null;
    tags?: string[];
    priority?: number;
    reminderTime?: string | null;
    dueAt?: string | null;
    project?: string;
    /** 多次提醒的提醒点（v3.2.0），需有截止时间；少于两个时按单次提醒。 */
    reminderOffsets?: number[];
  }): Promise<Task> {
    return invoke("create_task", { payload });
  },
  async updateTask(task: {
    id: string;
    description: string;
    stickyContent?: string | null;
    reminderTime?: string | null;
    tags?: string[];
    priority?: number;
    dueAt?: string | null;
    project?: string;
    /** 多次提醒的提醒点（v3.2.0）：省略时保留，null 或少于两个时改回单次提醒。只改时间的调用不要传。 */
    reminderOffsets?: number[] | null;
  }): Promise<void> {
    return invoke("update_task", { task });
  },
  async completeTask(id: string): Promise<void> {
    return invoke("complete_task", { id });
  },
  async uncompleteTask(id: string): Promise<void> {
    return invoke("uncomplete_task", { id });
  },
  async batchUpdateTasks(ids: string[], payload: TaskBatchPayload): Promise<number> {
    return invoke("batch_update_tasks", { ids, payload });
  },
  async renameTag(oldName: string, newName: string): Promise<number> {
    return invoke("rename_tag", { oldName, newName });
  },
  async removeTag(name: string): Promise<number> {
    return invoke("remove_tag", { name });
  },
  async renameProject(oldName: string, newName: string): Promise<number> {
    return invoke("rename_project", { oldName, newName });
  },
  async setStickyNoteColor(taskId: string, color: string): Promise<void> {
    return invoke("set_sticky_note_color", { taskId, color });
  },
  async setTaskOrder(orders: Array<{ id: string; sortOrder: number }>): Promise<number> {
    return invoke("set_task_order", { orders });
  },
  async setTaskUrgent(id: string, urgent: boolean): Promise<boolean> {
    return invoke("set_task_urgent", { id, urgent });
  },
  /** 只改优先级（v3.2.7，便签与便签集合），返回是否有改动。 */
  async setTaskPriority(id: string, priority: number): Promise<boolean> {
    return invoke("set_task_priority", { id, priority });
  },
  /** 转为记事便签或待办（v3.2.5），返回是否有改动。 */
  async setTaskNote(id: string, isNote: boolean): Promise<boolean> {
    return invoke("set_task_note", { id, isNote });
  },
  async deleteTask(id: string): Promise<void> {
    return invoke("delete_task", { id });
  },
  async createRecurringTask(payload: RecurringPayload): Promise<RecurringTask> {
    return invoke("create_recurring_task", { payload });
  },
  /** 按表单草稿预估接下来几次触发时间（v3.2.0）；规则无效时抛出原因。 */
  async previewRecurringRule(payload: RecurringPayload, count = 3): Promise<string[]> {
    return invoke("preview_recurring_rule", { payload, count });
  },
  /** 按表单草稿预估下一次提前提醒的时间（v3.2.22，避开非工作日时为挪过之后的那天）；没有提前提醒时为 null。 */
  async previewRecurringAdvance(payload: RecurringPayload): Promise<string | null> {
    return invoke("preview_recurring_advance", { payload });
  },
  async updateRecurringTask(task: RecurringTask): Promise<void> {
    return invoke("update_recurring_task", { task });
  },
  async pauseRecurringTask(id: string): Promise<void> {
    return invoke("pause_recurring_task", { id });
  },
  async resumeRecurringTask(id: string): Promise<void> {
    return invoke("resume_recurring_task", { id });
  },
  async setRecurringTempReminder(id: string, at: string | null, replaceNext: boolean): Promise<RecurringTask> {
    return invoke("set_recurring_temp_reminder", { id, at, replaceNext });
  },
  async previewRecurringTempTarget(id: string, at: string): Promise<string | null> {
    return invoke("preview_recurring_temp_target", { id, at });
  },
  async skipRecurringOccurrence(id: string): Promise<RecurringTask> {
    return invoke("skip_recurring_occurrence", { id });
  },
  async deleteRecurringTask(id: string): Promise<void> {
    return invoke("delete_recurring_task", { id });
  },
  async deleteReminderRecord(id: string): Promise<void> {
    return invoke("delete_reminder_record", { id });
  },
  async deleteReminderRecords(ids: string[]): Promise<void> {
    return invoke("delete_reminder_records", { ids });
  },
  async deleteReminderRecordsBefore(before: string): Promise<number> {
    return invoke("delete_reminder_records_before", { before });
  },
  async listTrash(): Promise<TrashPayload> {
    return invoke("list_trash");
  },
  async restoreTask(id: string): Promise<void> {
    return invoke("restore_task", { id });
  },
  async restoreRecurringTask(id: string): Promise<void> {
    return invoke("restore_recurring_task", { id });
  },
  async purgeTrash(payload: { taskIds: string[]; recurringIds: string[] }): Promise<void> {
    return invoke("purge_trash", { payload });
  },
  async previewRecurringTriggers(until: string, limit?: number): Promise<RecurringPreview[]> {
    return invoke("preview_recurring_triggers", { until, limit: limit ?? null });
  },
  async exportData(format: "json" | "markdown" | "ics"): Promise<ExportResult | null> {
    return invoke("export_data", { format });
  },
  async importData(): Promise<ImportSummary | null> {
    return invoke("import_data");
  },
  async listBackups(): Promise<BackupListPayload> {
    return invoke("list_backups");
  },
  async createBackupNow(): Promise<void> {
    return invoke("create_backup_now");
  },
  async openBackupDir(): Promise<void> {
    return invoke("open_backup_dir");
  },
  async restoreBackup(name: string): Promise<void> {
    return invoke("restore_backup", { name });
  },
  async getSettings(): Promise<AppSettings> {
    return invoke("get_settings");
  },
  async saveSettings(settings: AppSettings): Promise<void> {
    return invoke("save_settings", { settings });
  },
  async listStickyNoteSummaries(): Promise<StickyNoteSummary[]> {
    return invoke("list_sticky_note_summaries");
  },
  async showStickyNote(taskId: string): Promise<void> {
    return invoke("show_sticky_note", { taskId });
  },
  async getStickyNoteByWindowLabel(label: string): Promise<StickyNote | null> {
    return invoke("get_sticky_note_by_window_label", { label });
  },
  async getStickyNote(noteId: string): Promise<StickyNote | null> {
    return invoke("get_sticky_note", { noteId });
  },
  async getTodoStickyState(): Promise<TodoStickyState> {
    return invoke("get_todo_sticky_state");
  },
  async openTodoSticky(): Promise<TodoStickyState> {
    return invoke("open_todo_sticky");
  },
  async closeTodoSticky(): Promise<TodoStickyState> {
    return invoke("close_todo_sticky");
  },
  async setTodoStickyPinned(pinned: boolean): Promise<TodoStickyState> {
    return invoke("set_todo_sticky_pinned", { pinned });
  },
  /** 便签集合里是否显示家庭待办（v3.2.27）。 */
  async setTodoStickyFamily(visible: boolean): Promise<TodoStickyState> {
    return invoke("set_todo_sticky_family", { visible });
  },
  async setTodoStickyColor(color: string): Promise<TodoStickyState> {
    return invoke("set_todo_sticky_color", { color });
  },
  async openStickyNote(payload: {
    taskId: string;
    title?: string | null;
    defaultX?: number | null;
    defaultY?: number | null;
    focus?: boolean;
    besideWindow?: string;
  }): Promise<StickyNote> {
    return invoke("open_sticky_note", { payload });
  },
  async createStickyNote(payload: {
    title?: string | null;
    content?: string | null;
    width?: number | null;
    height?: number | null;
    defaultX?: number | null;
    defaultY?: number | null;
    besideWindow?: string;
    /** 新建记事便签（v3.2.5）；省略时从某张便签旁新建则沿用它的类型。 */
    isNote?: boolean;
  }): Promise<StickyNote> {
    return invoke("create_sticky_note", { payload });
  },
  async saveStickyNoteContent(payload: {
    taskId: string;
    content: string;
  }): Promise<void> {
    return invoke("save_sticky_note_content", { payload });
  },
  async updateStickyNoteTitle(payload: {
    taskId: string;
    title: string;
  }): Promise<void> {
    return invoke("update_sticky_note_title", { payload });
  },
  async updateStickyNoteReminder(payload: {
    taskId: string;
    reminderTime?: string | null;
  }): Promise<void> {
    return invoke("update_sticky_note_reminder", { payload });
  },
  /** 在便签上修改或清除截止时间（v3.2.5）。 */
  async updateStickyNoteDue(payload: { taskId: string; dueAt: string | null }): Promise<void> {
    return invoke("update_sticky_note_due", { payload });
  },
  async moveStickyNote(payload: {
    taskId: string;
    x: number;
    y: number;
  }): Promise<void> {
    return invoke("move_sticky_note", { payload });
  },
  async closeStickyNote(taskId: string): Promise<void> {
    return invoke("close_sticky_note", { taskId });
  },
  async closeStickyNoteByWindowLabel(label: string): Promise<void> {
    return invoke("close_sticky_note_by_window_label", { label });
  },
  async setStickyNotePinnedByWindowLabel(label: string, pinned: boolean): Promise<boolean> {
    return invoke("set_sticky_note_pinned_by_window_label", { label, pinned });
  },
  async getStickyNotePinnedByWindowLabel(label: string): Promise<boolean> {
    return invoke("get_sticky_note_pinned_by_window_label", { label });
  },
  async checkHolidayUpdates(): Promise<{ changed: boolean; years: number[] }> {
    return invoke("check_holiday_updates");
  },
  async setAutoStart(enabled: boolean): Promise<void> {
    return invoke("set_autostart", { enabled });
  },
  async acknowledgeNotification(payload: {
    recordId: string;
    action: string;
  }): Promise<NotificationPayload[]> {
    return invoke("ack_notification", { payload });
  },
  async acknowledgeAllNotifications(): Promise<void> {
    return invoke("ack_all_notifications");
  },
  async snoozeNotification(payload: {
    recordId: string;
    reminderId: string;
    reminderType: string;
    minutes: number;
    until?: string | null;
  }): Promise<NotificationPayload[]> {
    return invoke("snooze_notification", { payload });
  },
  async completeNotification(payload: {
    recordId: string;
    reminderId: string;
  }): Promise<NotificationPayload[]> {
    return invoke("complete_notification", { payload });
  },
  /** 在弹窗里完成家庭待办（v3.2.27）：连不上服务端时抛出原因，提醒保留。 */
  async completeFamilyNotification(recordId: string): Promise<NotificationPayload[]> {
    return invoke("complete_family_notification", { recordId });
  },
  async getHolidayYears(): Promise<number[]> {
    return invoke("get_holiday_years");
  },
  async quickAddTask(payload: {
    description: string;
    reminderTime?: string | null;
    tags?: string[];
    priority?: number;
    dueAt?: string | null;
    project?: string;
    /** 多次提醒的提醒点（v3.2.0）。 */
    reminderOffsets?: number[];
  }): Promise<Task> {
    return invoke("quick_add_task", { payload });
  },
  async applyQuickAddShortcut(): Promise<void> {
    return invoke("apply_quick_add_shortcut");
  },
  /** 按所选大小显示几秒提醒弹窗示例（v3.2.19）。 */
  async previewNotificationPopup(scale: number, screen: string): Promise<void> {
    return invoke("preview_notification_popup", { scale, screen });
  },
  async endNotificationPreview(): Promise<void> {
    return invoke("end_notification_preview");
  },
  async isNotificationPreviewing(): Promise<boolean> {
    return invoke("is_notification_previewing");
  },
  async previewAttention(payload: {
    effect: AttentionEffect;
    untilHandled: boolean;
    intensity: number;
    color: string;
    screen: NotificationScreen;
    theme: string;
  }): Promise<void> {
    return invoke("preview_attention", { payload });
  },
  async getNotificationQueue(): Promise<NotificationPayload[]> {
    return invoke("get_notification_queue");
  },
  async isDevMode(): Promise<boolean> {
    return invoke("is_dev_mode");
  },
  async emitUiStateChanged(uiScale: number, theme: string, windowOpacity: number, stickyNoteOpacity: number): Promise<void> {
    return invoke("emit_ui_state_changed", { uiScale, theme, windowOpacity, stickyNoteOpacity });
  },
  async getUiState(): Promise<UiStatePayload | null> {
    return invoke("get_ui_state");
  },

  // ---- v3.0.0 云端模式、认证、模式切换与管理员账号管理 ----

  async getCloudStatus(): Promise<CloudStatus> {
    return invoke("get_cloud_status");
  },
  async cloudTestConnection(serverUrl: string): Promise<CloudHealthResponse> {
    return invoke("cloud_test_connection", { serverUrl });
  },
  /** 扫码登录（v3.2.7）：申请二维码。 */
  async cloudQrLoginStart(serverUrl?: string): Promise<QrLoginTicket> {
    return invoke("cloud_qr_login_start", { serverUrl: serverUrl || null });
  },
  /** 扫码登录：长轮询一次（最长约 20 秒），确认后完成登录。 */
  async cloudQrLoginPoll(sessionId: string, knownStatus: QrLoginStatus | null): Promise<QrLoginProgress> {
    return invoke("cloud_qr_login_poll", { sessionId, knownStatus });
  },
  async cloudQrLoginCancel(sessionId: string): Promise<void> {
    return invoke("cloud_qr_login_cancel", { sessionId });
  },
  async cloudSetServerUrl(serverUrl: string): Promise<CloudStatus> {
    return invoke("cloud_set_server_url", { serverUrl });
  },
  async cloudLogin(payload: {
    serverUrl?: string;
    username: string;
    password: string;
  }): Promise<CloudStatus> {
    return invoke("cloud_login", { payload });
  },
  async cloudLogout(): Promise<CloudStatus> {
    return invoke("cloud_logout");
  },
  async cloudSyncNow(): Promise<CloudStatus> {
    return invoke("cloud_sync_now");
  },
  async cloudUpdateProfile(nickname: string): Promise<CloudUserInfo> {
    return invoke("cloud_update_profile", { nickname });
  },
  async cloudChangePassword(payload: {
    currentPassword: string;
    newPassword: string;
  }): Promise<CloudUserInfo> {
    return invoke("cloud_change_password", { payload });
  },
  async previewSwitchToCloud(): Promise<SwitchToCloudPreview> {
    return invoke("preview_switch_to_cloud");
  },
  /** 直接切换至云端模式（不合并本地数据）。 */
  async switchToCloud(): Promise<SwitchToCloudResult> {
    return invoke("switch_to_cloud");
  },
  /** 后台合并本地数据并切换至云端模式，立即返回；结束时后端发出 `cloud-merge-finished`。 */
  async startCloudMerge(): Promise<CloudStatus> {
    return invoke("start_cloud_merge");
  },
  async previewSwitchToLocal(): Promise<SwitchToLocalPreview> {
    return invoke("preview_switch_to_local");
  },
  async switchToLocal(mergeCloud: boolean): Promise<SwitchToLocalResult> {
    return invoke("switch_to_local", { mergeCloud });
  },
  async adminListUsers(): Promise<AdminUserSummary[]> {
    return invoke("admin_list_users");
  },
  async adminCreateUser(payload: {
    username: string;
    nickname: string;
    role: UserRole;
    password: string;
    mustChangePassword: boolean;
  }): Promise<AdminUserSummary> {
    return invoke("admin_create_user", { payload });
  },
  async adminUpdateUser(payload: {
    userId: string;
    nickname?: string;
    role?: UserRole;
    enabled?: boolean;
  }): Promise<AdminUserSummary> {
    return invoke("admin_update_user", { payload });
  },
  async adminResetPassword(payload: {
    userId: string;
    newPassword: string;
    mustChangePassword?: boolean;
  }): Promise<AdminUserSummary> {
    return invoke("admin_reset_password", { payload });
  },
  async adminDeleteUser(userId: string): Promise<void> {
    return invoke("admin_delete_user", { userId });
  },
  // ---------- 在线聊天（仅云端登录态） ----------
  /** 立即重连云端（v3.2.4）；`force` 为假时只在离线时重连。 */
  async cloudReconnect(force = true): Promise<CloudStatus> {
    return invoke("cloud_reconnect", { force });
  },
  /** 网络代理模式与访问云端时实际使用的代理（v3.2.5）。 */
  async getNetworkStatus(): Promise<NetworkStatus> {
    return invoke("get_network_status");
  },
  async setNetworkProxyMode(mode: ProxyMode): Promise<NetworkStatus> {
    return invoke("set_network_proxy_mode", { mode });
  },
  async chatCheckAvailability(): Promise<ChatServerInfo> {
    return invoke("chat_check_availability");
  },
  async chatListContacts(): Promise<ChatContact[]> {
    return invoke("chat_list_contacts");
  },
  async chatListConversations(): Promise<ChatConversation[]> {
    return invoke("chat_list_conversations");
  },
  async chatGetConversation(conversationId: string): Promise<ChatConversationDetail> {
    return invoke("chat_get_conversation", { conversationId });
  },
  async chatOpenDirect(peerUserId: string): Promise<ChatConversation> {
    return invoke("chat_open_direct", { payload: { peerUserId } });
  },
  async chatCreateGroup(name: string, memberIds: string[]): Promise<ChatConversation> {
    return invoke("chat_create_group", { payload: { name, memberIds } });
  },
  async chatUpdateConversation(
    conversationId: string,
    payload: { name?: string; muted?: boolean; pinned?: boolean }
  ): Promise<ChatConversation> {
    return invoke("chat_update_conversation", { conversationId, payload });
  },
  async chatAddMembers(conversationId: string, userIds: string[]): Promise<ChatConversationDetail> {
    return invoke("chat_add_members", { conversationId, payload: { userIds } });
  },
  async chatRemoveMember(conversationId: string, userId: string): Promise<void> {
    return invoke("chat_remove_member", { conversationId, userId });
  },
  async chatDissolveGroup(conversationId: string): Promise<void> {
    return invoke("chat_dissolve_group", { conversationId });
  },
  async chatListMessages(
    conversationId: string,
    cursor: { beforeId?: number; afterId?: number; aroundId?: number; limit?: number } = {}
  ): Promise<ChatMessagePage> {
    return invoke("chat_list_messages", { conversationId, ...cursor });
  },
  /** 历史消息搜索（v3.2.4），最新的在前。 */
  async chatSearchMessages(
    conversationId: string,
    keyword: string,
    cursor: { beforeId?: number; limit?: number } = {}
  ): Promise<ChatSearchPage> {
    return invoke("chat_search_messages", { conversationId, keyword, ...cursor });
  },
  /** 删除消息，只对自己（v3.2.4）。 */
  async chatHideMessages(
    conversationId: string,
    messageIds: number[],
    forEveryone = false
  ): Promise<{ conversationId: string; messageIds: number[] }> {
    return invoke("chat_hide_messages", { conversationId, payload: { messageIds, forEveryone } });
  },
  /** 清空聊天记录，只对自己（v3.2.4）。 */
  async chatClearConversation(conversationId: string): Promise<{ conversationId: string; clearedBeforeId: number }> {
    return invoke("chat_clear_conversation", { conversationId });
  },
  async chatAlertSnapshot(): Promise<ChatDigestView> {
    return invoke("chat_alert_snapshot");
  },
  async chatAlertOpen(conversationId: string | null = null): Promise<void> {
    return invoke("chat_alert_open", { conversationId });
  },
  async chatAlertDismiss(): Promise<void> {
    return invoke("chat_alert_dismiss");
  },
  async chatAlertMarkSeen(conversationId: string): Promise<void> {
    return invoke("chat_alert_mark_seen", { conversationId });
  },
  async chatSendMessage(
    conversationId: string,
    payload: {
      content: string;
      replyToId?: number | null;
      clientMsgId: string;
      /** v3.2.6：图片 / 文件消息。 */
      msgType?: "image" | "file";
      fileId?: string;
    }
  ): Promise<ChatMessage> {
    return invoke("chat_send_message", { conversationId, payload });
  },
  /** v3.2.6：选择要发送的图片或文件（可多选），取消时返回空列表。 */
  async chatPickFiles(imagesOnly: boolean): Promise<PickedChatFile[]> {
    return invoke("chat_pick_files", { imagesOnly });
  },
  /** 拖入聊天窗口的文件：补上大小、过滤掉目录。 */
  async chatInspectFiles(paths: string[]): Promise<PickedChatFile[]> {
    return invoke("chat_inspect_files", { paths });
  },
  async chatPreviewImage(path: string): Promise<ArrayBuffer> {
    return invoke("chat_preview_image", { path });
  },
  async chatUploadPath(path: string, uploadId: string): Promise<ChatUploadedFile> {
    return invoke("chat_upload_path", { path, uploadId });
  },
  /** 上传粘贴的图片（原始字节），文件名以 UTF-8 十六进制放在请求头。 */
  async chatUploadBytes(name: string, bytes: Uint8Array, uploadId: string): Promise<ChatUploadedFile> {
    const hexName = Array.from(new TextEncoder().encode(name), byte => byte.toString(16).padStart(2, "0")).join("");
    return invoke("chat_upload_bytes", bytes, { headers: { "x-file-name": hexName, "x-upload-id": uploadId } });
  },
  /** 消息、收藏或微盘里图片、文件的原始字节（先查本机缓存）。 */
  async chatFileBytes(source: ChatFileSource, sha256: string, thumbnail = false): Promise<ArrayBuffer> {
    return invoke("chat_file_bytes", { source, sha256, thumbnail });
  },
  /**
   * 另存消息、收藏或微盘里的文件；没有选位置或下载中被取消时返回 null。
   * 界面一律经 `useDownloads` 调用，`downloadId` 用于进度事件 `chat-download-progress` 与取消（v3.2.26）。
   */
  async chatSaveFile(source: ChatFileSource, sha256: string, name: string, downloadId: string): Promise<string | null> {
    return invoke("chat_save_file", { source, sha256, name, downloadId });
  },
  /** 取消下载；已经收完时返回 false。 */
  async chatCancelDownload(downloadId: string): Promise<boolean> {
    return invoke("chat_cancel_download", { downloadId });
  },
  /** v3.2.14：把图片原图复制到系统剪贴板。 */
  async chatCopyImage(source: ChatFileSource, sha256: string): Promise<void> {
    return invoke("chat_copy_image", { source, sha256 });
  },
  /** 隐藏当前窗口。Mac 上由后端处理：先退出全屏，并收起程序坞图标（v3.2.31）。 */
  async hideCurrentWindow(): Promise<void> {
    if (isMac) await invoke<void>("hide_window");
    else await getCurrentWindow().hide();
  },
  /** v3.2.18：在资源管理器中选中文件；本机没有时先存到下载目录。返回文件路径。 */
  async chatOpenFolder(source: ChatFileSource, sha256: string, name: string, downloadId: string): Promise<string | null> {
    return invoke("chat_open_folder", { source, sha256, name, downloadId });
  },
  /** v3.2.18：打开聊天并定位到某条消息（独立窗口里的微盘使用）。 */
  async chatLocateMessage(conversationId: string, messageId: number): Promise<void> {
    return invoke("chat_locate_message", { conversationId, messageId });
  },
  // ---------- 置顶与收藏（v3.2.17） ----------
  async chatListPins(conversationId: string): Promise<ChatPinnedMessage[]> {
    return invoke("chat_list_pins", { conversationId });
  },
  async chatSetPin(conversationId: string, messageId: number, pinned: boolean): Promise<void> {
    return invoke("chat_set_pin", { conversationId, messageId, pinned });
  },
  async chatListFavorites(
    query: { keyword?: string; kind?: "text" | "image" | "file"; beforeId?: number; limit?: number } = {}
  ): Promise<ChatFavoritePage> {
    return invoke("chat_list_favorites", { query });
  },
  async chatAddFavorite(conversationId: string, messageId: number): Promise<ChatFavorite> {
    return invoke("chat_add_favorite", { payload: { conversationId, messageId } });
  },
  async chatRemoveFavorite(favoriteId: number): Promise<void> {
    return invoke("chat_remove_favorite", { favoriteId });
  },
  // ---------- 语音通话（v3.2.17） ----------
  async callSupported(): Promise<boolean> {
    return invoke("call_supported");
  },
  /** 呼叫私聊会话的对方：打开通话窗口。 */
  async callStart(conversationId: string, peer: { name: string; avatar: string | null }): Promise<void> {
    return invoke("call_start", { conversationId, peer });
  },
  /** 以下只由通话窗口调用。返回窗口就绪前积压的事件。 */
  async callReady(): Promise<ChatCallEvent[]> {
    return invoke("call_ready");
  },
  async callDial(): Promise<ChatCallSession> {
    return invoke("call_dial");
  },
  async callAccept(): Promise<ChatCallSession> {
    return invoke("call_accept");
  },
  async callSignal(kind: string, data: string): Promise<void> {
    return invoke("call_signal", { payload: { kind, data } });
  },
  /** 心跳，返回 false 表示服务端已结束这通电话。 */
  async callPing(): Promise<boolean> {
    return invoke("call_ping");
  },
  async callHangUp(): Promise<void> {
    return invoke("call_hang_up");
  },
  async callClose(): Promise<void> {
    return invoke("call_close");
  },
  /** 本人头像（v3.2.16）。 */
  async chatMyAvatar(): Promise<{ avatar: string | null }> {
    return invoke("chat_my_avatar");
  },
  /** 设置头像：`conversationId` 为空时是本人头像，否则是群头像。 */
  async chatSetAvatar(bytes: Uint8Array, conversationId: string | null = null): Promise<{ avatar: string | null }> {
    return invoke("chat_set_avatar", bytes, conversationId ? { headers: { "x-conversation-id": conversationId } } : undefined);
  },
  async chatRemoveAvatar(conversationId: string | null = null): Promise<{ avatar: string | null }> {
    return invoke("chat_remove_avatar", { conversationId });
  },
  async chatAvatarBytes(sha256: string): Promise<ArrayBuffer> {
    return invoke("chat_avatar_bytes", { sha256 });
  },
  // ---------- 截图（v3.2.16） ----------
  async screenshotSupported(): Promise<boolean> {
    return invoke("screenshot_supported");
  },
  /** 从聊天窗口开始截图；完成后收到 `screenshot-finished`，再用 `screenshotTake` 取图。 */
  async screenshotStart(hideWindow: boolean): Promise<void> {
    return invoke("screenshot_start", { hideWindow });
  },
  /** 取走刚完成的截图（PNG），没有时长度为 0。 */
  async screenshotTake(): Promise<ArrayBuffer> {
    return invoke("screenshot_take");
  },
  /** 以下只由截图窗口调用。画面为 RGBA 原始像素。 */
  async screenshotFrame(): Promise<ArrayBuffer> {
    return invoke("screenshot_frame");
  },
  async screenshotReady(): Promise<void> {
    return invoke("screenshot_ready");
  },
  /** 写进诊断日志 `logs/screenshot.log`。 */
  async screenshotLog(message: string): Promise<void> {
    return invoke("screenshot_log", { message });
  },
  /** 本窗口出错：后端只放弃这块屏幕，全部失败才结束截图并提示。 */
  async screenshotFailed(message: string): Promise<void> {
    return invoke("screenshot_failed", { message });
  },
  async screenshotCancel(): Promise<void> {
    return invoke("screenshot_cancel");
  },
  async screenshotFinish(png: Uint8Array): Promise<void> {
    return invoke("screenshot_finish", png);
  },
  /** 取消保存时返回 null，截图继续。 */
  async screenshotSave(png: Uint8Array): Promise<string | null> {
    return invoke("screenshot_save", png);
  },
  /** 从当前选区开始滚动截图（v3.2.17），`rect` 为画面物理像素。 */
  async screenshotScrollStart(rect: { x: number; y: number; width: number; height: number }): Promise<void> {
    return invoke("screenshot_scroll_start", { rect });
  },
  /** 以下只由滚动截图面板调用。 */
  async screenshotScrollAuto(auto: boolean): Promise<void> {
    return invoke("screenshot_scroll_auto", { auto });
  },
  /** 已拼好部分末尾的缩略图：前 8 字节为小端的宽与高，其后是 RGBA。 */
  async screenshotScrollPreview(width: number, maxHeight: number): Promise<ArrayBuffer> {
    return invoke("screenshot_scroll_preview", { width, maxHeight });
  },
  async screenshotScrollFinish(): Promise<void> {
    return invoke("screenshot_scroll_finish");
  },
  async chatRevealFile(path: string): Promise<void> {
    return invoke("chat_reveal_file", { path });
  },
  /** v3.2.6：上报“正在输入”。 */
  async chatSendTyping(conversationId: string): Promise<void> {
    return invoke("chat_send_typing", { conversationId });
  },
  async chatRecallMessage(conversationId: string, messageId: number): Promise<ChatMessage> {
    return invoke("chat_recall_message", { conversationId, messageId });
  },
  async chatMarkRead(conversationId: string, lastReadMsgId: number): Promise<ChatReadState> {
    return invoke("chat_mark_read", { conversationId, payload: { lastReadMsgId } });
  },
  async chatGetPreferences(): Promise<ChatPreferences> {
    return invoke("chat_get_preferences");
  },
  async chatSetPreferences(preferences: ChatPreferences): Promise<void> {
    return invoke("chat_set_preferences", { preferences });
  },
  async chatSetActiveConversation(conversationId: string | null): Promise<void> {
    return invoke("chat_set_active_conversation", { conversationId });
  },
  async chatOpenLink(url: string): Promise<void> {
    return invoke("chat_open_link", { url });
  },
  /** 四象限拖动（v3.2.2）：同时写入优先级与加急。 */
  async setTaskQuadrant(id: string, priority: number, urgent: boolean): Promise<boolean> {
    return invoke("set_task_quadrant", { id, priority, urgent });
  },
  async getFocusState(): Promise<FocusSnapshot> {
    return invoke("get_focus_state");
  },
  /** 开始番茄钟或正计时；关联待办时以待办标题为准。正在进行的计时先结束并记录。 */
  async focusStart(payload: { mode: FocusMode; taskId?: string | null; description?: string }): Promise<FocusSnapshot> {
    return invoke("focus_start", { payload });
  },
  async focusPause(): Promise<FocusSnapshot> {
    return invoke("focus_pause");
  },
  async focusResume(): Promise<FocusSnapshot> {
    return invoke("focus_resume");
  },
  async focusStop(): Promise<FocusSnapshot> {
    return invoke("focus_stop");
  },
  async focusSkipBreak(): Promise<FocusSnapshot> {
    return invoke("focus_skip_break");
  },
  async saveFocusPrefs(prefs: FocusPrefs): Promise<FocusSnapshot> {
    return invoke("save_focus_prefs", { prefs });
  },
  async listTimeSessions(since?: string | null): Promise<TimeSession[]> {
    return invoke("list_time_sessions", { since: since ?? null });
  },
  async deleteTimeSession(id: string): Promise<boolean> {
    return invoke("delete_time_session", { id });
  },
  async getReviewStatus(): Promise<ReviewStatus> {
    return invoke("get_review_status");
  },
  async saveReviewPrefs(prefs: ReviewPrefs): Promise<ReviewStatus> {
    return invoke("save_review_prefs", { prefs });
  },
  /** 记下看过的回顾：scope 为 day / week，key 为那一天或那一周周一的 YYYY-MM-DD。 */
  async markReviewShown(scope: "day" | "week", key: string): Promise<ReviewStatus> {
    return invoke("mark_review_shown", { scope, key });
  },
  // ---- 本地接口（v3.2.3，AI 工具经 REST / MCP 访问待办） ----
  async getLocalApiStatus(): Promise<LocalApiStatus> {
    return invoke("get_local_api_status");
  },
  /** 保存开关、端口与权限；开关或端口变化时后端重启服务。 */
  async saveLocalApiConfig(config: LocalApiConfig): Promise<LocalApiStatus> {
    return invoke("save_local_api_config", { config });
  },
  async revealLocalApiToken(): Promise<string> {
    return invoke("reveal_local_api_token");
  },
  async regenerateLocalApiToken(): Promise<string> {
    return invoke("regenerate_local_api_token");
  },
  async listLocalApiCalls(): Promise<LocalApiCall[]> {
    return invoke("list_local_api_calls");
  },
  // ---- 工作台（v3.2.8） ----
  /** 子应用目录：本地模式与旧服务端为内置清单；云端连不上时抛错（前端改用缓存）。 */
  async workbenchCatalog(): Promise<WorkbenchCatalogResult> {
    return invoke("workbench_catalog");
  },
  async workbenchGetPrefs(): Promise<WorkbenchPrefs> {
    return invoke("workbench_get_prefs");
  },
  async workbenchSavePrefs(favorites: string[]): Promise<WorkbenchPrefs> {
    return invoke("workbench_save_prefs", { favorites });
  },
  /** 从 start（YYYY-MM-DD）起连续 days 天是否为法定工作日：每天一个字符，1 工作日、0 休息日。 */
  async getWorkdayFlags(start: string, days: number): Promise<string> {
    return invoke("get_workday_flags", { start, days });
  },
  // ---- 物品管理（v3.2.9，只给工作台子应用经 sdk.ts 使用） ----
  /** 阅读成长（v3.2.14）：是否可用。 */
  async driveStatus(): Promise<DriveStatus> {
    return invoke("drive_status");
  },
  /** 转发 `/api/v1/<path>`（只允许 `drive/` 开头）；服务端的业务错误放在结果里。 */
  async driveApi(method: string, path: string, body?: unknown): Promise<InventoryApiResponse> {
    return invoke("drive_api", { method, path, body: body ?? null });
  },
  async readingStatus(): Promise<ReadingStatus> {
    return invoke("reading_status");
  },
  /** 转发 `/api/v1/<path>`（只允许 `reading/` 开头）；服务端的业务错误放在结果里。 */
  async readingApi(method: string, path: string, body?: unknown): Promise<InventoryApiResponse> {
    return invoke("reading_api", { method, path, body: body ?? null });
  },
  async readingUploadCover(bytes: Uint8Array): Promise<InventoryUploadedFile> {
    return invoke("reading_upload_cover", bytes);
  },
  async readingCover(readerId: string, sha256: string): Promise<ArrayBuffer> {
    return invoke("reading_cover", { readerId, sha256 });
  },
  // ---- 家庭日历（v3.2.27）：内容在后端有本机镜像，读取不经过网络 ----
  async familyStatus(): Promise<FamilyStatus> {
    return invoke("family_status");
  },
  async familyState(): Promise<FamilyState> {
    return invoke("family_state");
  },
  /** 展开 `[from, to]`（YYYY-MM-DD，含首尾）内全部家庭的每一次。 */
  async familyOccurrences(from: string, to: string): Promise<FamilyOccurrenceRow[]> {
    return invoke("family_occurrences", { from, to });
  },
  /** 转发 `/api/v1/<path>`（只允许 `family/` 开头）；写入成功后镜像已更新。 */
  async familyApi(method: string, path: string, body?: unknown): Promise<InventoryApiResponse> {
    return invoke("family_api", { method, path, body: body ?? null });
  },
  async familyRefresh(): Promise<void> {
    return invoke("family_refresh");
  },
  /** 在本机开关某个家庭的提醒，返回已关闭的家庭。 */
  async familySetMuted(spaceId: string, muted: boolean): Promise<string[]> {
    return invoke("family_set_muted", { spaceId, muted });
  },
  // 家庭便签（v3.2.27）：窗口状态只存本机，标题与备注经 `familyApi` 修改。
  async familyStickyTodos(): Promise<FamilyStickyTodos> {
    return invoke("family_sticky_todos");
  },
  async listFamilyStickies(): Promise<FamilyStickyRow[]> {
    return invoke("list_family_stickies");
  },
  /** 内容不存在时为 null；`occurrence` 为打开时的那一次，用来判断是否已完成。 */
  async getFamilySticky(entryId: string, occurrence: string | null): Promise<FamilyStickyNote | null> {
    return invoke("get_family_sticky", { entryId, occurrence });
  },
  async openFamilySticky(entryId: string, besideWindow: string | null = null): Promise<void> {
    return invoke("open_family_sticky", { entryId, besideWindow });
  },
  async closeFamilySticky(entryId: string): Promise<void> {
    return invoke("close_family_sticky", { entryId });
  },
  async setFamilyStickyPinned(entryId: string, pinned: boolean): Promise<void> {
    return invoke("set_family_sticky_pinned", { entryId, pinned });
  },
  async setFamilyStickyColor(entryId: string, color: string): Promise<void> {
    return invoke("set_family_sticky_color", { entryId, color });
  },
  async showMainWindow(): Promise<void> {
    return invoke("show_main_window");
  },
  async inventoryStatus(): Promise<InventoryStatus> {
    return invoke("inventory_status");
  },
  /** 转发 `/api/v1/<path>`（只允许 `inventory/` 开头）；服务端的业务错误放在结果里。 */
  async inventoryApi(method: string, path: string, body?: unknown): Promise<InventoryApiResponse> {
    return invoke("inventory_api", { method, path, body: body ?? null });
  },
  async inventoryUploadPhoto(bytes: Uint8Array): Promise<InventoryUploadedFile> {
    return invoke("inventory_upload_photo", bytes);
  },
  async inventoryPhoto(spaceId: string, sha256: string): Promise<ArrayBuffer> {
    return invoke("inventory_photo", { spaceId, sha256 });
  },
  async inventoryCopyPhoto(spaceId: string, sha256: string): Promise<void> {
    return invoke("inventory_copy_photo", { spaceId, sha256 });
  },
  async inventorySavePhoto(spaceId: string, sha256: string, name: string): Promise<string | null> {
    return invoke("inventory_save_photo", { spaceId, sha256, name });
  },
  async inventoryReadImage(path: string): Promise<ArrayBuffer> {
    return invoke("inventory_read_image", { path });
  },
  async inventoryCacheLoad(key: string): Promise<string | null> {
    return invoke("inventory_cache_load", { key });
  },
  async inventoryCacheSave(key: string, json: string): Promise<void> {
    return invoke("inventory_cache_save", { key, json });
  },
  async inventoryCacheRemove(key: string): Promise<void> {
    return invoke("inventory_cache_remove", { key });
  },
  /** 每条提醒是否已加入过待办（v3.2.26），按传入顺序返回。 */
  async inventoryTodoStates(entries: Array<{ itemId: string; kind: TodoKind; date: string }>): Promise<Array<"none" | "active" | "done">> {
    return invoke("inventory_todo_states", { entries });
  },
  async inventoryCreateTodo(payload: {
    itemId: string;
    kind: TodoKind;
    date: string | null;
    title: string;
    content?: string | null;
  }): Promise<InventoryTodoResult> {
    return invoke("inventory_create_todo", payload);
  },
  async inventorySaveText(defaultName: string, content: string): Promise<string | null> {
    return invoke("inventory_save_text", { defaultName, content });
  }
};
