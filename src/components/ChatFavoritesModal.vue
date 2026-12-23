<template>
  <Modal :open="favoritesOpen" title="我的收藏" size="wide" hide-footer @close="favoritesOpen = false">
    <div class="chat-fav-tools">
      <div class="search-field">
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
        <input v-model="keyword" class="input" maxlength="100" placeholder="搜索内容、发送人或会话" aria-label="搜索收藏" />
      </div>
      <div class="segmented">
        <button
          v-for="item in KINDS"
          :key="item.key"
          class="segmented-item"
          :class="{ active: kind === item.key }"
          type="button"
          @click="kind = item.key"
        >
          {{ item.label }}
        </button>
      </div>
    </div>

    <div class="chat-fav-list">
      <p v-if="error" class="chat-hint chat-error" role="alert">
        {{ error }} <button class="button ghost" type="button" @click="load(false)">重试</button>
      </p>
      <div v-else-if="!items.length" class="chat-hint">
        {{ loading ? "正在加载…" : filtered ? "没有匹配的收藏" : "还没有收藏。在消息上点右键，选“收藏”" }}
      </div>
      <article v-for="item in items" :key="item.id" class="chat-fav-item">
        <header class="chat-fav-meta">
          <strong>{{ item.senderId === currentUserId ? "我" : item.senderName }}</strong>
          <span v-if="item.conversationKind !== 'direct'" class="cell-muted chat-fav-from">{{ item.conversationName }}</span>
          <time class="cell-muted">{{ formatDividerTime(item.messageAt) }}</time>
        </header>
        <div class="chat-fav-body">
          <ChatAttachmentView
            v-if="item.msgType === 'image' || item.msgType === 'file'"
            :source="{ favoriteId: item.id }"
            :message-id="item.id"
            :msg-type="item.msgType"
            :name="item.content"
            :attachment="item.attachment"
            @preview="previewId = $event.messageId"
          />
          <ChatMessageContent v-else :content="item.content" />
        </div>
        <footer class="chat-fav-actions">
          <button class="chat-action" type="button" @click="locate(item)">定位到原消息</button>
          <button v-if="item.msgType === 'text'" class="chat-action" type="button" @click="copy(item)">复制</button>
          <button
            v-else-if="item.msgType === 'image' && item.attachment?.available"
            class="chat-action"
            type="button"
            @click="copyImage(item)"
          >
            复制图片
          </button>
          <button
            v-if="item.msgType === 'text' || (canSendFiles && item.attachment?.available)"
            class="chat-action"
            type="button"
            @click="forwardSource = item"
          >
            转发
          </button>
          <template v-if="item.attachment?.available">
            <button class="chat-action" type="button" @click="openFolder(item)">打开文件夹</button>
            <button v-if="canDrive" class="chat-action" type="button" :disabled="!online" @click="driveSources = [{ type: 'favorite', favoriteId: item.id }]">
              存入微盘
            </button>
          </template>
          <button class="chat-action is-danger" type="button" :disabled="!online" @click="remove(item)">取消收藏</button>
        </footer>
      </article>
      <div v-if="hasMore && items.length" class="chat-load-more">
        <button class="button ghost" type="button" :disabled="loading" @click="load(true)">
          {{ loading ? "正在加载…" : "加载更多" }}
        </button>
      </div>
    </div>
    <DownloadBar />
    <div v-if="toast" class="chat-toast" role="status">{{ toast }}</div>
  </Modal>

  <ChatForwardModal :source="forwardSource" @close="forwardSource = null" @done="favoritesOpen = false" />
  <DriveSaveModal v-if="driveSources" :sources="driveSources" :conversation-id="null" @close="driveSources = null" @done="notice('已存入微盘')" />
  <ImageViewer v-if="previewId !== null" :images="images" :initial="String(previewId)" @close="previewId = null" />
</template>

<script setup lang="ts">
// 我的收藏（v3.2.17）：只对自己可见，内容是收藏时的快照，存在云端。
import { computed, defineAsyncComponent, onBeforeUnmount, ref, watch } from "vue";
import ChatAttachmentView from "./ChatAttachmentView.vue";
import ChatForwardModal from "./ChatForwardModal.vue";
import ChatMessageContent from "./ChatMessageContent.vue";
import DownloadBar from "./DownloadBar.vue";
import ImageViewer from "./ImageViewer.vue";
import Modal from "./Modal.vue";
import { api } from "../api";
import { FAVORITE_PAGE, formatDividerTime } from "../chat";
import { chatFileUrl } from "../chatFileCache";
import { copyText } from "../clipboard";
import { errorMessage } from "../format";
import type { ViewerImage } from "../imageViewer";
import { useChat } from "../composables/useChat";
import { useDownloads } from "../composables/useDownloads";
import type { ChatFavorite } from "../types";
import type { DriveImportSource } from "../workbench/apps/drive/types";

const DriveSaveModal = defineAsyncComponent(() => import("../workbench/apps/drive/components/DriveSaveModal.vue"));

type Kind = "" | "text" | "image" | "file";
const KINDS: { key: Kind; label: string }[] = [
  { key: "", label: "全部" },
  { key: "text", label: "文字" },
  { key: "image", label: "图片" },
  { key: "file", label: "文件" }
];

const { favoritesOpen, favoritesVersion, currentUserId, online, canSendFiles, canDrive, openMessage } = useChat();
const { saveFile, openFolder: openFileFolder } = useDownloads();

const keyword = ref("");
const kind = ref<Kind>("");
const items = ref<ChatFavorite[]>([]);
const hasMore = ref(false);
const loading = ref(false);
const error = ref("");
const forwardSource = ref<ChatFavorite | null>(null);
const previewId = ref<number | null>(null);
const driveSources = ref<DriveImportSource[] | null>(null);
const toast = ref("");
const filtered = computed(() => Boolean(keyword.value.trim() || kind.value));

let sequence = 0;
let timer: number | undefined;
let toastTimer: number | undefined;

const notice = (text: string) => {
  toast.value = text;
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => (toast.value = ""), 1800);
};

const load = async (append: boolean) => {
  const seq = ++sequence;
  loading.value = true;
  error.value = "";
  try {
    const page = await api.chatListFavorites({
      keyword: keyword.value.trim() || undefined,
      kind: kind.value || undefined,
      beforeId: append ? items.value[items.value.length - 1]?.id : undefined,
      limit: FAVORITE_PAGE
    });
    if (seq !== sequence) return;
    items.value = append ? [...items.value, ...page.items] : page.items;
    hasMore.value = page.hasMore;
  } catch (caught) {
    if (seq === sequence) error.value = `读取收藏失败：${errorMessage(caught)}`;
  } finally {
    if (seq === sequence) loading.value = false;
  }
};

watch(
  favoritesOpen,
  open => {
    if (open) {
      void load(false);
      return;
    }
    // 关闭后不留内容：下次打开或换账号时重新读取。
    sequence += 1;
    keyword.value = "";
    kind.value = "";
    items.value = [];
    hasMore.value = false;
    forwardSource.value = null;
    previewId.value = null;
    driveSources.value = null;
  },
  { immediate: true }
);
watch(kind, () => favoritesOpen.value && void load(false));
watch(keyword, () => {
  window.clearTimeout(timer);
  if (favoritesOpen.value) timer = window.setTimeout(() => void load(false), 300);
});
watch(favoritesVersion, () => {
  // 已经翻过页时不整体刷新，避免丢掉滚动位置。
  if (favoritesOpen.value && items.value.length <= FAVORITE_PAGE) void load(false);
});
onBeforeUnmount(() => {
  window.clearTimeout(timer);
  window.clearTimeout(toastTimer);
});

const images = computed<ViewerImage[]>(() =>
  items.value.flatMap(({ id, msgType, content, attachment }) =>
    msgType === "image" && attachment?.available
      ? [
          {
            key: String(id),
            name: content,
            load: () => chatFileUrl({ favoriteId: id }, attachment),
            copy: () => api.chatCopyImage({ favoriteId: id }, attachment.sha256),
            save: () => saveFile({ favoriteId: id }, attachment, content)
          }
        ]
      : []
  )
);

const locate = (item: ChatFavorite) => {
  if (openMessage(item.conversationId, item.messageId)) favoritesOpen.value = false;
  else notice("你已不在这个会话中");
};
const copy = async (item: ChatFavorite) => notice((await copyText(item.content)) ? "已复制" : "复制失败");
const copyImage = async (item: ChatFavorite) => {
  try {
    await api.chatCopyImage({ favoriteId: item.id }, item.attachment!.sha256);
    notice("已复制图片");
  } catch (caught) {
    notice(`复制失败：${errorMessage(caught)}`);
  }
};
const openFolder = async (item: ChatFavorite) => {
  try {
    await openFileFolder({ favoriteId: item.id }, item.attachment!, item.content);
  } catch (caught) {
    notice(`打开文件夹失败：${errorMessage(caught)}`);
  }
};
const remove = async (item: ChatFavorite) => {
  try {
    await api.chatRemoveFavorite(item.id);
    items.value = items.value.filter(entry => entry.id !== item.id);
  } catch (caught) {
    notice(`取消收藏失败：${errorMessage(caught)}`);
  }
};
</script>
