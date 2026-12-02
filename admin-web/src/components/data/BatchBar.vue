<template>
  <div v-if="count > 0" class="batch-bar">
    <span>已选 {{ count }} 条</span>
    <div class="btn-group">
      <slot />
      <button class="btn btn-sm btn-ghost" type="button" @click="emit('clear')">取消选择</button>
    </div>
  </div>
</template>

<script setup lang="ts">
defineProps<{ count: number }>();
const emit = defineEmits<{ clear: [] }>();
</script>

<style scoped>
.batch-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  margin-bottom: 12px;
  padding: 8px 12px;
  border: 1px solid var(--primary-border);
  border-radius: var(--radius-sm);
  background: var(--primary-soft);
  color: var(--primary-text);
  font-weight: var(--weight-semibold);
}
</style>
