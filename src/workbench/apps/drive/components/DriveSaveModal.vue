<template>
  <DriveTargetModal
    :title="sources.length > 1 ? `存入微盘（${sources.length} 个）` : '存入微盘'"
    confirm-text="存到这里"
    :initial-key="initialKey ?? preferredTarget(conversationId)"
    :submit="(key, folderId) => importFiles(key, folderId, sources)"
    @close="emit('close')"
    @done="emit('done', $event)"
  />
</template>

<script setup lang="ts">
// 把聊天消息、收藏或其他微盘里的文件存入微盘。
import { importFiles, preferredTarget } from "../store";
import type { DriveImportSource } from "../types";
import DriveTargetModal from "./DriveTargetModal.vue";

defineProps<{ sources: DriveImportSource[]; conversationId: string | null; initialKey?: string }>();
const emit = defineEmits<{ close: []; done: [key: string] }>();
</script>
