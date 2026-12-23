<template>
  <div v-if="current" class="download-bar" role="status">
    <span class="download-bar-name" :title="current.name">{{ current.name }}</span>
    <progress :value="downloadPercent(current)" max="100" :aria-label="`${current.name} 下载进度`" />
    <span>{{ downloadText(current) }}</span>
    <span v-if="activeCount > 1" class="download-bar-count">共 {{ activeCount }} 个</span>
    <button v-if="downloadPhase(current) === 'downloading'" type="button" class="download-bar-btn" @click="cancel(current.id)">取消</button>
  </div>
  <div v-else-if="message" class="download-bar" role="status">
    <span class="download-bar-name">{{ message.text }}</span>
    <button v-if="message.path" type="button" class="download-bar-btn" @click="reveal(message.path)">打开文件夹</button>
  </div>
</template>

<script setup lang="ts">
// 保存文件的进度条（v3.2.26）：聊天、收藏、图片查看器与微盘共用。
import { api } from "../api";
import { downloadPercent, downloadPhase, downloadText } from "../chatDownloads";
import { errorMessage } from "../format";
import { useDownloads } from "../composables/useDownloads";

const { current, activeCount, message, cancel } = useDownloads();

const reveal = async (path: string) => {
  try {
    await api.chatRevealFile(path);
  } catch (error) {
    alert(errorMessage(error));
  }
};
</script>

<style scoped>
.download-bar {
  display: flex;
  flex: none;
  align-items: center;
  gap: 10px;
  min-width: 0;
  padding: 7px 12px;
  border-radius: var(--radius-sm);
  background: var(--primary-soft);
  color: var(--primary-text);
  font-size: var(--font-meta);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.download-bar-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  color: var(--text-title);
  text-overflow: ellipsis;
}

.download-bar progress {
  flex: 0 1 100px;
  width: 100px;
  min-width: 40px;
  height: 6px;
  accent-color: var(--primary);
}

.download-bar-count {
  color: var(--text-muted);
}

.download-bar-btn {
  padding: 2px 7px;
  border: none;
  border-radius: var(--radius-mini);
  background: transparent;
  color: var(--primary-text);
  font-size: var(--font-meta);
  cursor: pointer;
}

.download-bar-btn:hover {
  background: var(--bg-hover);
}
</style>
