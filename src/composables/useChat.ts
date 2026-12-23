// 在线聊天状态（模块级单例）：会话、联系人、按会话缓存的消息与待发消息。
// 数据只在内存里，账号、服务地址或运行模式变化时整体丢弃并重新拉取。
import { computed, reactive, ref, shallowRef, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../api";
import {
  applyRecall,
  AROUND_PAGE,
  capMessages,
  CATCH_UP_PAGE,
  CHAT_FEATURE_AVATARS,
  CHAT_FEATURE_CALLS,
  CHAT_FEATURE_CONVERSATION_PIN,
  CHAT_FEATURE_DRIVE,
  CHAT_FEATURE_DRIVE_SHARE,
  CHAT_FEATURE_FAVORITES,
  CHAT_FEATURE_FILES,
  CHAT_FEATURE_DELETE_FOR_EVERYONE,
  CHAT_FEATURE_HIDE,
  CHAT_FEATURE_PINS,
  CHAT_FEATURE_SEARCH,
  CHAT_FEATURE_TYPING,
  DEFAULT_FILE_LIMITS,
  composeMessages,
  TYPING_DISPLAY_MS,
  TYPING_SEND_INTERVAL_MS,
  MAX_THREAD_MESSAGES,
  MESSAGE_PAGE,
  dropDeleted,
  mergeMessages,
  withoutMessages,
  reconcilePending,
  sortConversations,
  totalUnread,
  withNewMessage,
  type PendingAttachment,
  type PendingMessage
} from "../chat";
import { clearAvatarUrls } from "../avatarCache";
import { clearChatFileUrls } from "../chatFileCache";
import { useDownloads } from "./useDownloads";
import { errorMessage } from "../format";
import { playChatChime } from "../notificationSound";
import { safeStorage } from "../safeStorage";
import type {
  ChatContact,
  ChatConversation,
  ChatConversationDetail,
  ChatEvent,
  ChatMessage,
  ChatFileLimits,
  ChatPinnedMessage,
  ChatPreferences,
  ChatReplyPreview
} from "../types";
import { useCloud } from "./useCloud";
import { useNavigation } from "./useNavigation";

export interface ChatThread {
  messages: ChatMessage[];
  hasMore: boolean;
  /** v3.2.4：正在看历史上下文（搜索结果、引用定位），后面还有更新的消息未加载。 */
  hasNewer: boolean;
  loaded: boolean;
  loading: boolean;
  loadingOlder: boolean;
  loadingNewer: boolean;
  /** 向上翻到内存上限（200 条）：更早的消息请用搜索。 */
  capped: boolean;
  error: string;
}

/** 断线补拉超过这么多页就放弃增量，直接换成最新一页。 */
const MAX_CATCH_UP_PAGES = 10;

/** `null` 表示尚未确认服务端是否提供聊天。 */
const available = ref<boolean | null>(null);
/** 服务端声明的聊天能力（v3.2.4）：删除、搜索。 */
const features = ref<string[]>([]);
const loading = ref(false);
const loadError = ref("");
const notice = ref("");
const conversations = ref<ChatConversation[]>([]);
const contacts = ref<ChatContact[]>([]);
const activeId = ref<string | null>(null);
const threads = reactive<Record<string, ChatThread>>({});
const pending = reactive<Record<string, PendingMessage[]>>({});
const staged = reactive<Record<string, PendingAttachment[]>>({});
const deliveries = new Map<string, Promise<void>>();
const autoRetried = new Set<string>();
const drafts = reactive<Record<string, string>>({});
const replies = reactive<Record<string, ChatReplyPreview | null>>({});
const details = reactive<Record<string, ChatConversationDetail>>({});
const preferences = ref<ChatPreferences>({ notificationEnabled: true, soundEnabled: true, showContent: false, openInMain: false });
const createGroupOpen = ref(false);
const groupInfoId = ref<string | null>(null);
/** v3.2.16：本人头像（通讯录不含自己，单独读取）。 */
const myAvatar = ref<string | null>(null);
/** 正在编辑谁的头像：`conversationId` 为空时是本人；`null` 表示弹窗没有打开。 */
const avatarTarget = ref<{ conversationId: string | null; name: string } | null>(null);
/** v3.2.16：当前系统是否支持截图。 */
const screenshotSupported = ref(false);
/** v3.2.17：当前系统是否支持语音通话。 */
const callSupported = ref(false);
/** v3.2.17：会话内置顶的消息，按会话缓存。 */
const pins = reactive<Record<string, ChatPinnedMessage[]>>({});
const favoritesOpen = ref(false);
/** 收藏有变化（含其他设备）时递增，收藏面板据此刷新。 */
const favoritesVersion = ref(0);
/** 请会话定位到某条消息（来自收藏），由 `ChatThread` 处理后清空。 */
const jumpRequest = ref<{ conversationId: string; messageId: number } | null>(null);
/** 刚刚到达或发出的新消息（不含历史与补拉），用于触发特效。 */
const liveMessage = shallowRef<ChatMessage | null>(null);
const EFFECTS_KEY = "chatEffects";
/** 聊天特效开关，只存本机，主窗口与独立聊天窗口共用。 */
const effectsEnabled = ref(safeStorage.getItem(EFFECTS_KEY) !== "0");
const setEffectsEnabled = (value: boolean) => {
  effectsEnabled.value = value;
  safeStorage.setItem(EFFECTS_KEY, value ? "1" : "0");
};
/** v3.2.6：图片与文件的大小上限（服务端声明）。 */
const fileLimits = ref<ChatFileLimits>(DEFAULT_FILE_LIMITS);
/** v3.2.6：每个会话里正在输入的人（userId → 昵称与过期时间）。 */
const typing = reactive<Record<string, Record<string, { name: string; until: number }>>>({});
/** 本机上次上报“正在输入”的时间（按会话）。 */
const typingSentAt: Record<string, number> = {};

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
const canHide = computed(() => features.value.includes(CHAT_FEATURE_HIDE));
const canDeleteForEveryone = computed(() => features.value.includes(CHAT_FEATURE_DELETE_FOR_EVERYONE));
const canSearch = computed(() => features.value.includes(CHAT_FEATURE_SEARCH));
const canSendFiles = computed(() => features.value.includes(CHAT_FEATURE_FILES));
const canAvatar = computed(() => features.value.includes(CHAT_FEATURE_AVATARS));
/** 账号 ID → 头像，供消息列表按发送人取用；停用或删除的账号取不到，显示昵称首字。 */
const avatars = computed(() => {
  const map = new Map<string, string>();
  contacts.value.forEach(person => person.avatar && map.set(person.id, person.avatar));
  if (currentUserId.value && myAvatar.value) map.set(currentUserId.value, myAvatar.value);
  return map;
});
const conversationAvatar = (item: ChatConversation) => (item.kind === "direct" ? item.peer?.avatar : item.avatar);
const canTyping = computed(() => features.value.includes(CHAT_FEATURE_TYPING));

const canPinMessage = computed(() => features.value.includes(CHAT_FEATURE_PINS));
const canPinConversation = computed(() => features.value.includes(CHAT_FEATURE_CONVERSATION_PIN));
const canFavorite = computed(() => features.value.includes(CHAT_FEATURE_FAVORITES));
const canDrive = computed(() => features.value.includes(CHAT_FEATURE_DRIVE));
const canDriveShare = computed(() => canDrive.value && features.value.includes(CHAT_FEATURE_DRIVE_SHARE));
const canCall = computed(() => callSupported.value && features.value.includes(CHAT_FEATURE_CALLS));

const applyServerInfo = (info: { features?: string[]; fileLimits?: ChatFileLimits | null }) => {
  features.value = info.features ?? [];
  fileLimits.value = info.fileLimits ?? DEFAULT_FILE_LIMITS;
};
/** 上次完整刷新会话列表的时间，主窗口重新激活时据此决定是否校准未读数。 */
let lastConversationsReload = 0;

const clearRecord = (record: Record<string, unknown>) => Object.keys(record).forEach(key => delete record[key]);

const releaseFile = (file: PendingAttachment) => {
  if (file.previewUrl) URL.revokeObjectURL(file.previewUrl);
};

const removeFile = (id: string, index: number) => {
  const file = staged[id]?.splice(index, 1)[0];
  if (file) releaseFile(file);
};

const releasePreview = (item: PendingMessage) => {
  if (item.attachment) releaseFile(item.attachment);
  autoRetried.delete(item.clientMsgId);
};

const reportActive = () => {
  api
    .chatSetActiveConversation(viewVisible ? activeId.value : null)
    .catch(error => console.warn("[chat] 上报当前会话失败", error));
};

const reset = () => {
  generation += 1;
  available.value = null;
  features.value = [];
  loading.value = false;
  loadError.value = "";
  notice.value = "";
  conversations.value = [];
  contacts.value = [];
  activeId.value = null;
  createGroupOpen.value = false;
  groupInfoId.value = null;
  myAvatar.value = null;
  avatarTarget.value = null;
  favoritesOpen.value = false;
  jumpRequest.value = null;
  liveMessage.value = null;
  Object.values(pending).forEach(items => items?.forEach(releasePreview));
  Object.values(staged).forEach(items => items.forEach(releaseFile));
  deliveries.clear();
  autoRetried.clear();
  [threads, pending, staged, drafts, replies, details, typing, pins].forEach(clearRecord);
  Object.keys(typingSentAt).forEach(key => delete typingSentAt[key]);
  fileLimits.value = DEFAULT_FILE_LIMITS;
  clearChatFileUrls();
  useDownloads().reset();
  clearAvatarUrls();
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
  pending[id]?.forEach(releasePreview);
  staged[id]?.forEach(releaseFile);
  deliveries.delete(id);
  [threads, pending, staged, drafts, replies, details, typing, pins].forEach(record => delete (record as Record<string, unknown>)[id]);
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
  lastConversationsReload = Date.now();
  if (activeId.value && !findConversation(activeId.value)) dropConversation(activeId.value);
};

const reloadContacts = async () => {
  const gen = generation;
  const list = await api.chatListContacts();
  if (gen === generation) contacts.value = list;
};

const reloadMyAvatar = async () => {
  if (!canAvatar.value) return;
  const gen = generation;
  const result = await api.chatMyAvatar();
  if (gen === generation) myAvatar.value = result.avatar ?? null;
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
    const info = await api.chatCheckAvailability();
    if (gen !== generation) return;
    available.value = info.enabled;
    applyServerInfo(info);
    if (!info.enabled) return;
    const [list, people, prefs] = await Promise.all([
      api.chatListConversations(),
      api.chatListContacts(),
      api.chatGetPreferences()
    ]);
    if (gen !== generation) return;
    conversations.value = sortConversations(list);
    lastConversationsReload = Date.now();
    contacts.value = people;
    preferences.value = prefs;
    // 头像与截图取不到不影响聊天。
    quietly(reloadMyAvatar(), "读取头像");
    quietly(api.screenshotSupported().then(value => { screenshotSupported.value = value; }), "检查截图支持");
    quietly(api.callSupported().then(value => { callSupported.value = value; }), "检查通话支持");
  } catch (error) {
    if (gen !== generation) return;
    available.value = null;
    loadError.value = errorMessage(error);
  } finally {
    if (gen === generation) loading.value = false;
  }
};

const ensureThread = (id: string): ChatThread => {
  threads[id] ??= {
    messages: [],
    hasMore: false,
    hasNewer: false,
    loaded: false,
    loading: false,
    loadingOlder: false,
    loadingNewer: false,
    capped: false,
    error: ""
  };
  return threads[id];
};

const confirmPending = (id: string, messages: readonly ChatMessage[]) => {
  const items = pending[id];
  if (!items) return;
  const remaining = reconcilePending(items, messages, currentUserId.value);
  items.filter(item => !remaining.includes(item)).forEach(releasePreview);
  pending[id] = remaining;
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
    // 请求期间实时推送来的消息已经在 messages 里，合并而不是覆盖；正在看历史上下文时直接换成最新一页。
    const base = thread.hasNewer ? [] : thread.messages;
    const capped = capMessages(mergeMessages(base, page.messages), "newest");
    thread.messages = capped.messages;
    thread.hasMore = page.hasMore || capped.trimmed;
    thread.hasNewer = false;
    thread.capped = false;
    thread.loaded = true;
    confirmPending(id, page.messages);
  } catch (error) {
    if (gen === generation) thread.error = errorMessage(error);
  } finally {
    thread.loading = false;
  }
};

/**
 * 向上翻页。内存中最多保留 200 条：停在最新位置时到上限就不再加载（提示改用搜索）；
 * 在历史上下文中继续向上翻时，从新的一端裁掉。
 */
const loadOlder = async (id: string) => {
  const thread = threads[id];
  if (!thread?.loaded || !thread.hasMore || thread.loadingOlder || !thread.messages.length) return;
  if (!thread.hasNewer && thread.messages.length >= MAX_THREAD_MESSAGES) {
    thread.capped = true;
    return;
  }
  const gen = generation;
  thread.loadingOlder = true;
  thread.error = "";
  try {
    const page = await api.chatListMessages(id, { beforeId: thread.messages[0].id, limit: MESSAGE_PAGE });
    if (gen !== generation) return;
    const capped = capMessages(mergeMessages(page.messages, thread.messages), "oldest");
    thread.messages = capped.messages;
    thread.hasMore = page.hasMore;
    if (capped.trimmed) thread.hasNewer = true;
  } catch (error) {
    if (gen === generation) thread.error = errorMessage(error);
  } finally {
    thread.loadingOlder = false;
  }
};

/** 在历史上下文中向下翻页（v3.2.4）；追上最新消息后回到正常的实时模式。 */
const loadNewer = async (id: string) => {
  const thread = threads[id];
  if (!thread?.loaded || !thread.hasNewer || thread.loadingNewer || !thread.messages.length) return;
  const gen = generation;
  thread.loadingNewer = true;
  thread.error = "";
  try {
    const last = thread.messages[thread.messages.length - 1].id;
    const page = await api.chatListMessages(id, { afterId: last, limit: MESSAGE_PAGE });
    if (gen !== generation) return;
    const capped = capMessages(mergeMessages(thread.messages, page.messages), "newest");
    thread.messages = capped.messages;
    if (capped.trimmed) thread.hasMore = true;
    thread.hasNewer = page.hasMore;
    confirmPending(id, page.messages);
  } catch (error) {
    if (gen === generation) thread.error = errorMessage(error);
  } finally {
    thread.loadingNewer = false;
  }
};

/** 加载某条消息前后的上下文（搜索结果、引用定位，v3.2.4）。已在内存中时不重新加载。 */
const loadAround = async (id: string, messageId: number) => {
  const thread = ensureThread(id);
  if (thread.messages.some(item => item.id === messageId)) return true;
  if (!canSearch.value) return false;
  const gen = generation;
  thread.loading = true;
  thread.error = "";
  try {
    const page = await api.chatListMessages(id, { aroundId: messageId, limit: AROUND_PAGE });
    if (gen !== generation) return false;
    thread.messages = page.messages;
    thread.hasMore = page.hasMore;
    thread.hasNewer = Boolean(page.hasNewer);
    thread.capped = false;
    thread.loaded = true;
    return page.messages.some(item => item.id === messageId);
  } catch (error) {
    if (gen === generation) thread.error = errorMessage(error);
    return false;
  } finally {
    thread.loading = false;
  }
};

/** 从历史上下文回到最新消息。 */
const backToLatest = async (id: string) => {
  const thread = ensureThread(id);
  thread.hasNewer = true;
  await loadLatest(id);
};

/** 断线期间的消息按 `afterId` 补齐；再取一次最新页，应用期间发生的撤回与删除。 */
const catchUp = async (id: string) => {
  const thread = threads[id];
  if (!thread) return;
  // 正在看历史上下文：新消息由“回到最新”时再取。
  if (thread.hasNewer) return;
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
    thread.messages = capMessages(mergeMessages(thread.messages, page.messages), "newest").messages;
    confirmPending(id, page.messages);
    if (!page.hasMore || !page.messages.length) break;
    after = page.messages[page.messages.length - 1].id;
  }
  const knownId = thread.messages[thread.messages.length - 1]?.id ?? 0;
  const latest = await api.chatListMessages(id, { limit: MESSAGE_PAGE });
  // 请求期间切到了历史上下文：内存里已不是最新一段，不能拿最新一页去比对。
  if (gen !== generation || thread.hasNewer) return;
  thread.messages = mergeMessages(dropDeleted(thread.messages, latest, knownId), latest.messages);
  confirmPending(id, latest.messages);
};

const loadDetail = async (id: string) => {
  const gen = generation;
  const detail = await api.chatGetConversation(id);
  if (gen !== generation) return;
  details[id] = detail;
  upsertConversation(detail.conversation);
};

/** 会话内置顶的消息（v3.2.17）。 */
const loadPins = async (id: string) => {
  if (!canPinMessage.value) return;
  const gen = generation;
  const list = await api.chatListPins(id);
  if (gen === generation) pins[id] = list;
};
const setPin = async (id: string, messageId: number, pinned: boolean) => {
  await api.chatSetPin(id, messageId, pinned);
  await loadPins(id);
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
    // 重连可能意味着服务端重启过：聊天可能已被关闭，或换成了别的版本。
    const info = await api.chatCheckAvailability();
    if (gen !== generation) return;
    if (!info.enabled) {
      reset();
      available.value = false;
      return;
    }
    applyServerInfo(info);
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
      quietly(reloadMyAvatar(), "读取头像");
      if (gen !== generation) return;
      if (activeId.value && threads[activeId.value]) await catchUp(activeId.value);
      if (activeId.value && details[activeId.value]) await loadDetail(activeId.value);
      if (activeId.value) quietly(loadPins(activeId.value), "读取置顶消息");
      favoritesVersion.value += 1;
    } while (resyncRequested && gen === generation);
    if (gen === generation) retryFailed();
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

/** 某个账号换了头像（含本人在其他设备上换的）。 */
const setUserAvatar = (userId: string, avatar: string | null) => {
  if (userId === currentUserId.value) myAvatar.value = avatar;
  contacts.value = contacts.value.map(item => (item.id === userId ? { ...item, avatar } : item));
  conversations.value = conversations.value.map(item =>
    item.peer?.id === userId ? { ...item, peer: { ...item.peer, avatar } } : item
  );
  Object.values(details).forEach(detail => {
    detail.members.forEach(member => {
      if (member.userId === userId) member.avatar = avatar;
    });
  });
};

/** 保存头像：`conversationId` 为空时是本人头像，否则是群头像（仅群主）。 */
const applyAvatar = (conversationId: string | null, avatar: string | null) => {
  if (!conversationId) {
    setUserAvatar(currentUserId.value, avatar);
    return;
  }
  const conversation = findConversation(conversationId);
  if (conversation) upsertConversation({ ...conversation, avatar });
};
const saveAvatar = async (bytes: Uint8Array, conversationId: string | null) =>
  applyAvatar(conversationId, (await api.chatSetAvatar(bytes, conversationId)).avatar ?? null);
const removeAvatar = async (conversationId: string | null) =>
  applyAvatar(conversationId, (await api.chatRemoveAvatar(conversationId)).avatar ?? null);
const editMyAvatar = () => {
  avatarTarget.value = { conversationId: null, name: cloudStatus.value?.nickname || cloudStatus.value?.username || "我" };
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
      liveMessage.value = message;
      const thread = threads[conversationId];
      // 正在看历史上下文时不追加（“回到最新”时再取），否则合并并限制在 200 条以内。
      if (thread && !thread.hasNewer) {
        const capped = capMessages(mergeMessages(thread.messages, [message]), "newest");
        thread.messages = capped.messages;
        if (capped.trimmed) thread.hasMore = true;
      }
      confirmPending(conversationId, [message]);
      // 对方发出消息即不再“正在输入”。
      if (message.senderId && typing[conversationId]) delete typing[conversationId][message.senderId];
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
    case "messages_hidden":
      applyHidden(event.conversationId, event.messageIds, event.forEveryone);
      break;
    case "conversation_cleared":
      applyCleared(event.conversationId, event.clearedBeforeId);
      break;
    case "user_avatar_changed":
      setUserAvatar(event.userId, event.avatar ?? null);
      break;
    case "pins_changed":
      if (event.conversationId === activeId.value) quietly(loadPins(event.conversationId), "读取置顶消息");
      else delete pins[event.conversationId];
      break;
    case "favorites_changed":
      favoritesVersion.value += 1;
      break;
    case "typing":
      if (event.userId === currentUserId.value) break;
      typing[event.conversationId] = {
        ...(typing[event.conversationId] ?? {}),
        [event.userId]: { name: event.userName, until: Date.now() + TYPING_DISPLAY_MS }
      };
      break;
  }
};

/** 输入框内容变化时调用：最多每 3 秒上报一次“正在输入”，失败忽略。 */
const notifyTyping = (id: string) => {
  if (!canTyping.value || !online.value || !sessionKey.value) return;
  const now = Date.now();
  if (now - (typingSentAt[id] ?? 0) < TYPING_SEND_INTERVAL_MS) return;
  typingSentAt[id] = now;
  api.chatSendTyping(id).catch(error => console.warn("[chat] 上报正在输入失败", error));
};

/**
 * 消息被删除（本人在本机或其他设备上删除，或 `forEveryone`：有人对所有成员删除）：从缓存中去掉。
 * 最后一条变化时刷新会话摘要；对所有人删除时未读数也可能变化，一律以服务端为准。
 */
const applyHidden = (id: string, messageIds: readonly number[], forEveryone = false) => {
  const thread = threads[id];
  if (thread) thread.messages = withoutMessages(thread.messages, messageIds, forEveryone);
  if (replies[id] && messageIds.includes(replies[id]!.id)) replies[id] = null;
  const conversation = findConversation(id);
  if (forEveryone || (conversation?.lastMessage && messageIds.includes(conversation.lastMessage.id))) {
    quietly(reloadConversations(), "刷新会话");
  }
};

const applyCleared = (id: string, clearedBeforeId: number) => {
  const thread = threads[id];
  if (thread) {
    thread.messages = thread.messages.filter(item => item.id > clearedBeforeId);
    thread.hasMore = false;
    thread.capped = false;
  }
  replies[id] = null;
  const conversation = findConversation(id);
  if (conversation && (conversation.lastMessage?.id ?? 0) <= clearedBeforeId) {
    upsertConversation({ ...conversation, lastMessage: null, unreadCount: 0 });
  }
};

/** 删除消息（v3.2.4）：默认只对自己，`forEveryone` 时同时从其他成员的聊天记录中删除。 */
const hideMessages = async (id: string, messageIds: number[], forEveryone = false) => {
  const result = await api.chatHideMessages(id, messageIds, forEveryone);
  applyHidden(id, result.messageIds, forEveryone);
};

/** 清空聊天记录，只对自己（v3.2.4）。 */
const clearConversation = async (id: string) => {
  const result = await api.chatClearConversation(id);
  applyCleared(id, result.clearedBeforeId);
};

const openConversation = async (id: string) => {
  activeId.value = id;
  notice.value = "";
  reportActive();
  // 打开即视为看过：“新消息”卡片与托盘闪动中去掉它。
  api.chatAlertMarkSeen(id).catch(error => console.warn("[chat] 更新新消息提醒失败", error));
  quietly(loadPins(id), "读取置顶消息");
  const thread = threads[id];
  if (!thread?.loaded) await loadLatest(id);
};

/** 打开会话并定位到某条消息（v3.2.17，来自收藏）；已不在该会话中时返回 `false`。 */
const openMessage = (conversationId: string, messageId: number) => {
  if (!findConversation(conversationId)) return false;
  jumpRequest.value = { conversationId, messageId };
  if (activeId.value !== conversationId) void openConversation(conversationId);
  return true;
};

const closeConversation = () => {
  activeId.value = null;
  reportActive();
};

/**
 * 兜底补拉（v3.2.5）：聊天页可见时每 30 秒按 `afterId` 补一次当前会话。实时连接假死到被判定断线
 * 之间（最长 45 秒）的消息不必等重连；连接正常时这个请求返回空列表。
 */
const POLL_INTERVAL_MS = 30_000;
let pollTimer: ReturnType<typeof setInterval> | null = null;
let polling = false;

const pollActive = async () => {
  const id = activeId.value;
  if (!viewVisible || !id || polling || resyncing || available.value !== true || !threads[id]?.loaded) return;
  polling = true;
  try {
    await catchUp(id);
  } catch (error) {
    console.warn("[chat] 兜底补拉失败", error);
  } finally {
    polling = false;
  }
  refreshIfStale();
};

/** 聊天页挂载 / 卸载：只有页面可见时，当前会话的新消息才不提醒。 */
const setViewVisible = (visible: boolean) => {
  viewVisible = visible;
  reportActive();
  if (visible && !pollTimer) {
    pollTimer = setInterval(() => void pollActive(), POLL_INTERVAL_MS);
  } else if (!visible && pollTimer) {
    clearInterval(pollTimer);
    pollTimer = null;
  }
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
    const attachment = item.attachment;
    if (attachment && !attachment.uploaded) {
      attachment.progress = undefined;
      const bytes = attachment.clipboardFile ? new Uint8Array(await attachment.clipboardFile.arrayBuffer()) : null;
      if (gen !== generation || !pending[id]?.includes(item)) return;
      attachment.uploaded = bytes
        ? await api.chatUploadBytes(attachment.name, bytes, clientMsgId)
        : await api.chatUploadPath(attachment.path ?? "", clientMsgId);
      if (gen !== generation || !pending[id]?.includes(item)) return;
    }
    const uploaded = attachment?.uploaded;
    const message = await api.chatSendMessage(
      id,
      attachment && uploaded
        ? {
            content: attachment.name,
            replyToId: item.replyTo?.id ?? null,
            clientMsgId,
            // 选了图片但服务端判定不能直接显示（格式或大小）时按文件发送。
            msgType: attachment.kind === "image" && uploaded.kind === "image" ? "image" : "file",
            fileId: uploaded.id
          }
        : { content: item.content, replyToId: item.replyTo?.id ?? null, clientMsgId }
    );
    if (gen !== generation) return;
    liveMessage.value = message;
    const sent = pending[id]?.find(entry => entry.clientMsgId === clientMsgId);
    if (sent) releasePreview(sent);
    pending[id] = (pending[id] ?? []).filter(entry => entry.clientMsgId !== clientMsgId);
    const thread = threads[id];
    if (thread && !thread.hasNewer) {
      const capped = capMessages(mergeMessages(thread.messages, [message]), "newest");
      thread.messages = capped.messages;
      if (capped.trimmed) thread.hasMore = true;
    }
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

/** 同一会话串行投递，避免大文件被随后的文字抢先，切换账号后旧队列失效。 */
const enqueue = (id: string, item: PendingMessage) => {
  const gen = generation;
  item.status = "queued";
  const next = (deliveries.get(id) ?? Promise.resolve()).then(async () => {
    if (gen === generation) await deliver(id, item.clientMsgId);
  }).finally(() => {
    if (deliveries.get(id) === next) deliveries.delete(id);
  });
  deliveries.set(id, next);
};

const retry = (id: string, clientMsgId: string) => {
  const item = pending[id]?.find(entry => entry.clientMsgId === clientMsgId);
  if (item?.status === "failed") enqueue(id, item);
};

const send = (id: string): boolean => {
  const files = staged[id] ?? [];
  if (!sessionKey.value || (files.length && !canSendFiles.value)) return false;
  const items = composeMessages(drafts[id] ?? "", files, replies[id] ?? null);
  if (!items.length) return false;
  pending[id] = [...(pending[id] ?? []), ...items];
  delete staged[id];
  drafts[id] = "";
  replies[id] = null;
  items.forEach(item => enqueue(id, item));
  return true;
};

/** 可以转发的内容：会话里的消息或收藏。 */
export type ForwardSource = Pick<ChatMessage, "msgType" | "content" | "attachment" | "recalledAt">;

/** 转发只复用仍可用的附件引用，不覆盖目标会话的草稿和引用。 */
const forward = (id: string, message: ForwardSource) => {
  if (!sessionKey.value || message.recalledAt || !findConversation(id)) return;
  const files: PendingAttachment[] = [];
  if (message.msgType !== "text") {
    const file = message.attachment;
    if (!canSendFiles.value || !file?.available || (message.msgType !== "image" && message.msgType !== "file")) return;
    files.push({
      kind: message.msgType, name: message.content, size: file.size,
      uploaded: { ...file, kind: message.msgType, deduplicated: true }
    });
  }
  const [item] = composeMessages(files.length ? "" : message.content, files, null);
  if (!item) return;
  pending[id] = [...(pending[id] ?? []), item];
  void openConversation(id);
  if (threads[id]?.hasNewer) void backToLatest(id);
  enqueue(id, item);
};

const updateProgress = ([uploadId, sent, total]: [string, number, number]) => {
  for (const items of Object.values(pending)) {
    const item = items.find(entry => entry.clientMsgId === uploadId);
    if (item?.attachment && total > 0) {
      item.attachment.progress = Math.floor(sent * 100 / total);
      return;
    }
  }
};

/** 连接恢复后自动重发失败的消息（每条只自动重试一次，之后仍可手动重试）。 */
const retryFailed = () => {
  if (!online.value) return;
  for (const [id, items] of Object.entries(pending)) {
    for (const item of items ?? []) {
      if (item.status !== "failed" || autoRetried.has(item.clientMsgId)) continue;
      autoRetried.add(item.clientMsgId);
      enqueue(id, item);
    }
  }
};

/** 主窗口重新激活：距上次刷新超过 1 分钟时静默校准会话列表与未读数。 */
const refreshIfStale = () => {
  if (!sessionKey.value || available.value !== true || !online.value) return;
  if (Date.now() - lastConversationsReload < 60_000) return;
  quietly(reloadConversations(), "刷新会话");
};

const discardPending = (id: string, clientMsgId: string) => {
  const item = pending[id]?.find(entry => entry.clientMsgId === clientMsgId);
  if (item) releasePreview(item);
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

/** 在会话列表里置顶，只对自己生效（v3.2.17）。 */
const setPinned = async (id: string, pinned: boolean) => {
  upsertConversation(await api.chatUpdateConversation(id, { pinned }));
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
  watch(online, isOnline => {
    if (isOnline) retryFailed();
  });
  window.addEventListener("focus", refreshIfStale);
  window.addEventListener("storage", event => {
    if (event.key === EFFECTS_KEY) effectsEnabled.value = event.newValue !== "0";
  });
  const { navigateTo } = useNavigation();
  const currentWindow = "__TAURI_INTERNALS__" in window ? getCurrentWindow() : null;
  const standalone = currentWindow?.label === "chat";
  const subscriptions: Array<[string, (payload: unknown) => void]> = [
    ["chat-event", payload => handleEvent(payload as ChatEvent)],
    ["chat-resync", () => void resync()],
    ["chat-chime", () => { if (!standalone) void playChatChime(); }],
    ["chat-preferences", payload => { preferences.value = payload as ChatPreferences; }],
    ["chat-upload-progress", payload => updateProgress(payload as [string, number, number])],
    // 从“新消息”卡片或闪动的托盘图标打开会话（v3.2.4）。
    [
      "chat-open-conversation",
      payload => {
        if (!standalone) navigateTo("chat");
        const id = typeof payload === "string" ? payload : null;
        if (id && sessionKey.value) void openConversation(id);
      }
    ],
    // 独立的微盘窗口里点“定位到聊天”（v3.2.18）。
    [
      "chat-locate-message",
      payload => {
        if (!standalone) navigateTo("chat");
        const { conversationId, messageId } = payload as { conversationId: string; messageId: number };
        if (sessionKey.value) openMessage(conversationId, messageId);
      }
    ]
  ];
  for (const [name, handler] of subscriptions) {
    try {
      if ((name === "chat-open-conversation" || name === "chat-locate-message") && currentWindow) await currentWindow.listen(name, event => handler(event.payload));
      else await listen(name, event => handler(event.payload));
    } catch (error) {
      console.error(`[chat] 监听 ${name} 失败`, error);
    }
  }
};

export const useChat = () => ({
  available,
  features,
  canHide,
  canDeleteForEveryone,
  canSearch,
  canSendFiles,
  canTyping,
  canAvatar,
  avatars,
  conversationAvatar,
  myAvatar,
  avatarTarget,
  editMyAvatar,
  saveAvatar,
  removeAvatar,
  screenshotSupported,
  canPinMessage,
  canPinConversation,
  canFavorite,
  canCall,
  canDrive,
  canDriveShare,
  pins,
  setPin,
  setPinned,
  favoritesOpen,
  favoritesVersion,
  jumpRequest,
  openMessage,
  liveMessage,
  effectsEnabled,
  setEffectsEnabled,
  fileLimits,
  typing,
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
  loadNewer,
  loadAround,
  backToLatest,
  hideMessages,
  clearConversation,
  loadDetail,
  markRead,
  send,
  forward,
  staged,
  removeFile,
  notifyTyping,
  retry,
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
