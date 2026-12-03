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
    </header>

    <div ref="scroller" class="chat-messages" @scroll="onScroll">
      <div v-if="thread?.hasMore" class="chat-load-more">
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
        <div v-else-if="row.type === 'notice'" class="chat-notice">{{ row.text }}</div>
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

      <div v-for="item in outgoing" :key="item.clientMsgId" class="chat-row is-own is-pending">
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
import {
  avatarText,
  buildMessageRows,
  canRecall,
  MAX_MESSAGE_CHARS,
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
  closeConversation,
  loadLatest,
  loadOlder,
  markRead,
  send,
  retry,
  discardPending,
  recall,
  setMuted
} = useChat();
const { showContextMenu } = useContextMenu();
const { openTaskDraft } = useDialogs();
// 撤回按钮有 2 分钟时限，需要比默认更勤地刷新。
const now = useNow(5_000);

const id = props.conversation.id;
const scroller = ref<HTMLElement | null>(null);
const input = ref<HTMLTextAreaElement | null>(null);
const highlighted = ref<number | null>(null);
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
  if (atBottom && thread.value?.loaded && document.hasFocus() && !document.hidden) void markRead(id);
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
  const element = scroller.value;
  if (!element || !thread.value?.hasMore || thread.value.loadingOlder) return;
  atBottom = false;
  const fromBottom = element.scrollHeight - element.scrollTop;
  await loadOlder(id);
  await nextTick();
  element.scrollTop = element.scrollHeight - fromBottom;
};

const onScroll = () => {
  const element = scroller.value;
  if (!element) return;
  atBottom = element.scrollHeight - element.scrollTop - element.clientHeight < 40;
  if (atBottom) readIfSeen();
  else if (element.scrollTop < 40) void older();
};

const jumpTo = (messageId: number) => {
  const element = scroller.value;
  const target = element?.querySelector<HTMLElement>(`[data-message-id="${messageId}"]`);
  if (!element || !target) {
    alert("原消息还没有加载，向上翻看更早的消息即可找到。");
    return;
  }
  atBottom = false;
  element.scrollTop = target.offsetTop - element.clientHeight / 3;
  highlighted.value = messageId;
  window.clearTimeout(highlightTimer);
  highlightTimer = window.setTimeout(() => {
    highlighted.value = null;
  }, 1600);
};

const resize = () => {
  const element = input.value;
  if (!element) return;
  element.style.height = "auto";
  element.style.height = `${Math.min(element.scrollHeight + 2, 140)}px`;
};

watch(draft, () => void nextTick(resize));

const submit = () => {
  if (!canSend.value) return;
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
