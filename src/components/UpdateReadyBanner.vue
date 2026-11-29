<template>
  <aside v-if="bannerVisible && status?.release" class="release-banner" aria-label="软件更新">
    <div class="release-banner-message" role="status">
      <span class="release-banner-icon" aria-hidden="true">↑</span>
      <strong v-if="status.phase === 'installing'">正在准备安装 v{{ status.release.version }}…</strong>
      <strong v-else>新版本 v{{ status.release.version }} 已下载完成，点击即可更新</strong>
    </div>
    <div class="release-banner-actions">
      <button class="button secondary" type="button" :disabled="!ready" @click="openUpdateDialog('notes')">更新内容</button>
      <button class="button" type="button" :disabled="!ready" @click="openUpdateDialog('install')">
        {{ ready ? "立即更新" : "正在准备安装…" }}
      </button>
      <button class="button secondary" type="button" :disabled="!ready" @click="dismissBanner">稍后</button>
    </div>
  </aside>
</template>

<script setup lang="ts">
import { useUpdater } from "../composables/useUpdater";

const { status, ready, bannerVisible, openUpdateDialog, dismissBanner } = useUpdater();
</script>

<style scoped>
.release-banner {
  flex: none;
  display: flex;
  flex-wrap: wrap;
  justify-content: space-between;
  align-items: center;
  gap: 8px 16px;
  min-height: 46px;
  margin-bottom: 14px;
  padding: 5px 8px 5px 12px;
  border: 1px solid var(--primary-border);
  border-radius: 10px;
  background: var(--primary-soft);
  color: var(--primary-text);
}
.release-banner-message,
.release-banner-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
.release-banner-message {
  flex-wrap: nowrap;
  font-size: var(--font-body);
}
.release-banner-icon {
  display: grid;
  flex: 0 0 24px;
  width: 24px;
  height: 24px;
  place-items: center;
  border: 1px solid var(--primary-border);
  border-radius: 6px;
}
.release-banner-actions .button {
  min-height: 30px;
  padding: 4px 9px;
}
</style>
