<template>
  <Teleport to="body">
    <div v-if="open" class="modal-backdrop" @mousedown.self="closable && emit('close')">
      <div class="modal" :class="`is-${size}`" role="dialog" aria-modal="true" :aria-label="title">
        <header class="modal-header">
          <h2 class="modal-title">{{ title }}</h2>
          <button v-if="closable" class="btn btn-ghost btn-icon" type="button" aria-label="关闭" @click="emit('close')">✕</button>
        </header>
        <div class="modal-body">
          <slot />
        </div>
        <footer v-if="$slots.footer" class="modal-footer">
          <slot name="footer" />
        </footer>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { onBeforeUnmount, watch } from "vue";

const props = withDefaults(
  defineProps<{ open: boolean; title: string; size?: "sm" | "md" | "lg"; closable?: boolean }>(),
  { size: "md", closable: true }
);
const emit = defineEmits<{ close: [] }>();

function onKey(event: KeyboardEvent) {
  if (event.key === "Escape" && props.closable) emit("close");
}

watch(
  () => props.open,
  (open) => {
    if (open) window.addEventListener("keydown", onKey);
    else window.removeEventListener("keydown", onKey);
  },
  { immediate: true }
);
onBeforeUnmount(() => window.removeEventListener("keydown", onKey));
</script>

<style scoped>
.modal-backdrop {
  position: fixed;
  inset: 0;
  z-index: 50;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px 16px;
  background: var(--bg-overlay);
}

.modal {
  display: flex;
  flex-direction: column;
  width: 100%;
  max-height: calc(100vh - 48px);
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius);
  box-shadow: var(--shadow-float);
}

.modal.is-sm {
  max-width: 420px;
}

.modal.is-md {
  max-width: 600px;
}

.modal.is-lg {
  max-width: 880px;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 14px 18px;
  border-bottom: 1px solid var(--border);
}

.modal-title {
  margin: 0;
  color: var(--text-title);
  font-size: var(--font-title);
  font-weight: var(--weight-bold);
}

.modal-body {
  padding: 18px;
  overflow-y: auto;
  min-height: 0;
}

.modal-footer {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: 8px;
  padding: 12px 18px;
  border-top: 1px solid var(--border);
}

@media (max-width: 720px) {
  .modal-backdrop {
    padding: 8px;
  }

  .modal {
    max-height: calc(100vh - 16px);
  }
}
</style>
