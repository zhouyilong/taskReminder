<template>
  <Modal :open="!!dialog && !!dialogRelease" :title="dialog === 'install' ? '确认软件更新' : '更新内容'"
    hide-footer @close="closeUpdateDialog">
    <div v-if="dialogRelease" class="modal-section">
      <strong class="cell-title">v{{ dialogRelease.version }}</strong>
      <p class="release-notes" :class="{ summary: dialog === 'install' }">{{ dialogRelease.notes || "暂无更新说明" }}</p>
      <p v-if="dialog === 'install'">应用将退出并开始安装，完成后自动重启。</p>
      <p v-if="dialog === 'install' && actionError" class="release-error" role="alert">{{ actionError }}</p>
    </div>
    <div class="modal-actions">
      <button class="button secondary" type="button" :disabled="confirmingInstall" @click="closeUpdateDialog">
        {{ dialog === "install" ? "取消" : "关闭" }}
      </button>
      <button v-if="dialog === 'install'" class="button" type="button"
        :disabled="confirmingInstall || !ready || status?.release?.id !== dialogRelease?.id" @click="confirmInstall">
        {{ confirmingInstall ? "正在准备安装…" : "确认安装并重启" }}
      </button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import Modal from "./Modal.vue";
import { useUpdater } from "../composables/useUpdater";

const { dialog, dialogRelease, status, actionError, ready, confirmingInstall, closeUpdateDialog, confirmInstall } = useUpdater();
</script>

<style scoped>
.release-notes {
  margin: 8px 0;
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  max-height: 330px;
  overflow: auto;
}
.release-notes.summary { max-height: 130px; }
.release-error { color: var(--danger-text); }
</style>
