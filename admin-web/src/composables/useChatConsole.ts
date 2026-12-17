// 后台在线聊天（v3.2.5）：以当前登录账号收发消息，并显示实时事件流的连接状态与原始事件，方便联调。
// 状态随页面创建、离开页面时断开事件流（不在后台常驻，不影响其他页面）。
import { computed, onBeforeUnmount, ref } from "vue";
import { ApiError, errorMessage } from "../api/client";
import { chatApi } from "../api/endpoints";
import { useAuth } from "./useAuth";
import type { ChatContact, ChatConversation, ChatEvent, ChatMessage, ChatUploadedFile } from "../types";
import { guessKind, sha256Hex, sizeError, type FileLimits } from "../utils/chatFiles";
import { SseParser } from "../utils/sse";
import {
  RECONNECT_MIN_MS,
  applyNewMessage,
  mergeMessages,
  nextBackoff,
  pushLog,
  type EventLogEntry
} from "../utils/chat";

export type StreamState = "idle" | "connecting" | "connected" | "waiting" | "stopped";

const PAGE = 50;
const LOG_DATA_CHARS = 2000;

/** 聊天能力：服务端声明 `chat.files` 时才能发图片与文件（v3.2.7 后台支持）。 */
const CHAT_FEATURE_FILES = "chat.files";

export interface PendingMessage {
  clientMsgId: string;
  /** 文本内容；图片 / 文件为文件名。 */
  content: string;
  status: "uploading" | "sending" | "failed";
  error?: string;
  kind: "text" | "image" | "file";
  /** 待上传的本地文件（上传成功后保留 `uploaded`，重试时不再上传）。 */
  file?: File;
  uploaded?: ChatUploadedFile;
}

export function useChatConsole() {
  const { user } = useAuth();
  const currentUserId = computed(() => user.value?.id ?? "");

  const enabled = ref<boolean | null>(null);
  const filesSupported = ref(false);
  const fileLimits = ref<FileLimits | null>(null);
  const loadError = ref("");
  const conversations = ref<ChatConversation[]>([]);
  const contacts = ref<ChatContact[]>([]);
  const activeId = ref<string | null>(null);
  const messages = ref<ChatMessage[]>([]);
  const hasMore = ref(false);
  const loadingMessages = ref(false);
  const pending = ref<PendingMessage[]>([]);

  const streamState = ref<StreamState>("idle");
  const streamError = ref("");
  const connectedAt = ref<number | null>(null);
  const retryAt = ref<number | null>(null);
  const eventLog = ref<EventLogEntry[]>([]);
  const eventCount = ref(0);
  let logSeq = 0;

  const activeConversation = computed(() => conversations.value.find((item) => item.id === activeId.value) ?? null);

  // ---------- 数据 ----------
  async function reloadConversations() {
    conversations.value = await chatApi.conversations();
  }

  async function reloadContacts() {
    contacts.value = await chatApi.contacts();
  }

  async function load() {
    loadError.value = "";
    try {
      const health = await chatApi.health();
      enabled.value = Boolean(health.chatEnabled);
      filesSupported.value = Boolean(health.chatFeatures?.includes(CHAT_FEATURE_FILES));
      fileLimits.value = health.chatFileLimits ?? null;
      if (!enabled.value) return;
      await Promise.all([reloadConversations(), reloadContacts()]);
      connect();
    } catch (error) {
      loadError.value = errorMessage(error);
    }
  }

  async function openConversation(id: string) {
    activeId.value = id;
    messages.value = [];
    pending.value = [];
    hasMore.value = false;
    loadingMessages.value = true;
    try {
      const page = await chatApi.messages(id, { limit: PAGE });
      if (activeId.value !== id) return;
      messages.value = mergeMessages([], page.messages);
      hasMore.value = page.hasMore;
      void markRead();
    } catch (error) {
      loadError.value = errorMessage(error);
    } finally {
      loadingMessages.value = false;
    }
  }

  async function loadOlder() {
    const id = activeId.value;
    const first = messages.value[0];
    if (!id || !first || loadingMessages.value) return;
    loadingMessages.value = true;
    try {
      const page = await chatApi.messages(id, { beforeId: first.id, limit: PAGE });
      if (activeId.value !== id) return;
      messages.value = mergeMessages(page.messages, messages.value, Number.MAX_SAFE_INTEGER);
      hasMore.value = page.hasMore;
    } finally {
      loadingMessages.value = false;
    }
  }

  /** 断线重连后补拉当前会话的新消息。 */
  async function catchUp() {
    const id = activeId.value;
    const last = messages.value[messages.value.length - 1];
    if (!id) return;
    const page = last ? await chatApi.messages(id, { afterId: last.id, limit: 200 }) : await chatApi.messages(id, { limit: PAGE });
    if (activeId.value !== id) return;
    messages.value = mergeMessages(messages.value, page.messages);
  }

  async function markRead() {
    const id = activeId.value;
    const last = messages.value[messages.value.length - 1];
    if (!id || !last) return;
    try {
      await chatApi.markRead(id, last.id);
      conversations.value = conversations.value.map((item) => (item.id === id ? { ...item, unreadCount: 0, lastReadMsgId: last.id } : item));
    } catch {
      // 已读上报失败不影响使用
    }
  }

  async function send(content: string) {
    const id = activeId.value;
    const text = content.trim();
    if (!id || !text) return;
    const clientMsgId = crypto.randomUUID();
    pending.value = [...pending.value, { clientMsgId, content, status: "sending", kind: "text" }];
    await deliver(id, clientMsgId);
  }

  /**
   * 发送图片与文件（v3.2.7）：逐个校验大小后排队，先按 SHA-256 秒传，服务端没有再上传，
   * 最后以图片 / 文件消息发出。返回没能排队的文件的提示（超过上限、空文件）。
   */
  async function sendFiles(files: File[]): Promise<string[]> {
    const id = activeId.value;
    if (!id || !files.length) return [];
    const errors: string[] = [];
    const queued: string[] = [];
    for (const file of files) {
      const problem = sizeError(file, fileLimits.value);
      if (problem) {
        errors.push(problem);
        continue;
      }
      const clientMsgId = crypto.randomUUID();
      queued.push(clientMsgId);
      pending.value = [
        ...pending.value,
        { clientMsgId, content: file.name, status: "uploading", kind: guessKind(file), file }
      ];
    }
    for (const clientMsgId of queued) await deliver(id, clientMsgId);
    return errors;
  }

  /** 秒传或上传，返回服务端的文件记录。 */
  async function upload(file: File): Promise<ChatUploadedFile> {
    const sha256 = await sha256Hex(file).catch(() => null);
    if (sha256) {
      try {
        return await chatApi.lookupFile(sha256, file.size, file.name);
      } catch (error) {
        if (!(error instanceof ApiError && error.status === 404)) throw error;
      }
    }
    return chatApi.uploadFile(file, file.name, sha256);
  }

  async function deliver(id: string, clientMsgId: string) {
    const item = pending.value.find((entry) => entry.clientMsgId === clientMsgId);
    if (!item) return;
    item.error = undefined;
    try {
      let attachment: { msgType: "image" | "file"; fileId: string } | null = null;
      if (item.file) {
        if (!item.uploaded) {
          item.status = "uploading";
          item.uploaded = await upload(item.file);
          item.kind = item.uploaded.kind;
        }
        attachment = { msgType: item.uploaded.kind, fileId: item.uploaded.id };
      }
      item.status = "sending";
      const message = await chatApi.send(id, item.content, clientMsgId, null, attachment);
      pending.value = pending.value.filter((entry) => entry.clientMsgId !== clientMsgId);
      if (activeId.value === id) messages.value = mergeMessages(messages.value, [message]);
      const next = applyNewMessage(conversations.value, message, { currentUserId: currentUserId.value, viewing: true });
      if (next) conversations.value = next;
    } catch (error) {
      const failed = pending.value.find((entry) => entry.clientMsgId === clientMsgId);
      if (failed) {
        failed.status = "failed";
        failed.error = errorMessage(error);
      }
    }
  }

  function retry(clientMsgId: string) {
    if (activeId.value) void deliver(activeId.value, clientMsgId);
  }

  function discard(clientMsgId: string) {
    pending.value = pending.value.filter((entry) => entry.clientMsgId !== clientMsgId);
  }

  async function recall(messageId: number) {
    if (!activeId.value) return;
    const message = await chatApi.recall(activeId.value, messageId);
    messages.value = mergeMessages(messages.value, [message]);
  }

  async function openDirect(peerUserId: string) {
    const summary = await chatApi.openDirect(peerUserId);
    upsertConversation(summary);
    await openConversation(summary.id);
  }

  async function createGroup(name: string, memberIds: string[]) {
    const summary = await chatApi.createGroup(name, memberIds);
    upsertConversation(summary);
    await openConversation(summary.id);
  }

  function upsertConversation(summary: ChatConversation) {
    conversations.value = [summary, ...conversations.value.filter((item) => item.id !== summary.id)];
  }

  // ---------- 实时事件 ----------
  function log(event: string, data: string) {
    eventCount.value += 1;
    eventLog.value = pushLog(eventLog.value, {
      seq: ++logSeq,
      at: new Date().toISOString(),
      event,
      data: data.length > LOG_DATA_CHARS ? `${data.slice(0, LOG_DATA_CHARS)}…` : data
    });
  }

  function handleChatEvent(event: ChatEvent) {
    switch (event.type) {
      case "message_created": {
        const viewing = activeId.value === event.conversationId && document.visibilityState === "visible";
        if (activeId.value === event.conversationId) {
          messages.value = mergeMessages(messages.value, [event.message]);
          if (viewing) void markRead();
        }
        const next = applyNewMessage(conversations.value, event.message, { currentUserId: currentUserId.value, viewing });
        if (next) conversations.value = next;
        else void reloadConversations();
        break;
      }
      case "message_recalled":
        messages.value = messages.value.map((item) =>
          item.id === event.messageId ? { ...item, recalledAt: event.recalledAt, recalledBy: event.recalledBy, content: "" } : item
        );
        break;
      case "presence_changed":
        contacts.value = contacts.value.map((item) => (item.id === event.userId ? { ...item, online: event.online } : item));
        conversations.value = conversations.value.map((item) =>
          item.peer?.id === event.userId ? { ...item, peer: { ...item.peer, online: event.online } } : item
        );
        break;
      case "conversation_read":
        if (event.userId === currentUserId.value) {
          conversations.value = conversations.value.map((item) =>
            item.id === event.conversationId ? { ...item, unreadCount: 0, lastReadMsgId: event.lastReadMsgId } : item
          );
        }
        break;
      case "messages_hidden":
        if (activeId.value === event.conversationId) {
          const hidden = new Set(event.messageIds);
          messages.value = messages.value.filter((item) => !hidden.has(item.id));
        }
        // 会话列表的预览与未读数以服务端为准。
        void reloadConversations();
        break;
      case "conversation_cleared":
        if (activeId.value === event.conversationId) {
          messages.value = messages.value.filter((item) => item.id > event.clearedBeforeId);
        }
        break;
      case "conversation_updated":
        void reloadConversations();
        break;
    }
  }

  let controller: AbortController | null = null;
  let retryTimer: ReturnType<typeof setTimeout> | null = null;
  let backoff = 0;
  let stopped = false;

  async function runStream(signal: AbortSignal) {
    streamState.value = "connecting";
    streamError.value = "";
    const response = await chatApi.events(signal);
    if (!response.body) throw new Error("浏览器不支持读取事件流");
    const reader = response.body.getReader();
    const parser = new SseParser();
    streamState.value = "connected";
    connectedAt.value = Date.now();
    backoff = 0;
    log("(本地)", "事件流已连接");
    while (true) {
      const { value, done } = await reader.read();
      if (done) break;
      for (const message of parser.push(value)) {
        const name = message.event || "message";
        log(name, message.data);
        if (name === "chat") {
          try {
            handleChatEvent(JSON.parse(message.data) as ChatEvent);
          } catch {
            // 更新版本的事件类型：忽略
          }
        } else if (name === "connected" || name === "resync") {
          void Promise.all([reloadConversations(), catchUp()]).catch(() => undefined);
        }
      }
    }
    throw new Error("事件流已被服务端关闭");
  }

  function connect() {
    stopped = false;
    if (retryTimer) clearTimeout(retryTimer);
    retryTimer = null;
    retryAt.value = null;
    controller?.abort();
    const current = new AbortController();
    controller = current;
    runStream(current.signal).catch((error: unknown) => {
      if (current.signal.aborted || controller !== current) return;
      connectedAt.value = null;
      streamError.value = errorMessage(error);
      log("(本地)", `连接中断：${streamError.value}`);
      if (error instanceof ApiError && (error.status === 401 || error.status === 403)) {
        streamState.value = "stopped";
        return;
      }
      backoff = nextBackoff(backoff || RECONNECT_MIN_MS / 2);
      streamState.value = "waiting";
      retryAt.value = Date.now() + backoff;
      retryTimer = setTimeout(() => {
        if (!stopped) connect();
      }, backoff);
    });
  }

  /** 手动断开（测试客户端在对方离线时的表现）。 */
  function disconnect() {
    stopped = true;
    if (retryTimer) clearTimeout(retryTimer);
    retryTimer = null;
    retryAt.value = null;
    controller?.abort();
    controller = null;
    connectedAt.value = null;
    streamState.value = "stopped";
    log("(本地)", "已手动断开事件流");
  }

  function clearLog() {
    eventLog.value = [];
    eventCount.value = 0;
  }

  onBeforeUnmount(() => {
    stopped = true;
    if (retryTimer) clearTimeout(retryTimer);
    controller?.abort();
  });

  return {
    currentUserId,
    enabled,
    filesSupported,
    fileLimits,
    loadError,
    conversations,
    contacts,
    activeId,
    activeConversation,
    messages,
    hasMore,
    loadingMessages,
    pending,
    streamState,
    streamError,
    connectedAt,
    retryAt,
    eventLog,
    eventCount,
    load,
    reloadConversations,
    reloadContacts,
    openConversation,
    loadOlder,
    send,
    sendFiles,
    retry,
    discard,
    recall,
    openDirect,
    createGroup,
    connect,
    disconnect,
    clearLog
  };
}
