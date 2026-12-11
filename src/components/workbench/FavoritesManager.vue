<template>
  <Modal :open="open" title="管理常用" size="wide" @close="emit('close')" @confirm="save">
    <div class="wb-fav">
      <section class="wb-fav-col">
        <div class="wb-fav-head">
          <span>已添加 {{ draft.length }} / {{ MAX_FAVORITES }}</span>
          <span class="cell-muted">拖动或用箭头调整顺序</span>
        </div>
        <ol ref="listEl" class="wb-fav-list">
          <li
            v-for="(key, index) in draft"
            :key="key"
            class="wb-fav-row"
            :class="{ 'is-dragging': dragIndex === index, 'is-over': overIndex === index && dragIndex !== index }"
          >
            <button
              type="button"
              class="wb-fav-grip"
              title="拖动调整顺序"
              aria-label="拖动调整顺序"
              @pointerdown.prevent="startDrag(index, $event)"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 6h.01M15 6h.01M9 12h.01M15 12h.01M9 18h.01M15 18h.01" /></svg>
            </button>
            <template v-if="appMap.get(key)">
              <AppIcon :icon="appMap.get(key)!.icon" :color="appMap.get(key)!.color" :size="28" />
              <span class="wb-fav-name">{{ appMap.get(key)!.name }}</span>
            </template>
            <span v-else class="wb-fav-name cell-muted">{{ key }}（已下架）</span>
            <button type="button" class="wb-fav-btn" :disabled="index === 0" aria-label="上移" @click="move(index, index - 1)">↑</button>
            <button type="button" class="wb-fav-btn" :disabled="index === draft.length - 1" aria-label="下移" @click="move(index, index + 1)">↓</button>
            <button type="button" class="wb-fav-btn" aria-label="移出常用" @click="remove(key)">移出</button>
          </li>
          <li v-if="!draft.length" class="wb-fav-empty cell-muted">还没有常用应用，从右侧添加</li>
        </ol>
      </section>
      <section class="wb-fav-col">
        <div class="wb-fav-head"><span>可添加</span></div>
        <ul class="wb-fav-list">
          <li v-for="app in rest" :key="app.key" class="wb-fav-row">
            <AppIcon :icon="app.icon" :color="app.color" :size="28" />
            <span class="wb-fav-name">
              {{ app.name }}
              <span class="cell-muted">{{ categoryName(app.category) }}</span>
            </span>
            <button type="button" class="wb-fav-btn" :disabled="draft.length >= MAX_FAVORITES" @click="add(app.key)">添加</button>
          </li>
          <li v-if="!rest.length" class="wb-fav-empty cell-muted">全部应用都已加入常用</li>
        </ul>
      </section>
    </div>
    <div class="wb-fav-foot">
      <button type="button" class="button secondary" @click="resetToFeatured">恢复为推荐</button>
      <span class="cell-muted">{{ prefsSupported ? "常用跟账号保存在云端，换设备也在" : "常用保存在本机" }}</span>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 管理常用应用（v3.2.8）：调整顺序、移出与添加，确认后一次保存。
import { computed, onBeforeUnmount, ref, watch } from "vue";
import Modal from "../Modal.vue";
import AppIcon from "./AppIcon.vue";
import { MAX_FAVORITES, moveFavorite } from "../../workbench/catalog";
import { useWorkbench } from "../../composables/useWorkbench";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ (e: "close"): void }>();

const { apps, appMap, effectiveFavorites, prefsSupported, categoryName, setFavorites } = useWorkbench();
const draft = ref<string[]>([]);

watch(
  () => props.open,
  open => {
    if (open) draft.value = [...effectiveFavorites.value];
  }
);

const rest = computed(() => apps.value.filter(app => !draft.value.includes(app.key)));

const move = (from: number, to: number) => {
  draft.value = moveFavorite(draft.value, from, to);
};
const remove = (key: string) => {
  draft.value = draft.value.filter(item => item !== key);
};
const add = (key: string) => {
  if (draft.value.length < MAX_FAVORITES && !draft.value.includes(key)) draft.value = [...draft.value, key];
};
const resetToFeatured = () => {
  draft.value = apps.value.filter(app => app.featured).map(app => app.key);
};

const save = async () => {
  await setFavorites(draft.value);
  emit("close");
};

// 拖动排序：用指针事件（不用 HTML5 原生拖放，Windows WebView 会拦截）。
const listEl = ref<HTMLElement | null>(null);
const dragIndex = ref<number | null>(null);
const overIndex = ref<number | null>(null);

const rowIndexAt = (y: number) => {
  const rows = [...(listEl.value?.querySelectorAll<HTMLElement>(".wb-fav-row") ?? [])];
  const index = rows.findIndex(row => {
    const rect = row.getBoundingClientRect();
    return y >= rect.top && y <= rect.bottom;
  });
  return index >= 0 ? index : null;
};

const onPointerMove = (event: PointerEvent) => {
  if (dragIndex.value === null) return;
  const index = rowIndexAt(event.clientY);
  if (index !== null) overIndex.value = index;
};

const stopDrag = () => {
  if (dragIndex.value !== null && overIndex.value !== null) move(dragIndex.value, overIndex.value);
  dragIndex.value = null;
  overIndex.value = null;
  window.removeEventListener("pointermove", onPointerMove);
  window.removeEventListener("pointerup", stopDrag);
};

const startDrag = (index: number, _event: PointerEvent) => {
  dragIndex.value = index;
  overIndex.value = index;
  window.addEventListener("pointermove", onPointerMove);
  window.addEventListener("pointerup", stopDrag);
};

onBeforeUnmount(stopDrag);
</script>

<style scoped>
.cell-muted {
  font-size: var(--font-meta);
}

.wb-fav {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
}

.wb-fav-col {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 8px;
}

.wb-fav-head {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 8px;
  color: var(--text-base);
  font-size: var(--font-meta);
  font-weight: var(--weight-semibold);
}

.wb-fav-list {
  display: flex;
  height: 340px;
  flex-direction: column;
  gap: 4px;
  margin: 0;
  padding: 6px;
  overflow-y: auto;
  list-style: none;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-input);
}

.wb-fav-row {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 42px;
  padding: 0 6px;
  border-radius: var(--radius-xs);
  background: var(--bg-surface);
}

.wb-fav-row.is-dragging {
  opacity: 0.55;
}

.wb-fav-row.is-over {
  box-shadow: inset 0 0 0 1px var(--primary-border);
}

.wb-fav-name {
  display: flex;
  min-width: 0;
  flex: 1;
  flex-direction: column;
  color: var(--text-title);
  font-size: var(--font-body);
}

.wb-fav-grip {
  display: inline-flex;
  padding: 2px;
  border: none;
  background: transparent;
  color: var(--text-faint);
  cursor: grab;
}

.wb-fav-grip svg {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 3;
  stroke-linecap: round;
}

.wb-fav-btn {
  min-width: 28px;
  height: 26px;
  padding: 0 8px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-xs);
  background: var(--bg-elevated);
  color: var(--text-base);
  font: inherit;
  font-size: var(--font-meta);
  cursor: pointer;
}

.wb-fav-btn:disabled {
  cursor: not-allowed;
  opacity: 0.45;
}

.wb-fav-empty {
  padding: 18px;
  text-align: center;
}

.wb-fav-foot {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 14px;
}

@media (max-width: 760px) {
  .wb-fav {
    grid-template-columns: minmax(0, 1fr);
  }

  .wb-fav-list {
    height: 220px;
  }
}
</style>
