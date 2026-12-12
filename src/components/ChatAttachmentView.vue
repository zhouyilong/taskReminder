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
        <template v-else>{{ size }}</template>
      </span>
    </span>
    <span v-if="available" class="chat-file-actions">
      <button class="chat-action" type="button" :disabled="saving" @click="save">{{ saving ? "保存中…" : "保存" }}</button>
      <button v-if="savedPath" class="chat-action" type="button" @click="reveal">打开文件夹</button>
    </span>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { api } from "../api";
import { fileExtension, formatFileSize } from "../chat";
import { chatFileUrl } from "../chatFileCache";
import { errorMessage } from "../format";
import type { ChatAttachment } from "../types";

const props = defineProps<{
  conversationId: string;
  messageId: number;
  msgType: "image" | "file";
  name: string;
  attachment?: ChatAttachment | null;
}>();
const emit = defineEmits<{ preview: [payload: { url: string; name: string; messageId: number }]; resize: [] }>();

const root = ref<HTMLElement | null>(null);
const url = ref("");
const error = ref(false);
const saving = ref(false);
const savedPath = ref("");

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
    url.value = await chatFileUrl(props.conversationId, props.messageId, attachment, usingThumbnail);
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
  saving.value = true;
  try {
    const path = await api.chatSaveFile(props.conversationId, props.messageId, attachment.sha256, props.name);
    if (path) savedPath.value = path;
  } catch (err) {
    alert(`保存文件失败：${errorMessage(err)}`);
  } finally {
    saving.value = false;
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
