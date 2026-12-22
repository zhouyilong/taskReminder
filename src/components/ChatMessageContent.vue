<template>
  <div class="chat-content">
    <template v-for="(segment, index) in segments" :key="index">
      <pre v-if="segment.type === 'codeblock'" class="chat-codeblock"><code>{{ segment.value }}</code></pre>
      <code v-else-if="segment.type === 'code'" class="chat-code">{{ segment.value }}</code>
      <a
        v-else-if="segment.type === 'link'"
        class="chat-link"
        :href="segment.value"
        :title="segment.value"
        @click.prevent="openLink(segment.value)"
        @auxclick.prevent
      >{{ segment.value }}</a>
      <span v-else>{{ segment.value }}</span>
    </template>
  </div>
</template>

<script setup lang="ts">
// 消息正文只以文本节点渲染（不使用 v-html）。链接交给后端用系统浏览器打开，避免应用窗口跳走；
// 微盘分享链接（v3.2.23）先在应用内打开，这个服务器上没有时再交给浏览器。
import { computed } from "vue";
import { api } from "../api";
import { parseMessageSegments } from "../chat";
import { useChat } from "../composables/useChat";
import { errorMessage } from "../format";
import { requestOpenShare } from "../workbench/apps/drive/opener";
import { shareLinkCode } from "../workbench/apps/drive/share";

const props = defineProps<{ content: string }>();
const segments = computed(() => parseMessageSegments(props.content));
const { canDriveShare } = useChat();

const openLink = async (url: string) => {
  if (canDriveShare.value && shareLinkCode(url)) {
    requestOpenShare(url);
    return;
  }
  try {
    await api.chatOpenLink(url);
  } catch (error) {
    alert(errorMessage(error));
  }
};
</script>

<style scoped>
.chat-content {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  user-select: text;
}

.chat-code,
.chat-codeblock {
  font-family: ui-monospace, "Cascadia Mono", Consolas, Menlo, monospace;
  font-size: var(--font-meta);
  background: var(--bg-muted);
  border: 1px solid var(--border);
  border-radius: var(--radius-xs);
}

.chat-code {
  padding: 0 4px;
}

.chat-codeblock {
  margin: 4px 0;
  padding: 8px 10px;
  overflow-x: auto;
  white-space: pre;
  overflow-wrap: normal;
}

.chat-link {
  color: var(--primary-text);
  text-decoration: underline;
  cursor: pointer;
}
</style>
