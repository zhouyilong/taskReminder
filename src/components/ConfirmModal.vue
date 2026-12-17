<!-- 全局确认框，由 `useDialogs().confirmAction` 打开；主窗口与独立聊天窗口各挂一份。 -->
<template>
  <Modal :open="confirmState.open" :title="confirmState.title" @close="closeConfirm" @confirm="runConfirm">
    <div class="modal-text">{{ confirmState.option && confirmState.checked ? confirmState.option.message : confirmState.message }}</div>
    <label v-if="confirmState.option" class="confirm-option">
      <input v-model="confirmState.checked" type="checkbox" />
      {{ confirmState.option.label }}
    </label>
  </Modal>
</template>

<script setup lang="ts">
import Modal from "./Modal.vue";
import { useDialogs } from "../composables/useDialogs";

const { confirmState, closeConfirm, runConfirm } = useDialogs();
</script>

<style scoped>
.confirm-option {
  margin-top: 14px;
  color: var(--text-base);
  font-size: var(--font-body);
}
</style>
