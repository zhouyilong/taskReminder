<template>
  <span v-if="!attachment || !attachment.available" class="attach-missing">
    {{ message.msgType === "image" ? "[图片]" : "[文件]" }} {{ message.content }} · 文件已被清理
  </span>
  <button
    v-else-if="message.msgType === 'image'"
    type="button"
    class="attach-image"
    :class="{ 'is-loading': !url, 'is-error': error }"
    :title="`${attachment.name}（${formatBytes(attachment.size)}），点击查看大图`"
    @click="openOriginal"
  >
    <img v-if="url" :src="url" :alt="attachment.name" />
    <span v-else class="attach-image-hint">{{ error ? "图片加载失败" : "加载中…" }}</span>
  </button>
  <div v-else class="attach-file">
    <span class="attach-file-icon"><Icon name="files" :size="20" /></span>
    <span class="attach-file-text">
      <span class="attach-file-name" :title="attachment.name">{{ attachment.name }}</span>
      <span class="attach-file-size">{{ formatBytes(attachment.size) }}</span>
    </span>
    <button class="btn btn-sm" type="button" :disabled="downloading" @click="download">
      {{ downloading ? "下载中…" : "下载" }}
    </button>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import Icon from "./Icon.vue";
import { errorMessage } from "../api/client";
import { useToast } from "../composables/useToast";
import type { ChatMessage } from "../types";
import { downloadAttachment, imageDataUrl } from "../utils/chatMedia";
import { formatBytes } from "../utils/format";

const props = defineProps<{ message: ChatMessage }>();
const emit = defineEmits<{ preview: [message: ChatMessage] }>();

const toast = useToast();
const attachment = computed(() => props.message.attachment ?? null);
const url = ref("");
const error = ref(false);
const downloading = ref(false);

onMounted(async () => {
  if (props.message.msgType !== "image" || !attachment.value?.available) return;
  try {
    url.value = attachment.value.thumbnailSha256
      ? await imageDataUrl(props.message, true).catch(() => imageDataUrl(props.message))
      : await imageDataUrl(props.message);
  } catch {
    error.value = true;
  }
});

function openOriginal() {
  if (url.value || error.value) emit("preview", props.message);
}

async function download() {
  downloading.value = true;
  try {
    await downloadAttachment(props.message);
  } catch (e) {
    toast.error(errorMessage(e));
  } finally {
    downloading.value = false;
  }
}
</script>

<style scoped>
.attach-missing {
  color: var(--text-faint);
}

.attach-image {
  display: grid;
  place-items: center;
  min-width: 120px;
  min-height: 80px;
  max-width: 260px;
  padding: 0;
  overflow: hidden;
  border: 1px solid var(--border);
  border-radius: var(--radius-xs);
  background: var(--bg-muted);
  cursor: zoom-in;
}

.attach-image img {
  display: block;
  max-width: 260px;
  max-height: 220px;
  object-fit: contain;
}

.attach-image.is-loading,
.attach-image.is-error {
  cursor: default;
}

.attach-image-hint {
  padding: 12px;
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.attach-file {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 220px;
  max-width: 320px;
}

.attach-file-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: none;
  width: 38px;
  height: 38px;
  border-radius: 10px;
  background: var(--violet-soft);
  color: var(--violet-text);
}

.attach-file-text {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-width: 0;
}

.attach-file-name {
  overflow: hidden;
  color: var(--text-title);
  font-weight: var(--weight-semibold);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attach-file-size {
  color: var(--text-faint);
  font-size: var(--font-meta);
}
</style>
