<template>
  <aside class="chat-drive-panel" role="dialog" aria-label="会话微盘">
    <header class="chat-drive-head">
      <div class="chat-drive-title">
        <strong>微盘</strong>
        <span class="cell-muted">{{ hint }}</span>
      </div>
      <button class="button ghost" type="button" title="在单独的窗口打开全部微盘" @click="openApp">全部微盘</button>
      <button class="button ghost" type="button" @click="emit('close')">关闭</button>
    </header>
    <DriveGate>
      <DriveBrowser ref="browser" :space-key="conversation.id" compact @locate="emit('locate', $event)" />
    </DriveGate>
  </aside>
</template>

<script setup lang="ts">
// 聊天右侧的会话微盘（v3.2.18）。
import { computed, ref } from "vue";
import { api } from "../api";
import { errorMessage } from "../format";
import type { ChatConversation } from "../types";
import type { DriveSource } from "../workbench/apps/drive/types";
import DriveBrowser from "../workbench/apps/drive/components/DriveBrowser.vue";
import DriveGate from "../workbench/apps/drive/components/DriveGate.vue";

const props = defineProps<{ conversation: ChatConversation }>();
const emit = defineEmits<{ close: []; locate: [source: DriveSource] }>();

const browser = ref<InstanceType<typeof DriveBrowser> | null>(null);
const hint = computed(() =>
  props.conversation.kind === "channel" ? "所有账号共享" : props.conversation.kind === "group" ? "群成员共享" : "你和对方共享"
);
const openApp = async () => {
  try {
    await api.openStandalone("drive");
  } catch (error) {
    alert(`打开微盘失败：${errorMessage(error)}`);
  }
};

defineExpose({ handleEscape: () => browser.value?.handleEscape() ?? false });
</script>
