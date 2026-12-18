<template>
  <aside class="chat-drive-panel" role="dialog" aria-label="会话微盘">
    <header class="chat-drive-head">
      <div class="chat-drive-title">
        <strong>微盘</strong>
        <span class="cell-muted">{{ hint }}</span>
      </div>
      <button class="chat-icon-btn" type="button" title="在单独的窗口打开全部微盘" aria-label="全部微盘" @click="openApp">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.popout" /></svg>
      </button>
      <button class="chat-icon-btn" type="button" title="关闭微盘" aria-label="关闭" @click="emit('close')">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.close" /></svg>
      </button>
    </header>
    <DriveGate>
      <DriveBrowser ref="browser" :space-key="conversation.id" :conversation-id="conversation.id" compact @locate="emit('locate', $event)" />
    </DriveGate>
  </aside>
</template>

<script setup lang="ts">
// 聊天右侧的会话微盘（v3.2.18）。
import { computed, ref } from "vue";
import { api } from "../api";
import { CHAT_ICONS } from "../chatIcons";
import { errorMessage } from "../format";
import type { ChatConversation } from "../types";
import type { DriveSource } from "../workbench/apps/drive/types";
import DriveBrowser from "../workbench/apps/drive/components/DriveBrowser.vue";
import DriveGate from "../workbench/apps/drive/components/DriveGate.vue";

const props = defineProps<{ conversation: ChatConversation }>();
const emit = defineEmits<{ close: []; locate: [source: DriveSource] }>();

const browser = ref<InstanceType<typeof DriveBrowser> | null>(null);
// 文件传输助手（v3.2.22 起有自己的微盘）只有自己。
const hint = computed(() => {
  if (props.conversation.kind === "transfer") return "只有你自己能看到";
  return props.conversation.kind === "channel" ? "所有账号共享" : props.conversation.kind === "group" ? "群成员共享" : "你和对方共享";
});
const openApp = async () => {
  try {
    await api.openStandalone("drive");
  } catch (error) {
    alert(`打开微盘失败：${errorMessage(error)}`);
  }
};

defineExpose({ handleEscape: () => browser.value?.handleEscape() ?? false });
</script>
