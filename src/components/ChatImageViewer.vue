<template>
  <ImageViewer :images="viewerImages" :initial="initialKey" @close="emit('close')" />
</template>

<script setup lang="ts">
// 聊天图片：会话里已加载的图片可以前后切换；发送前的草稿图片只看这一张。
import { computed } from "vue";
import ImageViewer from "./ImageViewer.vue";
import { api } from "../api";
import { chatFileUrl } from "../chatFileCache";
import { useDownloads } from "../composables/useDownloads";
import type { ViewerImage } from "../imageViewer";
import type { ChatMessage } from "../types";

const props = defineProps<{ initial: { messageId?: number; url: string; name: string }; images: ChatMessage[] }>();
const emit = defineEmits<{ close: [] }>();
const { saveFile } = useDownloads();

const initialKey = props.initial.messageId == null ? "draft" : String(props.initial.messageId);
const viewerImages = computed<ViewerImage[]>(() => {
  if (props.initial.messageId == null) {
    return [{ key: "draft", name: props.initial.name, load: async () => props.initial.url }];
  }
  return props.images.flatMap(({ id, conversationId, content, attachment }) => {
    if (!attachment) return [];
    const source = { conversationId, messageId: id };
    return [
      {
        key: String(id),
        name: content,
        load: () => chatFileUrl(source, attachment),
        copy: () => api.chatCopyImage(source, attachment.sha256),
        save: () => saveFile(source, attachment, content)
      }
    ];
  });
});
</script>
