<template>
  <div class="chat-thread">
    <header class="chat-thread-header">
      <button class="chat-icon-btn chat-back" type="button" title="返回会话列表" aria-label="返回" @click="closeConversation">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.back" /></svg>
      </button>
      <div class="chat-thread-title">
        <span class="chat-thread-name" :title="conversation.name">{{ conversation.name }}</span>
        <span v-if="typingLabel" class="chat-thread-sub chat-typing" role="status">{{ typingLabel }}</span>
        <span v-else class="cell-muted chat-thread-sub">
          <span v-if="conversation.kind === 'direct'" class="chat-dot" :class="{ 'is-online': conversation.peer?.online }"></span>
          {{ subtitle }}
        </span>
      </div>
      <div class="chat-thread-actions">
        <button
          v-if="callable"
          class="chat-icon-btn chat-call-button"
          type="button"
          title="语音通话"
          aria-label="语音通话"
          :disabled="!online || calling"
          @click="startCall"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="PHONE_ICON" /></svg>
        </button>
        <button
          v-if="!transfer"
          class="chat-icon-btn"
          :class="{ 'is-active': conversation.muted }"
          type="button"
          :title="conversation.muted ? '已免打扰，点击恢复本会话的新消息提醒' : '免打扰：本会话的新消息不再通知和响铃'"
          :aria-label="conversation.muted ? '已免打扰' : '免打扰'"
          :aria-pressed="conversation.muted"
          :disabled="!online"
          @click="toggleMuted"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="conversation.muted ? CHAT_ICONS.bellOff : CHAT_ICONS.bell" /></svg>
        </button>
        <button
          v-if="canDrive"
          class="chat-icon-btn"
          :class="{ 'is-active': driveOpen }"
          type="button"
          :title="transfer ? '微盘：只有你自己能看到的文件与传过的文件' : '微盘：本会话共享的文件与聊天文件'"
          aria-label="微盘"
          :aria-pressed="driveOpen"
          @click="toggleDrive"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.drive" /></svg>
        </button>
        <button
          v-if="canSearch"
          class="chat-icon-btn"
          :class="{ 'is-active': searchOpen }"
          type="button"
          :title="shortcutText('搜索本会话的历史消息（Ctrl+F）')"
          aria-label="搜索"
          :aria-pressed="searchOpen"
          @click="toggleSearch"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.search" /></svg>
        </button>
        <button
          v-if="conversation.kind === 'group'"
          class="chat-icon-btn"
          type="button"
          title="群设置：成员、群名与群头像"
          aria-label="群设置"
          @click="groupInfoId = conversation.id"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.users" /></svg>
        </button>
        <button
          v-if="canHide"
          class="chat-icon-btn"
          type="button"
          title="更多操作"
          aria-label="更多操作"
          :disabled="!online"
          @click.stop="openMoreMenu"
        >
          <svg class="is-dots" viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.more" /></svg>
        </button>
      </div>
    </header>

    <ChatPinBar :pins="pinnedMessages" :disabled="!online" @jump="jumpTo" @unpin="togglePin($event, false)" />

    <div class="chat-body">
      <ChatSearchPanel
        v-if="searchOpen"
        :conversation-id="conversation.id"
        :current-user-id="currentUserId"
        @close="searchOpen = false"
        @jump="jumpFromSearch"
      />
      <ChatDrivePanel v-if="driveOpen" ref="drivePanel" :conversation="conversation" @close="driveOpen = false" @locate="locateFromDrive" />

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
        <div v-else-if="thread?.loaded && !rows.length && !outgoing.length" class="chat-hint">
          {{ transfer ? "把文字、图片或文件发到这里，登录同一账号的其他设备都能收到" : "还没有消息，说点什么吧" }}
        </div>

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
            <ChatAvatar v-if="!row.own" class="is-small" :name="row.message.senderName" :avatar="avatars.get(row.message.senderId ?? '')" />
            <div class="chat-column">
              <span v-if="row.showSender" class="chat-sender">{{ row.message.senderName }}</span>
              <div class="chat-line">
                <div
                  class="chat-bubble"
                  :class="{ 'is-media': row.message.msgType === 'image' && row.message.attachment?.available }"
                  @contextmenu.prevent.stop="openMenu($event, row.message)"
                >
                  <button v-if="row.message.replyTo" class="chat-quote" type="button" @click="jumpTo(row.message.replyTo.id)">
                    <strong>{{ row.message.replyTo.senderName }}</strong>
                    <span>{{ quoteText(row.message.replyTo) }}</span>
                  </button>
                  <ChatMessageContent v-if="row.message.msgType === 'text'" :content="row.message.content" />
                  <ChatAttachmentView
                    v-else-if="row.message.msgType === 'image' || row.message.msgType === 'file'"
                    :source="{ conversationId: conversation.id, messageId: row.message.id }"
                    :message-id="row.message.id"
                    :msg-type="row.message.msgType"
                    :name="row.message.content"
                    :attachment="row.message.attachment"
                    @preview="preview = $event"
                    @resize="follow"
                  />
                  <component
                    :is="callable ? 'button' : 'span'"
                    v-else-if="row.message.msgType === 'call'"
                    class="chat-call-record"
                    :class="{ 'is-missed': !row.own && row.message.call?.result !== 'completed' }"
                    :type="callable ? 'button' : undefined"
                    :title="callable ? '点击重新呼叫' : undefined"
                    @click="startCall"
                  >
                    <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="PHONE_ICON" /></svg>
                    {{ row.message.call ? callResultText(row.message.call, row.own) : row.message.content }}
                  </component>
                  <span v-else class="cell-muted">当前版本暂不支持这类消息，请升级应用</span>
                </div>
                <div class="chat-actions">
                  <button
                    v-for="action in actionsFor(row.message).filter(item => !item.menuOnly)"
                    :key="action.label"
                    class="chat-action"
                    :class="{ 'is-danger': action.danger }"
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
                <img
                  v-if="item.attachment?.previewUrl"
                  class="chat-image-img is-pending"
                  :src="item.attachment.previewUrl"
                  :alt="item.attachment.name"
                  @load="follow"
                />
                <div v-else-if="item.attachment" class="chat-file is-pending">
                  <span class="chat-file-icon" aria-hidden="true">{{ fileBadge(item.attachment.name) }}</span>
                  <span class="chat-file-body">
                    <span class="chat-file-name" :title="item.attachment.name">{{ item.attachment.name }}</span>
                    <span class="chat-file-meta">{{ formatFileSize(item.attachment.size) }}</span>
                  </span>
                </div>
                <ChatMessageContent v-else :content="item.content" />
              </div>
            </div>
            <div v-if="item.status === 'queued'" class="chat-send-state">等待发送</div>
            <div v-else-if="item.status === 'sending'" class="chat-send-state">
              {{ item.attachment && !item.attachment.uploaded ? "上传中…" : "发送中…" }}
            </div>
            <div v-else class="chat-send-state is-failed" role="alert">
              <span>{{ item.error || "发送失败" }}</span>
              <button class="chat-action is-danger" type="button" @click="retry(conversation.id, item.clientMsgId)">重试</button>
              <button class="chat-action" type="button" @click="discardPending(conversation.id, item.clientMsgId)">删除</button>
            </div>
          </div>
        </div>
      </div>

      <ChatSnow ref="snow" />
      <button v-if="!atBottom && !thread?.hasNewer && !searchOpen" class="button secondary chat-jump" type="button"
        @click="scrollToBottom">↓ {{ conversation.unreadCount ? conversation.unreadCount + ' 条新消息' : '回到底部' }}</button>
      <div v-if="dragging" class="chat-drop-overlay" aria-hidden="true">
        <span>松开鼠标添加到草稿</span>
      </div>
    </div>

    <ChatForwardModal :source="forwardSource ?? null" :exclude-id="conversation.id" @close="forwardId = null" />
    <DriveSaveModal v-if="driveSources" :sources="driveSources" :conversation-id="id" @close="driveSources = null" @done="notice('已存入微盘')" />
    <DrivePickModal v-if="drivePicking" :conversation-id="id" @close="drivePicking = false" @pick="stageFromDrive" />
    <ChatImageViewer v-if="preview" :initial="preview" :images="images" @close="preview = null" />
    <div v-if="toast" class="chat-toast" role="status">{{ toast }}</div>

    <!-- 大批量发送时首条消息可能已经滚出视口，进度固定在输入框上方。 -->
    <div v-if="upload" class="chat-transfer" role="status">
      <span class="chat-file-name" :title="upload.name">{{ upload.name }}</span>
      <progress :aria-label="upload.name + ' 上传进度'" :value="upload.progress" max="100" />
      <span v-if="upload.progress == null">准备上传…</span>
      <span v-else-if="upload.progress === 100">100% · 等待服务器确认</span>
      <span v-else>上传中 {{ upload.progress }}%</span>
    </div>
    <DownloadBar class="chat-download-bar" />
    <form class="chat-composer" @submit.prevent="submit">
      <div v-if="reply" class="chat-reply-bar">
        <span class="chat-reply-text">回复 <strong>{{ reply.senderName }}</strong>：{{ quoteText(reply) }}</span>
        <button class="chat-icon-btn is-small" type="button" title="取消引用" aria-label="取消引用" @click="replies[conversation.id] = null">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.close" /></svg>
        </button>
      </div>
      <div v-if="files.length" class="chat-staged" aria-label="待发送附件">
        <div v-for="(file, index) in files" :key="index" class="chat-staged-item">
          <button v-if="file.previewUrl" type="button" class="chat-staged-preview"
            @click="preview = { url: file.previewUrl, name: file.name }">
            <img :src="file.previewUrl" :alt="file.name" />
          </button>
          <span v-else class="chat-file-icon">{{ fileBadge(file.name) }}</span>
          <span class="chat-file-body">
            <span class="chat-file-name" :title="file.name">{{ file.name }}</span>
            <span class="chat-file-meta">{{ formatFileSize(file.size) }}</span>
          </span>
          <button type="button" class="chat-icon-btn is-small" title="移除" :aria-label="'移除 ' + file.name" @click="removeFile(id, index)">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.close" /></svg>
          </button>
        </div>
      </div>
      <textarea
        ref="input"
        v-model="draft"
        class="chat-input"
        rows="1"
        :disabled="Boolean(blockedReason)"
        :placeholder="blockedReason || (files.length ? '添加说明（可选），Enter 发送' : online ? '输入消息，Enter 发送，Shift+Enter 换行' : '连接中断，仍可发送：发送失败的消息会在恢复连接后自动重发')"
        aria-label="消息内容"
        @keydown.enter="onEnter"
        @input="onInput"
        @paste="onPaste"
      ></textarea>
      <div class="chat-composer-bar">
        <div class="chat-toolbar">
          <div class="chat-toolbar-anchor">
            <button
              class="chat-tool"
              :class="{ 'is-active': emojiOpen }"
              type="button"
              title="表情"
              aria-label="表情"
              :disabled="Boolean(blockedReason)"
              @mousedown.stop
              @click="emojiOpen = !emojiOpen"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8.5" /><path d="M8.5 14.5c.9 1.3 2.1 2 3.5 2s2.6-.7 3.5-2" /><path d="M9 9.8h.01M15 9.8h.01" stroke-width="2.4" /></svg>
            </button>
            <ChatEmojiPicker v-if="emojiOpen" @select="insertEmoji" />
          </div>
          <template v-if="canSendFiles">
            <button class="chat-tool" type="button" title="添加图片" aria-label="添加图片" :disabled="Boolean(blockedReason)" @click="pickFiles(true)">
              <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3.5" y="5" width="17" height="14" rx="2.5" /><circle cx="9" cy="10" r="1.6" /><path d="M4 17l5-4.5 3.5 3 3-2.5L20 17" /></svg>
            </button>
            <button class="chat-tool" type="button" title="添加文件" aria-label="添加文件" :disabled="Boolean(blockedReason)" @click="pickFiles(false)">
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14 3.5H7.5A2 2 0 0 0 5.5 5.5v13a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V8z" /><path d="M14 3.5V8h4.5" /></svg>
            </button>
            <button v-if="canDrive" class="chat-tool" type="button" title="从微盘选择" aria-label="从微盘选择" :disabled="Boolean(blockedReason)" @click="drivePicking = true">
              <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="WORKBENCH_ICON_PATHS.folder" /></svg>
            </button>
            <span v-if="screenshotSupported" class="chat-tool-split">
              <button class="chat-tool" type="button" title="截图" aria-label="截图" :disabled="Boolean(blockedReason) || capturing" @click="startScreenshot">
                <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6.5" cy="17.5" r="2.6" /><circle cx="17.5" cy="17.5" r="2.6" /><path d="M8 15.4L17.5 4M16 15.4L6.5 4" /></svg>
              </button>
              <button class="chat-tool is-caret" type="button" title="截图选项" aria-label="截图选项" :disabled="Boolean(blockedReason)" @click.stop="openScreenshotMenu">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 10l5 5 5-5" /></svg>
              </button>
            </span>
            <span class="chat-toolbar-hint">支持粘贴截图、拖入文件</span>
          </template>
        </div>
        <span v-if="length > MAX_MESSAGE_CHARS - 200" class="chat-count" :class="{ 'is-over': length > MAX_MESSAGE_CHARS }">
          {{ length }} / {{ MAX_MESSAGE_CHARS }}
        </span>
        <button class="button chat-send" type="submit" :disabled="!canSend" title="发送（Enter）">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.send" /></svg>
          发送
        </button>
      </div>
    </form>
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { UnlistenFn } from "@tauri-apps/api/event";
import ChatImageViewer from "./ChatImageViewer.vue";
import ChatAvatar from "./ChatAvatar.vue";
import ChatAttachmentView from "./ChatAttachmentView.vue";
import ChatEmojiPicker from "./ChatEmojiPicker.vue";
import ChatForwardModal from "./ChatForwardModal.vue";
import ChatMessageContent from "./ChatMessageContent.vue";
import ChatPinBar from "./ChatPinBar.vue";
import ChatSearchPanel from "./ChatSearchPanel.vue";
import ChatSnow from "./ChatSnow.vue";
import DownloadBar from "./DownloadBar.vue";
import { api } from "../api";
import { PHONE_ICON } from "../callView";
import { CHAT_ICONS } from "../chatIcons";
import { snowLevel } from "../chatEffects";
import { insertAt } from "../emoji";
import {
  activeTypers,
  attachmentError,
  attachmentKindFor,
  fileExtension,
  formatFileSize,
  typingText,
  buildMessageRows,
  callResultText,
  canDeleteForEveryone as canDeleteMessageForEveryone,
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
import { safeStorage } from "../safeStorage";
import { screenshotFileName } from "../screenshot";
import { useChat } from "../composables/useChat";
import { useContextMenu, type ContextMenuItem } from "../composables/useContextMenu";
import { useDialogs } from "../composables/useDialogs";
import { useNow } from "../composables/useNow";
import { useDownloads } from "../composables/useDownloads";
import type { ChatAttachment, ChatConversation, ChatMessage } from "../types";
import type { PendingAttachment } from "../chat";
import { WORKBENCH_ICON_PATHS } from "../workbench/icons";
import type { DriveImportSource, DriveNode, DriveSource } from "../workbench/apps/drive/types";
import { shortcutText } from "../platform";

// 微盘界面较大，用到时才加载。
const ChatDrivePanel = defineAsyncComponent(() => import("./ChatDrivePanel.vue"));
const DriveSaveModal = defineAsyncComponent(() => import("../workbench/apps/drive/components/DriveSaveModal.vue"));
const DrivePickModal = defineAsyncComponent(() => import("../workbench/apps/drive/components/DrivePickModal.vue"));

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
  canDeleteForEveryone,
  canSearch,
  canSendFiles,
  screenshotSupported,
  canPinMessage,
  canFavorite,
  canCall,
  canDrive,
  openMessage,
  pins,
  setPin,
  jumpRequest,
  liveMessage,
  effectsEnabled,
  avatars,
  fileLimits,
  typing,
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
  staged,
  removeFile,
  notifyTyping,
  retry,
  discardPending,
  recall,
  setMuted
} = useChat();
const { current: download, message: downloadMessage, saveFile, openFolder: openFileFolder } = useDownloads();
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
const atBottom = ref(true);
let highlightTimer: number | undefined;

const thread = computed(() => threads[id]);
const outgoing = computed(() => pending[id] ?? []);
const upload = computed(() => outgoing.value.find(item =>
  item.status === "sending" && item.attachment && !item.attachment.uploaded
)?.attachment);
const files = computed(() => staged[id] ?? []);
const images = computed(() => thread.value?.messages.filter(message =>
  message.msgType === "image" && message.attachment?.available && !message.recalledAt) ?? []);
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
/** 文件传输助手（v3.2.21）：只有自己，没有免打扰、撤回与“对方”。 */
const transfer = computed(() => props.conversation.kind === "transfer");
const blockedReason = computed(() => {
  if (props.conversation.kind === "direct" && !props.conversation.peer) return "对方账号已删除，无法发送消息";
  return "";
});
const canSend = computed(
  () => !blockedReason.value && (Boolean(draft.value.trim()) || Boolean(files.value.length)) &&
    (!files.value.length || canSendFiles.value) && length.value <= MAX_MESSAGE_CHARS
);
const subtitle = computed(() => {
  const conversation = props.conversation;
  if (conversation.kind === "direct") {
    if (!conversation.peer) return "账号已删除";
    return conversation.peer.online ? "在线" : "离线";
  }
  if (conversation.kind === "channel") return "所有账号可见";
  if (transfer.value) return "在自己的设备之间传文字和文件";
  return `${conversation.memberCount} 人`;
});

const scrollToBottom = () => {
  const element = scroller.value;
  if (element) element.scrollTop = element.scrollHeight;
};

const readIfSeen = () => {
  // 在历史上下文中（下面还有没加载的新消息）不算读到底。
  if (atBottom.value && thread.value?.loaded && !thread.value.hasNewer && document.hasFocus() && !document.hidden) {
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
  if (atBottom.value) scrollToBottom();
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
  atBottom.value = false;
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
  atBottom.value = element.scrollHeight - element.scrollTop - element.clientHeight < 40;
  if (atBottom.value) {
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
  atBottom.value = false;
  element.scrollTop = target.offsetTop - element.clientHeight / 3;
  highlight(messageId);
  return true;
};

/** 定位到某条消息：不在已加载范围时按它加载上下文（v3.2.4）。 */
const jumpTo = async (messageId: number) => {
  if (scrollToMessage(messageId)) return;
  atBottom.value = false;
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
  atBottom.value = true;
  await backToLatest(id);
  await nextTick();
  scrollToBottom();
  readIfSeen();
};

const resize = () => {
  const element = input.value;
  if (!element) return;
  element.style.height = "auto";
  element.style.height = `${Math.min(element.scrollHeight + 2, 200)}px`;
};

watch(draft, () => void nextTick(resize));
watch(() => [upload.value?.name, Boolean(download.value || downloadMessage.value)], () => void follow());

const submit = async () => {
  if (!canSend.value) return;
  // 在历史上下文中发送：先回到最新，新消息才能接在后面。
  if (thread.value?.hasNewer) {
    if (thread.value.loading) return;
    await returnToLatest();
    if (thread.value?.hasNewer) return;
  }
  atBottom.value = true;
  if (!input.value) return;
  send(id);
  await nextTick();
  scrollToBottom();
  input.value?.focus();
};

const onEnter = (event: KeyboardEvent) => {
  // Shift+Enter 换行；输入法候选上屏的回车不发送。
  if (event.shiftKey || event.isComposing || event.keyCode === 229) return;
  event.preventDefault();
  submit();
};

// ---- v3.2.6：表情、图片与文件、正在输入 ----
const emojiOpen = ref(false);
const preview = ref<{ url: string; name: string; messageId?: number } | null>(null);
const dragging = ref(false);
// “正在输入”6 秒过期，需要秒级刷新。
const typingNow = useNow(1_000);
const typingLabel = computed(() =>
  typingText(activeTypers(typing[id], typingNow.value.getTime()), props.conversation.kind === "direct")
);

const fileBadge = (name: string) => (fileExtension(name) || "文件").slice(0, 4).toUpperCase();

const onInput = () => {
  resize();
  if (draft.value.trim() && !transfer.value) notifyTyping(id);
};

const insertEmoji = (emoji: string) => {
  const element = input.value;
  const start = element?.selectionStart ?? draft.value.length;
  const end = element?.selectionEnd ?? start;
  const next = insertAt(draft.value, emoji, start, end);
  draft.value = next.text;
  void nextTick(() => {
    element?.focus();
    element?.setSelectionRange(next.cursor, next.cursor);
    resize();
  });
};

const closeEmoji = () => {
  emojiOpen.value = false;
};

// 文件只进入当前会话草稿。选取、拖入的图片在本机预览，点击发送前不上传。
let disposed = false;
const stageFiles = (attachments: PendingAttachment[]) => {
  if (disposed || blockedReason.value || !canSendFiles.value) return;
  const errors: string[] = [];
  for (const file of attachments) {
    const error = attachmentError(file.kind, file.size, fileLimits.value);
    if (error) {
      errors.push(`${file.name}：${error}`);
      continue;
    }
    const list = (staged[id] ??= []);
    if (file.kind === "image" && file.clipboardFile) file.previewUrl = URL.createObjectURL(file.clipboardFile);
    list.push(file);
    if (file.kind === "image" && file.path) {
      const entry = staged[id][list.length - 1];
      void api.chatPreviewImage(file.path).then(bytes => {
        if (staged[id]?.includes(entry)) entry.previewUrl = URL.createObjectURL(new Blob([bytes]));
      }).catch(error => console.warn("[chat] 无法预览本机图片", error));
    }
  }
  if (errors.length) alert(`以下文件没有添加：\n${errors.join("\n")}`);
  input.value?.focus();
  void follow();
};

const pickFiles = async (imagesOnly: boolean) => {
  try {
    const files = await api.chatPickFiles(imagesOnly);
    stageFiles(
      files.map(file => ({
        kind: imagesOnly ? "image" : "file",
        name: file.name,
        size: file.size,
        path: file.path
      }))
    );
  } catch (error) {
    alert(`选择文件失败：${errorMessage(error)}`);
  }
};

/** 剪贴板文件延迟到发送时才读入字节，纯文字沿用系统粘贴。 */
const onPaste = (event: ClipboardEvent) => {
  if (!canSendFiles.value || blockedReason.value) return;
  const pasted = Array.from(event.clipboardData?.files ?? []);
  if (!pasted.length) return;
  event.preventDefault();
  stageFiles(pasted.map((file, index) => {
    const extension = file.type.split("/")[1]?.replace("jpeg", "jpg") || "png";
    const name = file.name && file.name !== "image.png" ? file.name : `截图-${Date.now()}-${index + 1}.${extension}`;
    return {
      kind: attachmentKindFor(name, file.size, fileLimits.value),
      name,
      size: file.size,
      clipboardFile: file
    };
  }));
};

let unlistenDrop: UnlistenFn | null = null;
const listenDrop = async () => {
  try {
    unlistenDrop = await getCurrentWebview().onDragDropEvent(async event => {
      // 微盘侧栏打开时，拖入的文件上传到微盘（由它自己处理）。
      const usable = canSendFiles.value && !blockedReason.value && !driveOpen.value;
      if (event.payload.type === "enter" || event.payload.type === "over") {
        dragging.value = usable;
        return;
      }
      dragging.value = false;
      if (event.payload.type !== "drop" || !usable || !event.payload.paths.length) return;
      try {
        const files = await api.chatInspectFiles(event.payload.paths);
        stageFiles(
          files.map(file => ({
            kind: attachmentKindFor(file.name, file.size, fileLimits.value),
            name: file.name,
            size: file.size,
            path: file.path
          }))
        );
      } catch (error) {
        alert(`添加文件失败：${errorMessage(error)}`);
      }
    });
    if (disposed) unlistenDrop();
  } catch (error) {
    console.warn("[chat] 监听文件拖放失败", error);
  }
};

// ---- v3.2.18：微盘。侧栏与搜索只开一个。 ----
const driveOpen = ref(false);
const drivePanel = ref<{ handleEscape?: () => boolean } | null>(null);
const drivePicking = ref(false);
const driveSources = ref<DriveImportSource[] | null>(null);
const toggleDrive = () => {
  driveOpen.value = !driveOpen.value;
  if (driveOpen.value) searchOpen.value = false;
};
const toggleSearch = () => {
  searchOpen.value = !searchOpen.value;
  if (searchOpen.value) driveOpen.value = false;
};
const locateFromDrive = (source: DriveSource) => {
  if (!openMessage(source.conversationId, source.messageId)) {
    notice("你已不在原来的会话中");
    return;
  }
  // 窄窗口里侧栏盖住了全部消息，收起才看得到。
  if (window.innerWidth < 900) driveOpen.value = false;
};
/** 微盘里选中的文件放进草稿：内容已在服务端，发送时不再上传。 */
const stageFromDrive = (driveKey: string, nodes: DriveNode[]) => {
  const added = nodes.flatMap(node => {
    const file = node.file;
    if (!file?.available) return [];
    const kind = file.mime.startsWith("image/") && node.size <= fileLimits.value.imageMaxBytes ? "image" as const : "file" as const;
    const item: PendingAttachment = {
      kind,
      name: node.name,
      size: node.size,
      uploaded: { ...file, name: node.name, kind, deduplicated: true }
    };
    return [{ item, node, file }];
  });
  stageFiles(added.map(entry => entry.item));
  for (const { item, node, file } of added) {
    if (item.kind !== "image") continue;
    const entry = staged[id]?.find(value => value.uploaded?.id === file.id && value.name === item.name && !value.previewUrl);
    if (!entry) continue;
    // 草稿会释放自己的预览地址，不能用共享缓存里的那个。
    const thumbnail = Boolean(file.thumbnailSha256);
    void api.chatFileBytes({ driveKey, nodeId: node.id }, file.thumbnailSha256 || file.sha256, thumbnail).then(bytes => {
      if (staged[id]?.includes(entry)) entry.previewUrl = URL.createObjectURL(new Blob([bytes]));
    }).catch(error => console.warn("[chat] 无法预览微盘图片", error));
  }
};

// ---- v3.2.16：截图。完成后由后端复制到剪贴板并通知本窗口，图片作为待发送附件放进草稿。 ----
const HIDE_KEY = "chatScreenshotHideWindow";
const capturing = ref(false);
const startScreenshot = async () => {
  if (capturing.value) return;
  capturing.value = true;
  try {
    await api.screenshotStart(safeStorage.getItem(HIDE_KEY) === "1");
  } catch (error) {
    alert(`截图失败：${errorMessage(error)}`);
  } finally {
    capturing.value = false;
  }
};
const openScreenshotMenu = (event: MouseEvent) => {
  const hide = safeStorage.getItem(HIDE_KEY) === "1";
  showContextMenu(event, [
    { label: "开始截图", action: () => void startScreenshot() },
    { label: `${hide ? "✓ " : ""}截图时隐藏当前窗口`, action: () => safeStorage.setItem(HIDE_KEY, hide ? "0" : "1") }
  ]);
};

let unlistenScreenshot: UnlistenFn | null = null;
const listenScreenshot = async () => {
  try {
    unlistenScreenshot = await getCurrentWindow().listen("screenshot-finished", async () => {
      try {
        const bytes = await api.screenshotTake();
        if (!bytes.byteLength) return;
        const name = screenshotFileName(new Date());
        const file = new File([bytes], name, { type: "image/png" });
        stageFiles([{ kind: attachmentKindFor(name, file.size, fileLimits.value), name, size: file.size, clipboardFile: file }]);
      } catch (error) {
        alert(`读取截图失败：${errorMessage(error)}`);
      }
    });
    if (disposed) unlistenScreenshot();
  } catch (error) {
    console.warn("[chat] 监听截图完成失败", error);
  }
};

/** 聊天页按 Esc：依次关闭图片预览、表情面板、搜索、引用；都没有时返回 false（由聊天页隐藏主窗口）。 */
const handleEscape = () => {
  if (preview.value) {
    preview.value = null;
    return true;
  }
  if (emojiOpen.value) {
    emojiOpen.value = false;
    return true;
  }
  if (searchOpen.value) {
    searchOpen.value = false;
    return true;
  }
  if (driveOpen.value) {
    if (!drivePanel.value?.handleEscape?.()) driveOpen.value = false;
    return true;
  }
  if (reply.value) {
    replies[id] = null;
    return true;
  }
  if (snow.value?.running) {
    snow.value.stop();
    return true;
  }
  return false;
};

defineExpose({ handleEscape });

const startReply = (message: ChatMessage) => {
  replies[id] = toReplyPreview(message);
  void nextTick(() => input.value?.focus());
};

const copy = async (message: ChatMessage) => {
  if (!(await copyText(message.content))) alert("复制失败");
};

const toast = ref("");
let toastTimer: number | undefined;
const notice = (text: string) => {
  toast.value = text;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (toast.value = ""), 1800);
};
onBeforeUnmount(() => window.clearTimeout(toastTimer));

// v3.2.14：复制原图（不是列表里的预览图），可再粘贴到聊天或其他 AI 对话框。
const copyImage = async (messageId: number, sha256: string) => {
  try {
    await api.chatCopyImage({ conversationId: id, messageId }, sha256);
    notice("已复制图片");
  } catch (error) {
    alert(`复制图片失败：${errorMessage(error)}`);
  }
};

// v3.2.18：本机已有时直接选中，没有则先存到下载目录。
const openFolder = async (messageId: number, file: ChatAttachment, name: string) => {
  try {
    await openFileFolder({ conversationId: id, messageId }, file, name);
  } catch (error) {
    alert(`打开文件夹失败：${errorMessage(error)}`);
  }
};

const recallMessage = async (message: ChatMessage) => {
  try {
    await recall(id, message.id);
  } catch (error) {
    alert(`撤回失败：${errorMessage(error)}`);
  }
};

const isGroupOwner = computed(() => props.conversation.kind === "group" && props.conversation.myRole === "owner");

/** `forEveryone`：这条消息可以同时从对方（群聊为所有成员）的聊天记录中删除，确认框里多一个勾选项，默认不勾选。 */
const deleteMessage = (messageId: number, forEveryone = false) => {
  const direct = props.conversation.kind === "direct";
  const others = direct ? "对方" : "其他成员";
  confirmAction({
    title: "删除消息",
    message: transfer.value
      ? "删除后你的其他设备也看不到，且无法恢复。确认删除？"
      : `只从你的聊天记录中删除（你的其他设备同步删除），${others}仍能看到。确认删除？`,
    option: forEveryone
      ? {
          label: direct ? "同时从对方的聊天记录中删除" : "同时从所有成员的聊天记录中删除",
          message: `${direct ? "你和对方" : "所有成员"}的聊天记录中都会删除这条消息，不留撤回提示，且无法恢复。确认删除？`
        }
      : undefined,
    action: async checked => {
      try {
        await hideMessages(id, [messageId], checked);
      } catch (error) {
        alert(`删除失败：${errorMessage(error)}`);
      }
    }
  });
};

const openNoticeMenu = (event: MouseEvent, messageId: number) => {
  if (!canHide.value || !online.value) return;
  showContextMenu(event, [{ label: "删除", danger: true, action: () => deleteMessage(messageId) }]);
};

const clearHistory = () =>
  confirmAction({
    title: "清空聊天记录",
    message: transfer.value
      ? "清空文件传输助手里的全部内容？你的其他设备同步清空，且无法恢复。已存入微盘的文件不受影响。"
      : `清空「${props.conversation.name}」的全部聊天记录？只清空你自己的记录（你的其他设备同步清空），对方不受影响，且无法恢复。`,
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

const forwardId = ref<number | null>(null);
const forwardSource = computed(() => thread.value?.messages.find(item => item.id === forwardId.value && !item.recalledAt));
// ---- v3.2.17：置顶、收藏、语音通话、下雪特效 ----
const pinnedMessages = computed(() => (canPinMessage.value ? pins[id] ?? [] : []));
const togglePin = async (messageId: number, pinned: boolean) => {
  try {
    await setPin(id, messageId, pinned);
    notice(!pinned ? "已取消置顶" : transfer.value ? "已置顶" : "已置顶，会话成员都能看到");
  } catch (error) {
    alert(`${pinned ? "置顶" : "取消置顶"}失败：${errorMessage(error)}`);
  }
};
const favorite = async (message: ChatMessage) => {
  try {
    await api.chatAddFavorite(id, message.id);
    notice("已收藏");
  } catch (error) {
    alert(`收藏失败：${errorMessage(error)}`);
  }
};

const callable = computed(() => canCall.value && props.conversation.kind === "direct" && Boolean(props.conversation.peer));
const calling = ref(false);
const startCall = async () => {
  if (!callable.value || calling.value) return;
  if (!online.value) {
    notice("连接恢复后才能通话");
    return;
  }
  calling.value = true;
  try {
    await api.callStart(id, { name: props.conversation.name, avatar: props.conversation.peer?.avatar ?? null });
  } catch (error) {
    notice(errorMessage(error));
  } finally {
    calling.value = false;
  }
};

// 来自收藏的定位请求：会话加载好之后再跳，否则会被“滚到底部”覆盖。
watch(
  () => [jumpRequest.value, thread.value?.loaded] as const,
  ([request, loaded]) => {
    if (request?.conversationId !== id || !loaded) return;
    jumpRequest.value = null;
    void nextTick(() => jumpTo(request.messageId));
  },
  { immediate: true }
);

const snow = ref<InstanceType<typeof ChatSnow> | null>(null);
let effectId = 0;
watch(liveMessage, message => {
  // 自己发的消息会从请求结果与实时事件各来一次，只算一次。
  if (!message || message.conversationId !== id || message.id <= effectId) return;
  effectId = message.id;
  if (effectsEnabled.value && message.msgType === "text") void snow.value?.play(snowLevel(message.content));
});
watch(effectsEnabled, enabled => {
  if (!enabled) snow.value?.stop();
});

/** `menuOnly`：只放在右键菜单里，悬停工具条保持简短。 */
type MessageAction = ContextMenuItem & { menuOnly?: boolean };
const actionsFor = (message: ChatMessage): MessageAction[] => {
  const items: MessageAction[] = [];
  if (message.msgType === "text") {
    if (!blockedReason.value) items.push({ label: "回复", action: () => startReply(message) });
    items.push({ label: "复制", action: () => void copy(message) });
    items.push({ label: "转为待办", action: () => openTaskDraft(todoDraftFromMessage(message)) });
  } else if ((message.msgType === "image" || message.msgType === "file") && !message.recalledAt) {
    if (!blockedReason.value) items.push({ label: "回复", action: () => startReply(message) });
    const attachment = message.attachment;
    if (attachment?.available && message.msgType === "image") {
      items.push({ label: "复制图片", action: () => void copyImage(message.id, attachment.sha256) });
    }
    if (attachment?.available) {
      items.push({
        label: "另存为…",
        action: () =>
          void saveFile({ conversationId: id, messageId: message.id }, attachment, message.content).catch(error => alert(`保存文件失败：${errorMessage(error)}`))
      });
      items.push({ label: "打开文件夹", menuOnly: true, action: () => void openFolder(message.id, attachment, message.content) });
      if (canDrive.value && online.value) {
        items.push({
          label: "存入微盘…",
          menuOnly: true,
          action: () => {
            driveSources.value = [{ type: "message", conversationId: id, messageId: message.id }];
          }
        });
      }
    }
  }
  if (message.msgType === "text" || (canSendFiles.value && message.attachment?.available)) {
    items.push({ label: "转发", action: () => {
      forwardId.value = message.id;
    } });
  }
  const ordinary = ["text", "image", "file"].includes(message.msgType);
  if (ordinary && canFavorite.value && online.value) items.push({ label: "收藏", menuOnly: true, action: () => void favorite(message) });
  if (ordinary && canPinMessage.value && online.value) {
    const pinned = pinnedMessages.value.find(item => item.message.id === message.id);
    if (!pinned) items.push({ label: "置顶", menuOnly: true, action: () => void togglePin(message.id, true) });
    else if (pinned.canUnpin) items.push({ label: "取消置顶", menuOnly: true, action: () => void togglePin(message.id, false) });
  }
  const groupOwner = isGroupOwner.value;
  if (online.value && !transfer.value && canRecall(message, { currentUserId: currentUserId.value, groupOwner, now: now.value.getTime() })) {
    items.push({ label: "撤回", danger: true, action: () => void recallMessage(message) });
  }
  if (canHide.value && online.value && canHideMessage(message)) {
    const forEveryone =
      !transfer.value && canDeleteForEveryone.value && canDeleteMessageForEveryone(message, { currentUserId: currentUserId.value, groupOwner });
    items.push({ label: "删除", danger: true, action: () => deleteMessage(message.id, forEveryone) });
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

const searchHistory = (event: KeyboardEvent) => {
  if (!(event.ctrlKey || event.metaKey) || event.key.toLowerCase() !== "f" || !canSearch.value ||
      event.isComposing || document.querySelector(".modal-mask, .image-viewer")) return;
  event.preventDefault();
  event.stopPropagation();
  searchOpen.value = true;
  driveOpen.value = false;
  void nextTick(() => document.querySelector<HTMLInputElement>(".chat-search-field input")?.focus());
};

onMounted(() => {
  window.addEventListener("keydown", searchHistory, true);
  window.addEventListener("focus", readIfSeen);
  document.addEventListener("mousedown", closeEmoji);
  void listenDrop();
  void listenScreenshot();
  resize();
  void follow();
});

onBeforeUnmount(() => {
  window.removeEventListener("keydown", searchHistory, true);
  window.removeEventListener("focus", readIfSeen);
  document.removeEventListener("mousedown", closeEmoji);
  disposed = true;
  unlistenDrop?.();
  unlistenScreenshot?.();
  window.clearTimeout(highlightTimer);
});
</script>
