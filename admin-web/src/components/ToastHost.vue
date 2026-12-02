<template>
  <div class="toast-host" aria-live="polite">
    <div v-for="toast in toasts" :key="toast.id" class="toast" :class="`is-${toast.kind}`" @click="dismiss(toast.id)">
      {{ toast.text }}
    </div>
  </div>
</template>

<script setup lang="ts">
import { useToast } from "../composables/useToast";

const { toasts, dismiss } = useToast();
</script>

<style scoped>
.toast-host {
  position: fixed;
  right: 16px;
  bottom: 16px;
  z-index: 80;
  display: flex;
  flex-direction: column;
  gap: 8px;
  max-width: min(420px, calc(100vw - 32px));
}

.toast {
  padding: 10px 14px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-elevated);
  box-shadow: var(--shadow-float);
  cursor: pointer;
  word-break: break-word;
}

.toast.is-success {
  border-color: var(--success-border);
  color: var(--success-text);
}

.toast.is-error {
  border-color: var(--danger-border);
  color: var(--danger-text);
}

.toast.is-info {
  border-color: var(--primary-border);
  color: var(--primary-text);
}
</style>
