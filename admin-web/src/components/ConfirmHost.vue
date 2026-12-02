<template>
  <Modal :open="Boolean(pending)" :title="pending?.title ?? ''" size="sm" @close="settle(false)">
    <template v-if="pending">
      <p class="confirm-message">{{ pending.message }}</p>
      <label v-if="pending.requireText" class="field">
        <span class="field-label">请输入「{{ pending.requireText }}」确认</span>
        <input v-model="typed" class="input" autocomplete="off" @keydown.enter="submit" />
      </label>
    </template>
    <template #footer>
      <button class="btn" type="button" @click="settle(false)">取消</button>
      <button
        class="btn"
        :class="pending?.danger ? 'btn-danger' : 'btn-primary'"
        type="button"
        :disabled="!canConfirm"
        @click="submit"
      >
        {{ pending?.confirmText || "确定" }}
      </button>
    </template>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Modal from "./Modal.vue";
import { useConfirm } from "../composables/useConfirm";

const { pending, settle } = useConfirm();
const typed = ref("");

watch(pending, () => (typed.value = ""));

const canConfirm = computed(() => !pending.value?.requireText || typed.value.trim() === pending.value.requireText);

function submit() {
  if (canConfirm.value) settle(true);
}
</script>

<style scoped>
.confirm-message {
  margin: 0 0 14px;
  white-space: pre-line;
}
</style>
