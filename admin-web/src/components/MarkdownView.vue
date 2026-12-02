<template>
  <!-- renderMarkdown 已禁用原始 HTML 并转义输入 -->
  <div v-if="source.trim()" class="markdown" v-html="html" />
  <p v-else class="faint">（空）</p>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { renderMarkdown } from "../utils/markdown";

const props = defineProps<{ source: string }>();
const html = computed(() => renderMarkdown(props.source));
</script>

<style scoped>
.markdown {
  padding: 12px 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-subtle);
  overflow-wrap: anywhere;
}

.markdown :deep(p),
.markdown :deep(ul),
.markdown :deep(ol) {
  margin: 0 0 8px;
}

.markdown :deep(:last-child) {
  margin-bottom: 0;
}

.markdown :deep(pre) {
  padding: 8px 10px;
  border-radius: var(--radius-xs);
  background: var(--bg-muted);
  overflow-x: auto;
}

.markdown :deep(blockquote) {
  margin: 0 0 8px;
  padding-left: 10px;
  border-left: 3px solid var(--border-strong);
  color: var(--text-muted);
}
</style>
