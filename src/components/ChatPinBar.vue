<template>
  <div v-if="pins.length" class="chat-pins" :class="{ 'is-open': open }">
    <div class="chat-pins-head">
      <svg class="chat-pin-icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M9 4h6l-1 6 3.5 3.5h-11L10 10zM12 13.5V20" /></svg>
      <button class="chat-pin-main" type="button" title="定位到这条消息" @click="emit('jump', pins[0].message.id)">
        <strong>{{ pins[0].message.senderName }}：</strong>{{ messageSummary(pins[0].message) }}
      </button>
      <button v-if="pins.length > 1" class="chat-action" type="button" :aria-expanded="open" @click="open = !open">
        {{ open ? "收起" : `共 ${pins.length} 条` }}
      </button>
      <button v-else-if="pins[0].canUnpin" class="chat-action" type="button" :disabled="disabled" @click="emit('unpin', pins[0].message.id)">
        取消置顶
      </button>
    </div>
    <ul v-if="open && pins.length > 1" class="chat-pins-list">
      <li v-for="item in pins" :key="item.message.id">
        <button class="chat-pin-main" type="button" title="定位到这条消息" @click="jump(item.message.id)">
          <span class="chat-pin-text"><strong>{{ item.message.senderName }}：</strong>{{ messageSummary(item.message) }}</span>
          <span class="cell-muted">{{ item.pinnedByName }} 置顶于 {{ formatDividerTime(item.pinnedAt) }}</span>
        </button>
        <button v-if="item.canUnpin" class="chat-action" type="button" :disabled="disabled" @click="emit('unpin', item.message.id)">取消置顶</button>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
// 会话顶部的置顶消息条（v3.2.17）：默认只显示最近置顶的一条，多条时可展开。
import { ref } from "vue";
import { formatDividerTime, messageSummary } from "../chat";
import type { ChatPinnedMessage } from "../types";

defineProps<{ pins: ChatPinnedMessage[]; disabled?: boolean }>();
const emit = defineEmits<{ jump: [messageId: number]; unpin: [messageId: number] }>();

const open = ref(false);
const jump = (messageId: number) => {
  open.value = false;
  emit("jump", messageId);
};
</script>
