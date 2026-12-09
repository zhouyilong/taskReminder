<template>
  <div class="chat-thread">
    <header class="chat-thread-header">
      <button class="button ghost chat-back" type="button" @click="closeConversation">‹ 返回</button>
      <div class="chat-thread-title">
        <span class="chat-thread-name" :title="conversation.name">{{ conversation.name }}</span>
        <span class="cell-muted chat-thread-sub">
          <span v-if="conversation.kind === 'direct'" class="chat-dot" :class="{ 'is-online': conversation.peer?.online }"></span>
          {{ subtitle }}
        </span>
      </div>
      <button
        class="button secondary"
        :class="{ 'is-active': conversation.muted }"
        type="button"
        :title="conversation.muted ? '恢复本会话的新消息提醒' : '本会话的新消息不再通知和响铃'"
        :disabled="!online"
        @click="toggleMuted"
      >
        {{ conversation.muted ? "已免打扰" : "免打扰" }}
      </button>
      <button v-if="conversation.kind === 'group'" class="button secondary" type="button" @click="groupInfoId = conversation.id">
        群设置
      </button>
      <button
        v-if="canSearch"
        class="button secondary"
        :class="{ 'is-active': searchOpen }"
        type="button"
        title="搜索本会话的历史消息"
        @click="searchOpen = !searchOpen"
      >
        搜索
      </button>
      <button
        v-if="canHide"
        class="button secondary chat-more"
        type="button"
        title="更多操作"
        aria-label="更多操作"
        :disabled="!online"
        @click.stop="openMoreMenu"
      >
        ⋯
      </button>
    </header>

    <div class="chat-body">
      <ChatSearchPanel
        v-if="searchOpen"
        :conversation-id="conversation.id"
        :current-user-id="currentUserId"
        @close="searchOpen = false"
        @jump="jumpFromSearch"
      />

      <div ref="scroller" class="chat-messages" @scroll="onScroll">
        <div v-if="thread?.capped" class="chat-load-more chat-capped">
          <span class="cell-muted">已显示最近 {{ MAX_THREAD_MESSAGES }} 条消息</span>
          <button v-if="canSearch" class="button ghost" type="button" @click="searchOpen = true">搜索更早的消息</button>
        </div>
        <div v-else-if="thread?.hasMore" class="chat-load-more">
          <button class="button ghost" type="button" :disabled="thread.loadingOlder" @click="older">
            {{ thread.loadingOlder ? "正在加载…" : "加载更早的消息" }}
          </button>
        </div>
        <div v-if="thread?.error" class="chat-load-more">
          <span class="chat-error" role="alert">{{ thread.error }}</span>
          <button class="button ghost" type="button" @click="loadLatest(conversation.id)">重试</button>
        </div>
        <div v-if="!thread?.loaded && thread?.loading" class="chat-hint">正在加载消息…</div>
        <div v-else-if="thread?.loaded && !rows.length && !outgoing.length" class="chat-hint">还没有消息，说点什么吧</div>

        <template v-for="row in rows" :key="row.key">
          <div v-if="row.type === 'time'" class="chat-divider">{{ row.label }}</div>
          <div
            v-else-if="row.type === 'notice'"
            class="chat-notice"
            :class="{ 'is-highlight': highlighted === row.messageId }"
            :data-message-id="row.messageId"
            @contextmenu.prevent.stop="row.messageId && openNoticeMenu($event, row.messageId)"
          >
            {{ row.text }}
          </div>
          <div
            v-else
            class="chat-row"
            :class="{ 'is-own': row.own, 'is-highlight': highlighted === row.message.id }"
            :data-message-id="row.message.id"
          >
            <span v-if="!row.own" class="chat-avatar is-small" aria-hidden="true">{{ avatarText(row.message.senderName) }}</span>
            <div class="chat-column">
              <span v-if="row.showSender" class="chat-sender">{{ row.message.senderName }}</span>
              <div class="chat-line">
                <div class="chat-bubble" @contextmenu.prevent.stop="openMenu($event, row.message)">
                  <button v-if="row.message.replyTo" class="chat-quote" type="button" @click="jumpTo(row.message.replyTo.id)">
                    <strong>{{ row.message.replyTo.senderName }}</strong>
                    <span>{{ quoteText(row.message.replyTo) }}</span>
                  </button>
                  <ChatMessageContent v-if="row.message.msgType === 'text'" :content="row.message.content" />
                  <span v-else class="cell-muted">当前版本暂不支持这类消息，请升级应用</span>
                </div>
                <div class="chat-actions">
                  <button
                    v-for="action in actionsFor(row.message)"
                    :key="action.label"
                    class="chat-action"
                    type="button"
                    @click="action.action()"
                  >
                    {{ action.label }}
                  </button>
                </div>
              </div>
            </div>
          </div>
        </template>

        <div v-if="thread?.hasNewer" class="chat-load-more chat-newer">
          <span v-if="thread.loadingNewer" class="cell-muted">正在加载…</span>
          <button class="button secondary" type="button" :disabled="thread.loading" @click="returnToLatest">
            回到最新消息
          </button>
        </div>

        <div v-for="item in outgoing" v-show="!thread?.hasNewer" :key="item.clientMsgId" class="chat-row is-own is-pending">
          <div class="chat-column">
            <div class="chat-line">
              <div class="chat-bubble">
                <div v-if="item.replyTo" class="chat-quote">
                  <strong>{{ item.replyTo.senderName }}</strong>
                  <span>{{ quoteText(item.replyTo) }}</span>
                </div>
                <ChatMessageContent :content="item.content" />
              </div>
            </div>
            <div v-if="item.status === 'sending'" class="chat-send-state">发送中…</div>
            <div v-else class="chat-send-state is-failed" role="alert">
              <span>{{ item.error || "发送失败" }}</span>
              <button class="chat-action is-danger" type="button" :disabled="!online" @click="retry(conversation.id, item.clientMsgId)">重试</button>
              <button class="chat-action" type="button" @click="discardPending(conversation.id, item.clientMsgId)">删除</button>
            </div>
          </div>
        </div>
      </div>

    </div>

    <form class="chat-composer" @submit.prevent="submit">
      <div v-if="reply" class="chat-reply-bar">
        <span class="chat-reply-text">回复 <strong>{{ reply.senderName }}</strong>：{{ quoteText(reply) }}</span>
        <button class="chat-action" type="button" title="取消引用" @click="replies[conversation.id] = null">✕</button>
      </div>
      <div class="chat-input-row">
        <textarea
          ref="input"
          v-model="draft"
          class="chat-input"
          rows="1"
          :disabled="Boolean(blockedReason)"
          :placeholder="blockedReason || '输入消息，Enter 发送，Shift+Enter 换行'"
          aria-label="消息内容"
          @keydown.enter="onEnter"
          @keydown.esc="onEscape"
          @input="resize"
        ></textarea>
        <button class="button" type="submit" :disabled="!canSend">发送</button>
      </div>
      <span v-if="length > MAX_MESSAGE_CHARS - 200" class="chat-count" :class="{ 'is-over': length > MAX_MESSAGE_CHARS }">
        {{ length }} / {{ MAX_MESSAGE_CHARS }}
      </span>
    </form>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import ChatMessageContent from "./ChatMessageContent.vue";
import ChatSearchPanel from "./ChatSearchPanel.vue";
import {
  avatarText,
  buildMessageRows,
  canHide as canHideMessage,
  canRecall,
  MAX_MESSAGE_CHARS,
  MAX_THREAD_MESSAGES,
  quoteText,
  todoDraftFromMessage,
  toReplyPreview
} from "../chat";
import { copyText } from "../clipboard";
import { errorMessage } from "../format";
import { useChat } from "../composables/useChat";
import { useContextMenu, type ContextMenuItem } from "../composables/useContextMenu";
import { useDialogs } from "../composables/useDialogs";
import { useNow } from "../composables/useNow";
import type { ChatConversation, ChatMessage } from "../types";

// 由父组件按会话 ID 设置 key，切换会话即重新挂载。
const props = defineProps<{ conversation: ChatConversation }>();

const {
  online,
  currentUserId,
  threads,
  pending,
  drafts,
  replies,
  groupInfoId,
  canHide,
  canSearch,
  closeConversation,
  loadLatest,
  loadOlder,
  loadNewer,
  loadAround,
  backToLatest,
  hideMessages,
  clearConversation,
  markRead,
  send,
  retry,
  discardPending,
  recall,
  setMuted
} = useChat();
const { showContextMenu } = useContextMenu();
const { openTaskDraft, confirmAction } = useDialogs();
// 撤回按钮有 2 分钟时限，需要比默认更勤地刷新。
const now = useNow(5_000);

const id = props.conversation.id;
const scroller = ref<HTMLElement | null>(null);
const input = ref<HTMLTextAreaElement | null>(null);
const highlighted = ref<number | null>(null);
const searchOpen = ref(false);
/** 停在底部时新消息自动跟随，并上报已读。 */
let atBottom = true;
let highlightTimer: number | undefined;

const thread = computed(() => threads[id]);
const outgoing = computed(() => pending[id] ?? []);
const reply = computed(() => replies[id] ?? null);
const rows = computed(() =>
  buildMessageRows(thread.value?.messages ?? [], {
    currentUserId: currentUserId.value,
    direct: props.conversation.kind === "direct",
    now: now.value
  })
);
const draft = computed({
  get: () => drafts[id] ?? "",
  set: value => {
    drafts[id] = value;
  }
});
const length = computed(() => Array.from(draft.value).length);
const blockedReason = computed(() => {
  if (!online.value) return "云端已离线，暂不可发送消息";
  if (props.conversation.kind === "direct" && !props.conversation.peer) return "对方账号已删除，无法发送消息";
  return "";
});
const canSend = computed(
  () => !blockedReason.value && Boolean(draft.value.trim()) && length.value <= MAX_MESSAGE_CHARS
);
const subtitle = computed(() => {
  const conversation = props.conversation;
  if (conversation.kind === "direct") {
    if (!conversation.peer) return "账号已删除";
    return conversation.peer.online ? "在线" : "离线";
  }
  if (conversation.kind === "channel") return "所有账号可见";
  return `${conversation.memberCount} 人`;
});

const scrollToBottom = () => {
  const element = scroller.value;
  if (element) element.scrollTop = element.scrollHeight;
};

const readIfSeen = () => {
  // 在历史上下文中（下面还有没加载的新消息）不算读到底。
  if (atBottom && thread.value?.loaded && !thread.value.hasNewer && document.hasFocus() && !document.hidden) {
    void markRead(id);
  }
};

/** 加载后让某条消息保持在原来的位置（加载可能从另一端裁掉消息）。 */
const keepAnchor = async (messageId: number | undefined, load: () => Promise<unknown>) => {
  const element = scroller.value;
  const anchor = messageId ? element?.querySelector<HTMLElement>(`[data-message-id="${messageId}"]`) : null;
  const offset = anchor && element ? anchor.offsetTop - element.scrollTop : null;
  await load();
  await nextTick();
  const after = messageId ? element?.querySelector<HTMLElement>(`[data-message-id="${messageId}"]`) : null;
  if (element && after && offset !== null) element.scrollTop = after.offsetTop - offset;
};

const follow = async () => {
  await nextTick();
  if (atBottom) scrollToBottom();
  readIfSeen();
};

// 用拼出的字符串作键：只有末尾消息、待发消息或未读数真的变化时才跟随（行列表每 5 秒会重算一次）。
watch(
  () => [rows.value[rows.value.length - 1]?.key, outgoing.value.length, thread.value?.loaded, props.conversation.unreadCount].join("|"),
  () => void follow()
);

const older = async () => {
  const current = thread.value;
  if (!scroller.value || !current?.hasMore || current.loadingOlder || current.capped) return;
  atBottom = false;
  await keepAnchor(current.messages[0]?.id, () => loadOlder(id));
};

const newer = async () => {
  const current = thread.value;
  if (!current?.hasNewer || current.loadingNewer) return;
  await keepAnchor(current.messages[current.messages.length - 1]?.id, () => loadNewer(id));
};

const onScroll = () => {
  const element = scroller.value;
  if (!element) return;
  atBottom = element.scrollHeight - element.scrollTop - element.clientHeight < 40;
  if (atBottom) {
    if (thread.value?.hasNewer) void newer();
    else readIfSeen();
  } else if (element.scrollTop < 40) void older();
};

const highlight = (messageId: number) => {
  highlighted.value = messageId;
  window.clearTimeout(highlightTimer);
  highlightTimer = window.setTimeout(() => {
    highlighted.value = null;
  }, 1600);
};

const scrollToMessage = (messageId: number) => {
  const element = scroller.value;
  const target = element?.querySelector<HTMLElement>(`[data-message-id="${messageId}"]`);
  if (!element || !target) return false;
  atBottom = false;
  element.scrollTop = target.offsetTop - element.clientHeight / 3;
  highlight(messageId);
  return true;
};

/** 定位到某条消息：不在已加载范围时按它加载上下文（v3.2.4）。 */
const jumpTo = async (messageId: number) => {
  if (scrollToMessage(messageId)) return;
  atBottom = false;
  const found = await loadAround(id, messageId);
  await nextTick();
  if (!found || !scrollToMessage(messageId)) {
    alert(canSearch.value ? "原消息已被删除或清理。" : "原消息还没有加载，向上翻看更早的消息即可找到。");
  }
};

const jumpFromSearch = (messageId: number) => {
  searchOpen.value = false;
  void jumpTo(messageId);
};

const returnToLatest = async () => {
  atBottom = true;
  await backToLatest(id);
  await nextTick();
  scrollToBottom();
  readIfSeen();
};

const resize = () => {
  const element = input.value;
  if (!element) return;
  element.style.height = "auto";
  element.style.height = `${Math.min(element.scrollHeight + 2, 140)}px`;
};

watch(draft, () => void nextTick(resize));

const submit = async () => {
  if (!canSend.value) return;
  // 在历史上下文中发送：先回到最新，新消息才能接在后面。
  if (thread.value?.hasNewer) await returnToLatest();
  atBottom = true;
  send(id);
  input.value?.focus();
};

const onEnter = (event: KeyboardEvent) => {
  // Shift+Enter 换行；输入法候选上屏的回车不发送。
  if (event.shiftKey || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  submit();
};

const onEscape = (event: KeyboardEvent) => {
  if (!reply.value) return;
  event.stopPropagation();
  replies[id] = null;
};

const startReply = (message: ChatMessage) => {
  replies[id] = toReplyPreview(message);
  void nextTick(() => input.value?.focus());
};

const copy = async (message: ChatMessage) => {
  if (!(await copyText(message.content))) alert("复制失败");
};

const recallMessage = async (message: ChatMessage) => {
  try {
    await recall(id, message.id);
  } catch (error) {
    alert(`撤回失败：${errorMessage(error)}`);
  }
};

const deleteMessage = (messageId: number) =>
  confirmAction({
    title: "删除消息",
    message: "只从你的聊天记录中删除（你的其他设备同步删除），对方仍能看到。确认删除？",
    action: async () => {
      try {
        await hideMessages(id, [messageId]);
      } catch (error) {
        alert(`删除失败：${errorMessage(error)}`);
      }
    }
  });

const openNoticeMenu = (event: MouseEvent, messageId: number) => {
  if (!canHide.value || !online.value) return;
  showContextMenu(event, [{ label: "删除", danger: true, action: () => deleteMessage(messageId) }]);
};

const clearHistory = () =>
  confirmAction({
    title: "清空聊天记录",
    message: `清空「${props.conversation.name}」的全部聊天记录？只清空你自己的记录（你的其他设备同步清空），对方不受影响，且无法恢复。`,
    action: async () => {
      try {
        await clearConversation(id);
      } catch (error) {
        alert(`清空失败：${errorMessage(error)}`);
      }
    }
  });

const openMoreMenu = (event: MouseEvent) =>
  showContextMenu(event, [{ label: "清空聊天记录", danger: true, action: () => clearHistory() }]);

const actionsFor = (message: ChatMessage): ContextMenuItem[] => {
  const items: ContextMenuItem[] = [];
  if (message.msgType === "text") {
    if (!blockedReason.value) items.push({ label: "回复", action: () => startReply(message) });
    items.push({ label: "复制", action: () => void copy(message) });
    items.push({ label: "转为待办", action: () => openTaskDraft(todoDraftFromMessage(message)) });
  }
  const groupOwner = props.conversation.kind === "group" && props.conversation.myRole === "owner";
  if (online.value && canRecall(message, { currentUserId: currentUserId.value, groupOwner, now: now.value.getTime() })) {
    items.push({ label: "撤回", danger: true, action: () => void recallMessage(message) });
  }
  if (canHide.value && online.value && canHideMessage(message)) {
    items.push({ label: "删除", danger: true, action: () => deleteMessage(message.id) });
  }
  return items;
};

const openMenu = (event: MouseEvent, message: ChatMessage) => showContextMenu(event, actionsFor(message));

const toggleMuted = async () => {
  try {
    await setMuted(id, !props.conversation.muted);
  } catch (error) {
    alert(`设置免打扰失败：${errorMessage(error)}`);
  }
};

onMounted(() => {
  window.addEventListener("focus", readIfSeen);
  resize();
  void follow();
});

onBeforeUnmount(() => {
  window.removeEventListener("focus", readIfSeen);
  window.clearTimeout(highlightTimer);
});
</script>
