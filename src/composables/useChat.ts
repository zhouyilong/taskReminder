// 在线聊天状态（模块级单例）：会话、联系人、按会话缓存的消息与待发消息。
// 数据只在内存里，账号、服务地址或运行模式变化时整体丢弃并重新拉取。
import { computed, reactive, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import {
  applyRecall,
  CATCH_UP_PAGE,
  MAX_MESSAGE_CHARS,
  MESSAGE_PAGE,
  mergeMessages,
  reconcilePending,
  sortConversations,
  totalUnread,
  withNewMessage,
  type PendingMessage
} from "../chat";
import { errorMessage } from "../format";
import { playChatChime } from "../notificationSound";
import type {
  ChatContact,
  ChatConversation,
  ChatConversationDetail,
  ChatEvent,
  ChatMessage,
  ChatPreferences,
  ChatReplyPreview
} from "../types";
import { useCloud } from "./useCloud";

export interface ChatThread {
  messages: ChatMessage[];
  hasMore: boolean;
  loaded: boolean;
  loading: boolean;
  loadingOlder: boolean;
  error: string;
}

/** 断线补拉超过这么多页就放弃增量，直接换成最新一页。 */
const MAX_CATCH_UP_PAGES = 10;

/** `null` 表示尚未确认服务端是否提供聊天。 */
const available = ref<boolean | null>(null);
const loading = ref(false);
const loadError = ref("");
const notice = ref("");
const conversations = ref<ChatConversation[]>([]);
const contacts = ref<ChatContact[]>([]);
const activeId = ref<string | null>(null);
const threads = reactive<Record<string, ChatThread>>({});
const pending = reactive<Record<string, PendingMessage[]>>({});
const drafts = reactive<Record<string, string>>({});
const replies = reactive<Record<string, ChatReplyPreview | null>>({});
const details = reactive<Record<string, ChatConversationDetail>>({});
const preferences = ref<ChatPreferences>({ notificationEnabled: true, soundEnabled: true });
const createGroupOpen = ref(false);
const groupInfoId = ref<string | null>(null);

/** 每次丢弃数据时递增，晚到的响应据此作废。 */
let generation = 0;
let viewVisible = false;
let resyncing = false;
let resyncRequested = false;

const { cloudStatus } = useCloud();

const sessionKey = computed(() => {
  const status = cloudStatus.value;
  if (!status || status.mode !== "cloud" || !status.loggedIn || status.mustChangePassword || !status.userId) {
    return "";
  }
  return `${status.serverUrl}|${status.userId}`;
});
const currentUserId = computed(() => cloudStatus.value?.userId ?? "");
const online = computed(() => ["connected", "syncing"].includes(cloudStatus.value?.state ?? ""));
const unreadTotal = computed(() => (sessionKey.value ? totalUnread(conversations.value) : 0));
const activeConversation = computed(() => conversations.value.find(item => item.id === activeId.value) ?? null);

const clearRecord = (record: Record<string, unknown>) => Object.keys(record).forEach(key => delete record[key]);

const reportActive = () => {
  api
    .chatSetActiveConversation(viewVisible ? activeId.value : null)
    .catch(error => console.warn("[chat] 上报当前会话失败", error));
};

const reset = () => {
  generation += 1;
  available.value = null;
  loading.value = false;
  loadError.value = "";
  notice.value = "";
  conversations.value = [];
  contacts.value = [];
  activeId.value = null;
  createGroupOpen.value = false;
  groupInfoId.value = null;
  [threads, pending, drafts, replies, details].forEach(clearRecord);
  resyncing = false;
  resyncRequested = false;
  reportActive();
};

const findConversation = (id: string) => conversations.value.find(item => item.id === id);

const upsertConversation = (summary: ChatConversation) => {
  conversations.value = sortConversations([...conversations.value.filter(item => item.id !== summary.id), summary]);
};

const dropConversation = (id: string, reason = "") => {
  conversations.value = conversations.value.filter(item => item.id !== id);
  [threads, pending, drafts, replies, details].forEach(record => delete (record as Record<string, unknown>)[id]);
  if (groupInfoId.value === id) groupInfoId.value = null;
  if (activeId.value === id) {
    activeId.value = null;
    notice.value = reason;
    reportActive();
  }
};

const reloadConversations = async () => {
  const gen = generation;
  const list = await api.chatListConversations();
  if (gen !== generation) return;
  conversations.value = sortConversations(list);
  if (activeId.value && !findConversation(activeId.value)) dropConversation(activeId.value);
};

const reloadContacts = async () => {
  const gen = generation;
  const list = await api.chatListContacts();
  if (gen === generation) contacts.value = list;
};

const quietly = (task: Promise<unknown>, what: string) => {
  task.catch(error => console.warn(`[chat] ${what}失败`, error));
};

const load = async () => {
  if (!sessionKey.value || loading.value) return;
  const gen = generation;
  loading.value = true;
  loadError.value = "";
  try {
    const enabled = await api.chatCheckAvailability();
    if (gen !== generation) return;
    available.value = enabled;
    if (!enabled) return;
    const [list, people, prefs] = await Promise.all([
      api.chatListConversations(),
      api.chatListContacts(),
      api.chatGetPreferences()
    ]);
    if (gen !== generation) return;
    conversations.value = sortConversations(list);
    contacts.value = people;
    preferences.value = prefs;
  } catch (error) {
    if (gen !== generation) return;
    available.value = null;
    loadError.value = errorMessage(error);
  } finally {
    if (gen === generation) loading.value = false;
  }
};

const ensureThread = (id: string): ChatThread => {
  threads[id] ??= { messages: [], hasMore: false, loaded: false, loading: false, loadingOlder: false, error: "" };
  return threads[id];
};

const confirmPending = (id: string, messages: readonly ChatMessage[]) => {
  if (pending[id]) pending[id] = reconcilePending(pending[id], messages, currentUserId.value);
};

const loadLatest = async (id: string) => {
  const thread = ensureThread(id);
  if (thread.loading) return;
  const gen = generation;
  thread.loading = true;
  thread.error = "";
  try {
    const page = await api.chatListMessages(id, { limit: MESSAGE_PAGE });
    if (gen !== generation) return;
    // 请求期间实时推送来的消息已经在 messages 里，合并而不是覆盖。
    thread.messages = mergeMessages(thread.messages, page.messages);
    thread.hasMore = page.hasMore;
    thread.loaded = true;
    confirmPending(id, page.messages);
  } catch (error) {
    if (gen === generation) thread.error = errorMessage(error);
  } finally {
    thread.loading = false;
  }
};

const loadOlder = async (id: string) => {
  const thread = threads[id];
  if (!thread?.loaded || !thread.hasMore || thread.loadingOlder || !thread.messages.length) return;
  const gen = generation;
  thread.loadingOlder = true;
  thread.error = "";
  try {
    const page = await api.chatListMessages(id, { beforeId: thread.messages[0].id, limit: MESSAGE_PAGE });
    if (gen !== generation) return;
    thread.messages = mergeMessages(page.messages, thread.messages);
    thread.hasMore = page.hasMore;
  } catch (error) {
    if (gen === generation) thread.error = errorMessage(error);
  } finally {
    thread.loadingOlder = false;
  }
};

/** 断线期间的消息按 `afterId` 补齐；再取一次最新页，应用期间发生的撤回。 */
const catchUp = async (id: string) => {
  const thread = threads[id];
  if (!thread) return;
  if (!thread.messages.length) {
    await loadLatest(id);
    return;
  }
  const gen = generation;
  let after = thread.messages[thread.messages.length - 1].id;
  for (let pages = 0; ; pages += 1) {
    if (pages >= MAX_CATCH_UP_PAGES) {
      delete threads[id];
      await loadLatest(id);
      return;
    }
    const page = await api.chatListMessages(id, { afterId: after, limit: CATCH_UP_PAGE });
    if (gen !== generation) return;
    thread.messages = mergeMessages(thread.messages, page.messages);
    confirmPending(id, page.messages);
    if (!page.hasMore || !page.messages.length) break;
    after = page.messages[page.messages.length - 1].id;
  }
  const latest = await api.chatListMessages(id, { limit: MESSAGE_PAGE });
  if (gen !== generation) return;
  thread.messages = mergeMessages(thread.messages, latest.messages);
  confirmPending(id, latest.messages);
};

const loadDetail = async (id: string) => {
  const gen = generation;
  const detail = await api.chatGetConversation(id);
  if (gen !== generation) return;
  details[id] = detail;
  upsertConversation(detail.conversation);
};

/** 实时连接（重新）建立后补齐断线期间的变化；其他会话的消息缓存直接丢弃。 */
const resync = async () => {
  if (!sessionKey.value) return;
  if (available.value !== true) {
    await load();
    return;
  }
  if (resyncing) {
    resyncRequested = true;
    return;
  }
  const gen = generation;
  resyncing = true;
  try {
    // 重连可能意味着服务端重启过：聊天可能已被关闭。
    const enabled = await api.chatCheckAvailability();
    if (gen !== generation) return;
    if (!enabled) {
      reset();
      available.value = false;
      return;
    }
    do {
      resyncRequested = false;
      const current = activeId.value;
      Object.keys(threads)
        .filter(id => id !== current)
        .forEach(id => delete threads[id]);
      Object.keys(details)
        .filter(id => id !== current && id !== groupInfoId.value)
        .forEach(id => delete details[id]);
      await Promise.all([reloadConversations(), reloadContacts()]);
      if (gen !== generation) return;
      if (activeId.value && threads[activeId.value]) await catchUp(activeId.value);
      if (activeId.value && details[activeId.value]) await loadDetail(activeId.value);
    } while (resyncRequested && gen === generation);
  } catch (error) {
    console.warn("[chat] 重连后补拉失败", error);
  } finally {
    if (gen === generation) resyncing = false;
  }
};

const setPresence = (userId: string, isOnline: boolean) => {
  if (!contacts.value.some(item => item.id === userId)) {
    if (isOnline && userId !== currentUserId.value) quietly(reloadContacts(), "刷新联系人");
  } else {
    contacts.value = contacts.value.map(item => (item.id === userId ? { ...item, online: isOnline } : item));
  }
  conversations.value = conversations.value.map(item =>
    item.peer?.id === userId ? { ...item, peer: { ...item.peer, online: isOnline } } : item
  );
  Object.values(details).forEach(detail => {
    detail.members.forEach(member => {
      if (member.userId === userId) member.online = isOnline;
    });
  });
};

const applyRecallEverywhere = (id: string, messageId: number, recalledBy: string, recalledAt: string) => {
  const thread = threads[id];
  if (thread) thread.messages = applyRecall(thread.messages, messageId, recalledBy, recalledAt);
  const conversation = findConversation(id);
  if (conversation?.lastMessage?.id === messageId) {
    const [lastMessage] = applyRecall([conversation.lastMessage], messageId, recalledBy, recalledAt);
    upsertConversation({ ...conversation, lastMessage });
  }
  if (replies[id]?.id === messageId) replies[id] = null;
};

const handleEvent = (event: ChatEvent) => {
  if (!sessionKey.value || available.value === false) return;
  switch (event.type) {
    case "message_created": {
      const { conversationId, message } = event;
      const thread = threads[conversationId];
      if (thread) thread.messages = mergeMessages(thread.messages, [message]);
      confirmPending(conversationId, [message]);
      const conversation = findConversation(conversationId);
      if (conversation) {
        upsertConversation({ ...withNewMessage(conversation, message, currentUserId.value), muted: event.muted });
      } else {
        quietly(reloadConversations(), "刷新会话");
      }
      break;
    }
    case "message_recalled":
      applyRecallEverywhere(event.conversationId, event.messageId, event.recalledBy, event.recalledAt);
      // 撤回的消息不再计未读，以服务端的计数为准。
      quietly(reloadConversations(), "刷新会话");
      break;
    case "conversation_updated":
      if (event.change === "removed" || event.change === "dissolved") {
        dropConversation(event.conversationId, event.change === "dissolved" ? "群聊已解散" : "你已不在该群聊中");
        break;
      }
      quietly(reloadConversations(), "刷新会话");
      if (details[event.conversationId]) quietly(loadDetail(event.conversationId), "刷新群成员");
      break;
    case "conversation_read": {
      if (event.userId !== currentUserId.value) break;
      const conversation = findConversation(event.conversationId);
      if (!conversation) break;
      const lastReadMsgId = Math.max(conversation.lastReadMsgId, event.lastReadMsgId);
      if (lastReadMsgId >= (conversation.lastMessage?.id ?? 0)) {
        upsertConversation({ ...conversation, lastReadMsgId, unreadCount: 0 });
      } else {
        quietly(reloadConversations(), "刷新会话");
      }
      break;
    }
    case "presence_changed":
      setPresence(event.userId, event.online);
      break;
  }
};

const openConversation = async (id: string) => {
  activeId.value = id;
  notice.value = "";
  reportActive();
  const thread = threads[id];
  if (!thread?.loaded) await loadLatest(id);
};

const closeConversation = () => {
  activeId.value = null;
  reportActive();
};

/** 聊天页挂载 / 卸载：只有页面可见时，当前会话的新消息才不提醒。 */
const setViewVisible = (visible: boolean) => {
  viewVisible = visible;
  reportActive();
};

const markRead = async (id: string) => {
  const conversation = findConversation(id);
  if (!conversation) return;
  const messages = threads[id]?.messages ?? [];
  const lastId = Math.max(conversation.lastMessage?.id ?? 0, messages[messages.length - 1]?.id ?? 0);
  if (!lastId || (lastId <= conversation.lastReadMsgId && !conversation.unreadCount)) return;
  const gen = generation;
  upsertConversation({ ...conversation, lastReadMsgId: lastId, unreadCount: 0 });
  try {
    await api.chatMarkRead(id, lastId);
  } catch (error) {
    console.warn("[chat] 上报已读失败", error);
    if (gen === generation) {
      const current = findConversation(id);
      // 下次打开或滚动到底部时重试。
      if (current) upsertConversation({ ...current, lastReadMsgId: conversation.lastReadMsgId });
    }
  }
};

const deliver = async (id: string, clientMsgId: string) => {
  const item = pending[id]?.find(entry => entry.clientMsgId === clientMsgId);
  if (!item) return;
  const gen = generation;
  item.status = "sending";
  item.error = undefined;
  try {
    const message = await api.chatSendMessage(id, {
      content: item.content,
      replyToId: item.replyTo?.id ?? null,
      clientMsgId
    });
    if (gen !== generation) return;
    pending[id] = (pending[id] ?? []).filter(entry => entry.clientMsgId !== clientMsgId);
    const thread = threads[id];
    if (thread) thread.messages = mergeMessages(thread.messages, [message]);
    const conversation = findConversation(id);
    if (conversation) upsertConversation(withNewMessage(conversation, message, currentUserId.value));
  } catch (error) {
    if (gen !== generation) return;
    const failed = pending[id]?.find(entry => entry.clientMsgId === clientMsgId);
    if (failed) {
      failed.status = "failed";
      failed.error = errorMessage(error);
    }
  }
};

/** 发送输入框内容；返回 `false` 表示内容不合要求、没有发送。 */
const send = (id: string): boolean => {
  const content = (drafts[id] ?? "").trimEnd().replace(/^[\r\n]+/, "");
  if (!content.trim() || Array.from(content).length > MAX_MESSAGE_CHARS || !online.value) return false;
  const clientMsgId = crypto.randomUUID();
  pending[id] = [
    ...(pending[id] ?? []),
    { clientMsgId, content, replyTo: replies[id] ?? null, createdAt: new Date().toISOString(), status: "sending" }
  ];
  drafts[id] = "";
  replies[id] = null;
  void deliver(id, clientMsgId);
  return true;
};

const discardPending = (id: string, clientMsgId: string) => {
  pending[id] = (pending[id] ?? []).filter(entry => entry.clientMsgId !== clientMsgId);
};

const recall = async (id: string, messageId: number) => {
  const message = await api.chatRecallMessage(id, messageId);
  applyRecallEverywhere(id, message.id, message.recalledBy ?? currentUserId.value, message.recalledAt ?? "");
};

const enterConversation = async (summary: ChatConversation) => {
  upsertConversation(summary);
  await openConversation(summary.id);
};

const openDirect = async (peerUserId: string) => enterConversation(await api.chatOpenDirect(peerUserId));

const createGroup = async (name: string, memberIds: string[]) =>
  enterConversation(await api.chatCreateGroup(name, memberIds));

const renameGroup = async (id: string, name: string) => {
  upsertConversation(await api.chatUpdateConversation(id, { name }));
  await loadDetail(id);
};

const setMuted = async (id: string, muted: boolean) => {
  upsertConversation(await api.chatUpdateConversation(id, { muted }));
};

const addMembers = async (id: string, userIds: string[]) => {
  const detail = await api.chatAddMembers(id, userIds);
  details[id] = detail;
  upsertConversation(detail.conversation);
};

const removeMember = async (id: string, userId: string) => {
  await api.chatRemoveMember(id, userId);
  await loadDetail(id);
};

const leaveGroup = async (id: string) => {
  await api.chatRemoveMember(id, currentUserId.value);
  dropConversation(id);
};

const dissolveGroup = async (id: string) => {
  await api.chatDissolveGroup(id);
  dropConversation(id);
};

const savePreferences = async (next: ChatPreferences) => {
  const previous = preferences.value;
  preferences.value = next;
  try {
    await api.chatSetPreferences(next);
  } catch (error) {
    preferences.value = previous;
    throw error;
  }
};

let initialized = false;

/** 主窗口启动时调用一次：监听后端事件，并随账号变化加载或丢弃数据。 */
const initializeChat = async () => {
  if (initialized) return;
  initialized = true;
  watch(
    sessionKey,
    key => {
      reset();
      if (key) void load();
    },
    { immediate: true }
  );
  const subscriptions: Array<[string, (payload: unknown) => void]> = [
    ["chat-event", payload => handleEvent(payload as ChatEvent)],
    ["chat-resync", () => void resync()],
    ["chat-chime", () => void playChatChime()]
  ];
  for (const [name, handler] of subscriptions) {
    try {
      await listen(name, event => handler(event.payload));
    } catch (error) {
      console.error(`[chat] 监听 ${name} 失败`, error);
    }
  }
};

export const useChat = () => ({
  available,
  loading,
  loadError,
  notice,
  online,
  currentUserId,
  conversations,
  contacts,
  activeId,
  activeConversation,
  unreadTotal,
  threads,
  pending,
  drafts,
  replies,
  details,
  preferences,
  createGroupOpen,
  groupInfoId,
  initializeChat,
  load,
  openConversation,
  closeConversation,
  setViewVisible,
  loadLatest,
  loadOlder,
  loadDetail,
  markRead,
  send,
  retry: deliver,
  discardPending,
  recall,
  openDirect,
  createGroup,
  renameGroup,
  setMuted,
  addMembers,
  removeMember,
  leaveGroup,
  dissolveGroup,
  savePreferences
});
