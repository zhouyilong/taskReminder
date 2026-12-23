<template>
  <div v-if="msgType === 'image'" ref="root" class="chat-image" :class="{ 'is-missing': !available }">
    <span v-if="!available" class="chat-file-missing">图片已被清理</span>
    <img
      v-else-if="url"
      :src="url"
      :alt="name"
      class="chat-image-img"
      draggable="false"
      tabindex="0"
      role="button"
      @click="emit('preview', { url, name, messageId })"
      @keydown.enter="emit('preview', { url, name, messageId })"
      @load="emit('resize')"
      @error="imageError"
    />
    <button v-else-if="error" class="chat-image-placeholder is-error" type="button" @click="load()">
      图片加载失败，点击重试
    </button>
    <span v-else class="chat-image-placeholder">正在加载图片…</span>
  </div>
  <div v-else class="chat-file" :class="{ 'is-missing': !available }">
    <span class="chat-file-icon" aria-hidden="true">{{ badge }}</span>
    <span class="chat-file-body">
      <span class="chat-file-name" :title="name">{{ name }}</span>
      <span class="chat-file-meta">
        <template v-if="!available">文件已被清理</template>
        <template v-else>{{ progressText || size }}</template>
      </span>
      <progress v-if="progressText && download" class="chat-file-progress" :value="downloadPercent(download)" max="100" :aria-label="`${name} 下载进度`" />
    </span>
    <span v-if="available" class="chat-file-actions">
      <button v-if="download && downloadPhase(download) === 'downloading'" class="chat-action" type="button" @click="cancel(download.id)">取消</button>
      <button v-else class="chat-action" type="button" :disabled="Boolean(download)" @click="save">保存</button>
      <button v-if="savedPath && !download" class="chat-action" type="button" @click="reveal">打开文件夹</button>
    </span>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import { fileExtension, formatFileSize } from "../chat";
import { downloadPercent, downloadPhase, downloadText } from "../chatDownloads";
import { chatFileUrl } from "../chatFileCache";
import { useDownloads } from "../composables/useDownloads";
import { errorMessage } from "../format";
import type { ChatAttachment, ChatFileSource } from "../types";

const props = defineProps<{
  source: ChatFileSource;
  /** 打开预览时回传，收藏里为收藏 ID。 */
  messageId: number;
  msgType: "image" | "file";
  name: string;
  attachment?: ChatAttachment | null;
}>();
const emit = defineEmits<{ preview: [payload: { url: string; name: string; messageId: number }]; resize: [] }>();

const root = ref<HTMLElement | null>(null);
const url = ref("");
const error = ref(false);
// 进度按文件内容保存在 useDownloads 里（v3.2.26），消息滚走或切换会话后回来仍能看到。
const { entryOf, savedPaths, saveFile, cancel } = useDownloads();
const download = computed(() => entryOf(props.attachment?.sha256));
const progressText = computed(() => (download.value ? downloadText(download.value) : ""));
const savedPath = computed(() => savedPaths[props.attachment?.sha256 ?? ""] ?? "");

const available = computed(() => Boolean(props.attachment?.available));
const size = computed(() => formatFileSize(props.attachment?.size ?? 0));
const badge = computed(() => (fileExtension(props.name) || "文件").slice(0, 4).toUpperCase());

let usingThumbnail = false;
const load = async (original = false) => {
  const attachment = props.attachment;
  if (!attachment?.available) return;
  error.value = false;
  usingThumbnail = !original && Boolean(attachment.thumbnailSha256);
  try {
    url.value = await chatFileUrl(props.source, attachment, usingThumbnail);
  } catch (err) {
    if (usingThumbnail) {
      await load(true);
      return;
    }
    console.warn("[chat] 加载图片失败", err);
    error.value = true;
  }
};

const imageError = () => {
  url.value = "";
  if (usingThumbnail) void load(true);
  else error.value = true;
};

const save = async () => {
  const attachment = props.attachment;
  if (!attachment) return;
  try {
    await saveFile(props.source, attachment, props.name);
  } catch (err) {
    alert(`保存文件失败：${errorMessage(err)}`);
  }
};

const reveal = async () => {
  try {
    await api.chatRevealFile(savedPath.value);
  } catch (err) {
    alert(errorMessage(err));
  }
};

// 图片进入可视区域后才加载。
let observer: IntersectionObserver | null = null;
onMounted(() => {
  if (props.msgType !== "image" || !available.value) return;
  if (typeof IntersectionObserver === "undefined" || !root.value) {
    void load();
    return;
  }
  observer = new IntersectionObserver(entries => {
    if (entries.some(entry => entry.isIntersecting)) {
      observer?.disconnect();
      observer = null;
      void load();
    }
  });
  observer.observe(root.value);
});
onBeforeUnmount(() => observer?.disconnect());
</script>
