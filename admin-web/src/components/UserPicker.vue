<template>
  <div class="picker">
    <input
      v-model="keyword"
      class="input"
      placeholder="搜索用户名或昵称选择账号"
      @focus="open = true"
      @blur="close"
      @keydown.down.prevent="move(1)"
      @keydown.up.prevent="move(-1)"
      @keydown.enter.prevent="pickActive"
    />
    <ul v-if="open && (options.length || loading)" class="picker-list">
      <li v-if="loading && !options.length" class="picker-empty">搜索中…</li>
      <li
        v-for="(user, index) in options"
        :key="user.id"
        class="picker-item"
        :class="{ 'is-active': index === active }"
        @mousedown.prevent="pick(user)"
      >
        <span class="cell-title">{{ user.username }}</span>
        <span class="muted">{{ user.nickname }}</span>
        <span class="chip">{{ user.roleName || user.roleKey }}</span>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import { usersApi } from "../api/endpoints";
import type { AdminUserSummary } from "../types";

const props = defineProps<{ selected: AdminUserSummary | null }>();
const emit = defineEmits<{ select: [AdminUserSummary] }>();

const keyword = ref(props.selected?.username ?? "");
const options = ref<AdminUserSummary[]>([]);
const open = ref(false);
const loading = ref(false);
const active = ref(0);
let timer: ReturnType<typeof setTimeout> | null = null;
let seq = 0;

watch(
  () => props.selected,
  (user) => {
    if (user) keyword.value = user.username;
  }
);

async function search() {
  const current = ++seq;
  loading.value = true;
  try {
    const result = await usersApi.list({ q: keyword.value.trim(), page: 1, pageSize: 10 });
    if (current === seq) {
      options.value = result.items;
      active.value = 0;
    }
  } finally {
    if (current === seq) loading.value = false;
  }
}

watch([keyword, open], () => {
  if (!open.value) return;
  if (timer) clearTimeout(timer);
  timer = setTimeout(() => void search(), 200);
});

function move(delta: number) {
  if (!options.value.length) return;
  active.value = (active.value + delta + options.value.length) % options.value.length;
}

function pick(user: AdminUserSummary) {
  keyword.value = user.username;
  open.value = false;
  emit("select", user);
}

function pickActive() {
  const user = options.value[active.value];
  if (user) pick(user);
}

function close() {
  setTimeout(() => {
    open.value = false;
    if (props.selected) keyword.value = props.selected.username;
  }, 120);
}
</script>

<style scoped>
.picker {
  position: relative;
  width: min(360px, 100%);
}

.picker-list {
  position: absolute;
  top: calc(100% + 4px);
  left: 0;
  right: 0;
  z-index: 20;
  margin: 0;
  padding: 4px;
  list-style: none;
  max-height: 320px;
  overflow-y: auto;
  background: var(--bg-elevated);
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  box-shadow: var(--shadow-float);
}

.picker-item {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 8px 10px;
  border-radius: var(--radius-xs);
  cursor: pointer;
}

.picker-item.is-active,
.picker-item:hover {
  background: var(--bg-hover);
}

.picker-item .chip {
  margin-left: auto;
}

.picker-empty {
  padding: 8px 10px;
  color: var(--text-faint);
}
</style>
