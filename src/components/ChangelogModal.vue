<template>
  <Modal :open="open" title="更新日志" size="wide" hide-footer @close="closeChangelog">
    <div v-if="entries.length" class="changelog">
      <nav class="changelog-versions" aria-label="版本列表">
        <button
          v-for="entry in entries"
          :key="entry.version"
          type="button"
          class="changelog-version"
          :class="{ active: entry.version === selected }"
          :aria-current="entry.version === selected ? 'true' : undefined"
          @click="selected = entry.version"
        >
          <span>v{{ entry.version }}</span>
          <span v-if="entry.version === currentVersion" class="chip changelog-current">当前</span>
        </button>
      </nav>
      <select v-model="selected" class="select changelog-select" aria-label="选择版本">
        <option v-for="entry in entries" :key="entry.version" :value="entry.version">
          v{{ entry.version }}{{ entry.version === currentVersion ? "（当前）" : "" }}
        </option>
      </select>
      <article ref="article" class="changelog-notes">
        <h3 class="changelog-title">v{{ active?.version }}</h3>
        <MarkdownView :source="active?.notes ?? ''" empty-text="该版本没有更新说明" />
      </article>
    </div>
    <div v-else class="table-empty">
      <span class="table-empty-title">暂无更新日志</span>
    </div>
    <div class="modal-actions">
      <button class="button secondary" type="button" @click="closeChangelog">关闭</button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Modal from "./Modal.vue";
import MarkdownView from "./MarkdownView.vue";
import { useChangelog } from "../composables/useChangelog";

const { open, selected, entries, currentVersion, closeChangelog } = useChangelog();
const article = ref<HTMLElement | null>(null);
const active = computed(() => entries.value.find(entry => entry.version === selected.value) ?? entries.value[0] ?? null);

// 切换版本时回到说明开头。
watch(selected, () => void nextTick(() => article.value?.scrollTo?.({ top: 0 })));
</script>

<style scoped>
.changelog {
  display: grid;
  grid-template-columns: 150px minmax(0, 1fr);
  gap: 16px;
  height: min(60vh, 520px);
  min-height: 260px;
}

.changelog-versions {
  display: flex;
  flex-direction: column;
  gap: 2px;
  overflow-y: auto;
  padding-right: 4px;
  border-right: 1px solid var(--border);
}

.changelog-version {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 6px;
  padding: 7px 10px;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-base);
  font: inherit;
  font-size: var(--font-body);
  text-align: left;
  cursor: pointer;
}

.changelog-version:hover {
  background: var(--bg-hover);
}

.changelog-version.active {
  background: var(--primary-soft);
  color: var(--primary-text);
  font-weight: 600;
}

.changelog-current {
  font-size: var(--font-meta);
}

.changelog-select {
  display: none;
}

.changelog-notes {
  min-width: 0;
  overflow-y: auto;
  padding-right: 6px;
  color: var(--text-base);
}

.changelog-title {
  margin: 0 0 8px;
  color: var(--text-title);
  font-size: var(--font-title);
}

@media (max-width: 640px) {
  .changelog {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
    gap: 10px;
  }

  .changelog-versions {
    display: none;
  }

  .changelog-select {
    display: block;
    width: 100%;
  }
}
</style>
