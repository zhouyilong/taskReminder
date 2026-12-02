<template>
  <div v-if="total > 0" class="pagination">
    <span class="muted">共 {{ total }} 条</span>
    <div class="pager">
      <select v-model.number="size" class="select page-size" aria-label="每页条数">
        <option v-for="option in [10, 20, 50, 100]" :key="option" :value="option">{{ option }} 条/页</option>
      </select>
      <button class="btn btn-sm" type="button" :disabled="page <= 1" @click="go(1)">首页</button>
      <button class="btn btn-sm" type="button" :disabled="page <= 1" @click="go(page - 1)">上一页</button>
      <span class="page-info">{{ page }} / {{ pages }}</span>
      <button class="btn btn-sm" type="button" :disabled="page >= pages" @click="go(page + 1)">下一页</button>
      <button class="btn btn-sm" type="button" :disabled="page >= pages" @click="go(pages)">末页</button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";

const props = defineProps<{ total: number; page: number; pageSize: number }>();
const emit = defineEmits<{ "update:page": [number]; "update:pageSize": [number] }>();

const pages = computed(() => Math.max(1, Math.ceil(props.total / props.pageSize)));
const size = computed({
  get: () => props.pageSize,
  set: (value: number) => {
    emit("update:pageSize", value);
    emit("update:page", 1);
  }
});

function go(target: number) {
  emit("update:page", Math.min(pages.value, Math.max(1, target)));
}
</script>

<style scoped>
.pagination {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
  padding-top: 14px;
}

.pager {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.page-size {
  width: auto;
  min-height: 26px;
  padding: 2px 8px;
  font-size: var(--font-meta);
}

.page-info {
  min-width: 56px;
  text-align: center;
  color: var(--text-muted);
}
</style>
