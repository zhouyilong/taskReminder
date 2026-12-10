<template>
  <div class="chat-page">
    <div class="page-header">
      <div>
        <h1 class="page-title">在线聊天</h1>
        <p class="page-subtitle">以当前登录账号（{{ user?.nickname || user?.username }}）收发消息，可与桌面端互发测试；下方调试面板显示实时事件流。</p>
      </div>
      <div class="btn-group">
        <span class="chip" :class="streamChip.kind" :title="streamError">{{ streamChip.label }}</span>
        <button v-if="enabled" class="btn btn-sm" type="button" :disabled="streamState === 'connecting'" @click="connect">重连</button>
        <button v-if="enabled" class="btn btn-sm" type="button" :disabled="streamState === 'stopped'" @click="disconnect">断开</button>
      </div>
    </div>

    <div v-if="loadError" class="notice is-danger">{{ loadError }}</div>
    <div v-else-if="enabled === false" class="notice">云端服务未开启聊天（环境变量 <code>CHAT_ENABLED=false</code>）。</div>
    <div v-else-if="enabled === null" class="muted">加载中…</div>

    <template v-if="enabled">
      <section class="card chat-layout">
        <aside class="chat-side">
          <div class="chat-side-actions">
            <select class="select" :value="''" title="发起私聊" @change="startDirect(($event.target as HTMLSelectElement).value); ($event.target as HTMLSelectElement).value = ''">
              <option value="">发起私聊…</option>
              <option v-for="person in otherContacts" :key="person.id" :value="person.id">
                {{ person.nickname || person.username }}（@{{ person.username }}）{{ person.online ? " · 在线" : "" }}
              </option>
            </select>
            <button class="btn btn-sm" type="button" @click="groupOpen = true">新建群聊</button>
          </div>
          <ul class="chat-list">
            <li v-if="!conversations.length" class="muted chat-list-empty">还没有会话</li>
            <li v-for="item in conversations" :key="item.id">
              <button class="chat-item" :class="{ 'is-active': item.id === activeId }" type="button" @click="openConversation(item.id)">
                <span class="chat-item-head">
                  <span v-if="item.kind === 'direct'" class="dot" :class="{ 'is-online': item.peer?.online }"></span>
                  <span class="chat-item-name">{{ conversationTitle(item) }}</span>
                  <span v-if="item.unreadCount" class="chip is-danger chat-unread">{{ item.unreadCount }}</span>
                </span>
                <span class="chat-item-preview">{{ messagePreview(item.lastMessage) || "暂无消息" }}</span>
              </button>
            </li>
          </ul>
        </aside>

        <div class="chat-main">
          <template v-if="activeConversation">
            <header class="chat-main-header">
              <span class="cell-title">{{ conversationTitle(activeConversation) }}</span>
              <span class="muted">
                {{ kindLabel(activeConversation.kind) }}<template v-if="activeConversation.kind !== 'direct'"> · {{ activeConversation.memberCount }} 人</template>
              </span>
              <span class="mono faint chat-id" :title="activeConversation.id">{{ activeConversation.id }}</span>
            </header>
            <div ref="scroller" class="chat-messages">
              <button v-if="hasMore" class="btn btn-sm chat-older" type="button" :disabled="loadingMessages" @click="loadOlder">加载更早的消息</button>
              <div v-for="message in messages" :key="message.id" class="msg" :class="{ 'is-mine': message.senderId === currentUserId, 'is-system': message.msgType === 'system' }">
                <div class="msg-meta">
                  <span>{{ message.msgType === "system" ? "系统" : message.senderName }}</span>
                  <span class="faint">#{{ message.id }} · {{ formatDateTime(message.createdAt, true) }}</span>
                  <button
                    v-if="message.senderId === currentUserId && !message.recalledAt"
                    class="msg-action"
                    type="button"
                    @click="doRecall(message.id)"
                  >撤回</button>
                </div>
                <div class="msg-body">
                  <span v-if="message.recalledAt" class="faint">消息已撤回</span>
                  <template v-else>
                    <span v-if="message.replyTo" class="msg-quote">引用 {{ message.replyTo.senderName }}：{{ message.replyTo.recalled ? "已撤回" : message.replyTo.content }}</span>
                    <span class="msg-text">{{ messageText(message) }}</span>
                  </template>
                </div>
              </div>
              <div v-for="item in pending" :key="item.clientMsgId" class="msg is-mine is-pending">
                <div class="msg-meta">
                  <span>{{ item.status === "sending" ? "发送中…" : "发送失败" }}</span>
                  <span v-if="item.error" class="danger-text">{{ item.error }}</span>
                  <template v-if="item.status === 'failed'">
                    <button class="msg-action" type="button" @click="retry(item.clientMsgId)">重试</button>
                    <button class="msg-action" type="button" @click="discard(item.clientMsgId)">放弃</button>
                  </template>
                </div>
                <div class="msg-body"><span class="msg-text">{{ item.content }}</span></div>
              </div>
              <div v-if="!messages.length && !pending.length" class="muted chat-list-empty">{{ loadingMessages ? "加载中…" : "还没有消息" }}</div>
            </div>
            <form class="chat-composer" @submit.prevent="submit">
              <textarea
                v-model="draft"
                class="textarea"
                rows="2"
                placeholder="输入消息，Enter 发送，Shift+Enter 换行"
                @keydown.enter.exact.prevent="submit"
              />
              <button class="btn btn-primary" type="submit" :disabled="!draft.trim()">发送</button>
            </form>
          </template>
          <div v-else class="muted chat-placeholder">选择左侧会话，或发起私聊</div>
        </div>
      </section>

      <section class="card card-body debug">
        <div class="debug-head">
          <button class="btn btn-ghost btn-sm" type="button" @click="debugOpen = !debugOpen">{{ debugOpen ? "▾" : "▸" }} 调试面板</button>
          <span class="muted">
            {{ streamDetail }} · 共 {{ eventCount }} 条事件
          </span>
          <span class="spacer" />
          <label class="check"><input v-model="hidePing" type="checkbox" />隐藏同步事件</label>
          <button class="btn btn-sm" type="button" @click="clearLog">清空日志</button>
        </div>
        <div v-if="debugOpen" class="table-wrap debug-log">
          <table class="table">
            <thead>
              <tr>
                <th style="width: 150px">时间</th>
                <th style="width: 110px">事件</th>
                <th>载荷</th>
              </tr>
            </thead>
            <tbody>
              <tr v-if="!visibleLog.length">
                <td colspan="3" class="table-empty">还没有事件</td>
              </tr>
              <tr v-for="entry in visibleLog" :key="entry.seq">
                <td class="cell-time">{{ formatDateTime(entry.at, true) }}</td>
                <td><span class="chip" :class="entry.event === 'chat' ? 'is-primary' : entry.event.startsWith('(') ? 'is-warning' : ''">{{ entry.event }}</span></td>
                <td class="mono debug-data">{{ entry.data }}</td>
              </tr>
            </tbody>
          </table>
        </div>
      </section>
    </template>

    <Modal :open="groupOpen" title="新建群聊" @close="groupOpen = false">
      <form id="group-form" class="form-grid" @submit.prevent="submitGroup">
        <label class="field span-2">
          <span class="field-label">群名称</span>
          <input v-model="groupName" class="input" maxlength="40" required />
        </label>
        <div class="field span-2">
          <span class="field-label">成员</span>
          <div class="chips">
            <label v-for="person in otherContacts" :key="person.id" class="check">
              <input v-model="groupMembers" type="checkbox" :value="person.id" />{{ person.nickname || person.username }}
            </label>
          </div>
        </div>
      </form>
      <template #footer>
        <button class="btn" type="button" @click="groupOpen = false">取消</button>
        <button class="btn btn-primary" type="submit" form="group-form" :disabled="!groupName.trim()">创建</button>
      </template>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onMounted, onBeforeUnmount, ref, watch } from "vue";
import Modal from "../components/Modal.vue";
import { useAuth } from "../composables/useAuth";
import { useChatConsole } from "../composables/useChatConsole";
import { useToast } from "../composables/useToast";
import type { ChatConversationKind } from "../types";
import { conversationTitle, messagePreview, messageText } from "../utils/chat";
import { formatDateTime } from "../utils/format";

const { user } = useAuth();
const toast = useToast();
const {
  currentUserId,
  enabled,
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
  openConversation,
  loadOlder,
  send,
  retry,
  discard,
  recall,
  openDirect,
  createGroup,
  connect,
  disconnect,
  clearLog
} = useChatConsole();

const draft = ref("");
const scroller = ref<HTMLElement | null>(null);
const debugOpen = ref(true);
const hidePing = ref(true);
const groupOpen = ref(false);
const groupName = ref("");
const groupMembers = ref<string[]>([]);
const now = ref(Date.now());
const clock = setInterval(() => (now.value = Date.now()), 1000);
onBeforeUnmount(() => clearInterval(clock));

const otherContacts = computed(() => contacts.value.filter((person) => person.id !== currentUserId.value));
const visibleLog = computed(() => (hidePing.value ? eventLog.value.filter((entry) => entry.event !== "sync") : eventLog.value));

const streamChip = computed(() => {
  switch (streamState.value) {
    case "connected":
      return { label: "实时连接正常", kind: "is-success" };
    case "connecting":
      return { label: "正在连接…", kind: "is-primary" };
    case "waiting":
      return { label: "连接中断，等待重连", kind: "is-warning" };
    case "stopped":
      return { label: "已断开", kind: "is-danger" };
    default:
      return { label: "未连接", kind: "" };
  }
});

const streamDetail = computed(() => {
  if (streamState.value === "connected" && connectedAt.value) {
    return `已连接 ${Math.max(0, Math.round((now.value - connectedAt.value) / 1000))} 秒`;
  }
  if (streamState.value === "waiting" && retryAt.value) {
    return `${Math.max(0, Math.ceil((retryAt.value - now.value) / 1000))} 秒后重连${streamError.value ? `（${streamError.value}）` : ""}`;
  }
  return streamError.value || streamChip.value.label;
});

const kindLabel = (kind: ChatConversationKind) => (kind === "direct" ? "私聊" : kind === "channel" ? "公共频道" : "群聊");

const scrollToBottom = async () => {
  await nextTick();
  const el = scroller.value;
  if (el) el.scrollTop = el.scrollHeight;
};

watch(
  () => [activeId.value, messages.value[messages.value.length - 1]?.id, pending.value.length],
  () => void scrollToBottom()
);

const submit = async () => {
  const text = draft.value;
  if (!text.trim()) return;
  draft.value = "";
  await send(text);
};

const startDirect = async (peerUserId: string) => {
  if (!peerUserId) return;
  try {
    await openDirect(peerUserId);
  } catch (error) {
    toast.error(error);
  }
};

const submitGroup = async () => {
  try {
    await createGroup(groupName.value.trim(), groupMembers.value);
    groupOpen.value = false;
    groupName.value = "";
    groupMembers.value = [];
  } catch (error) {
    toast.error(error);
  }
};

const doRecall = async (messageId: number) => {
  try {
    await recall(messageId);
  } catch (error) {
    toast.error(error);
  }
};

onMounted(() => void load());
</script>

<style scoped>
.chat-page {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.chat-layout {
  display: grid;
  grid-template-columns: 280px minmax(0, 1fr);
  height: min(640px, calc(100vh - 260px));
  min-height: 420px;
  overflow: hidden;
}

.chat-side {
  display: flex;
  flex-direction: column;
  min-height: 0;
  border-right: 1px solid var(--border);
}

.chat-side-actions {
  display: flex;
  gap: 6px;
  padding: 10px;
  border-bottom: 1px solid var(--border);
}

.chat-side-actions .select {
  flex: 1;
  min-width: 0;
}

.chat-list {
  flex: 1;
  margin: 0;
  padding: 6px;
  list-style: none;
  overflow-y: auto;
}

.chat-list-empty {
  padding: 16px;
  text-align: center;
}

.chat-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  width: 100%;
  padding: 8px 10px;
  border: none;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-base);
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.chat-item:hover {
  background: var(--bg-hover);
}

.chat-item.is-active {
  background: var(--primary-soft);
}

.chat-item-head {
  display: flex;
  align-items: center;
  gap: 6px;
}

.chat-item-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--text-title);
  font-weight: var(--weight-semibold);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chat-item-preview {
  overflow: hidden;
  color: var(--text-muted);
  font-size: var(--font-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chat-unread {
  height: 18px;
  padding: 0 6px;
}

.dot {
  flex: none;
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--text-faint);
}

.dot.is-online {
  background: var(--success);
}

.chat-main {
  display: flex;
  flex-direction: column;
  min-width: 0;
  min-height: 0;
}

.chat-main-header {
  display: flex;
  align-items: baseline;
  gap: 10px;
  padding: 12px 16px;
  border-bottom: 1px solid var(--border);
}

.chat-id {
  margin-left: auto;
  overflow: hidden;
  font-size: var(--font-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.chat-messages {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 10px;
  padding: 14px 16px;
  overflow-y: auto;
}

.chat-older {
  align-self: center;
}

.msg {
  display: flex;
  flex-direction: column;
  gap: 3px;
  max-width: 78%;
}

.msg.is-mine {
  align-self: flex-end;
  align-items: flex-end;
}

.msg.is-system {
  align-self: center;
  align-items: center;
}

.msg.is-pending {
  opacity: 0.7;
}

.msg-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.msg-body {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 8px 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-muted);
}

.msg.is-mine .msg-body {
  border-color: var(--primary-border);
  background: var(--primary-soft);
}

.msg-text {
  white-space: pre-wrap;
  word-break: break-word;
}

.msg-quote {
  padding-left: 8px;
  border-left: 2px solid var(--border-strong);
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.msg-action {
  padding: 0;
  border: none;
  background: none;
  color: var(--primary-text);
  font: inherit;
  cursor: pointer;
}

.chat-composer {
  display: flex;
  align-items: flex-end;
  gap: 8px;
  padding: 10px 16px;
  border-top: 1px solid var(--border);
}

.chat-composer .textarea {
  flex: 1;
  resize: vertical;
}

.chat-placeholder {
  margin: auto;
}

.debug-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.debug-head .spacer {
  flex: 1;
}

.debug-log {
  max-height: 320px;
  margin-top: 10px;
  overflow-y: auto;
}

.debug-data {
  font-size: var(--font-meta);
  white-space: pre-wrap;
  word-break: break-all;
}

@media (max-width: 860px) {
  .chat-layout {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: 220px minmax(0, 1fr);
    height: auto;
  }

  .chat-side {
    border-right: none;
    border-bottom: 1px solid var(--border);
  }

  .chat-main {
    min-height: 420px;
  }

  .msg {
    max-width: 92%;
  }
}
</style>
