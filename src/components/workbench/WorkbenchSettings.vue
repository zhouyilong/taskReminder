<template>
  <Modal :open="open" title="工作台设置" size="wide" hide-footer @close="emit('close')">
    <div class="wbs">
      <section class="wbs-section">
        <div class="wbs-head">标签栏</div>
        <div class="wbs-row">
          <label class="wbs-label" for="wbs-max-tabs">同时保留的应用</label>
          <select
            id="wbs-max-tabs"
            class="select wbs-select"
            :value="maxTabs"
            @change="setMaxTabs(Number(($event.target as HTMLSelectElement).value))"
          >
            <option v-for="count in TAB_COUNTS" :key="count" :value="count">{{ count }} 个</option>
          </select>
          <span class="field-hint">超出时自动关闭最久没有使用的应用（不会关掉当前应用）</span>
        </div>
      </section>

      <section class="wbs-section">
        <div class="wbs-head">
          <span>应用</span>
          <div class="search-field wbs-search">
            <svg viewBox="0 0 24 24" aria-hidden="true">
              <circle cx="11" cy="11" r="6.5" />
              <path d="M16 16l4 4" />
            </svg>
            <input v-model="keyword" class="input" placeholder="搜索应用" aria-label="搜索应用" />
          </div>
        </div>
        <ul class="wbs-list">
          <li v-for="app in shown" :key="app.key" class="wbs-app">
            <div class="wbs-app-row">
              <AppIcon :icon="app.icon" :color="app.color" :size="28" />
              <span class="wbs-app-name">
                {{ app.name }}
                <span class="cell-muted">{{ categoryName(app.category) }}</span>
              </span>
              <label class="wbs-mode">
                <span class="cell-muted">打开方式</span>
                <select
                  class="select wbs-select"
                  :aria-label="`${app.name}的打开方式`"
                  :data-app="app.key"
                  :value="openModeOf(app.key)"
                  @change="setOpenMode(app.key, ($event.target as HTMLSelectElement).value === 'window' ? 'window' : 'tab')"
                >
                  <option value="tab">工作台内</option>
                  <option value="window">独立窗口</option>
                </select>
              </label>
            </div>
            <!-- 应用自己的设置（在 registry.ts 的 WORKBENCH_APP_SETTINGS 登记）。 -->
            <div v-if="settingsFor(app.key)" class="wbs-app-extra">
              <component :is="settingsFor(app.key)" :app-key="app.key" />
            </div>
          </li>
          <li v-if="!shown.length" class="wbs-empty cell-muted">{{ apps.length ? "没有匹配的应用" : "暂无可用的应用" }}</li>
        </ul>
      </section>
    </div>
    <div class="wbs-foot">
      <span class="cell-muted">保存在本机，立即生效</span>
      <span class="wbs-spacer"></span>
      <button type="button" class="button secondary" @click="resetAll">恢复默认</button>
      <button type="button" class="button" @click="emit('close')">完成</button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 工作台设置（v3.2.15）：对所有应用通用——标签上限与每个应用的打开方式；应用列表来自目录，
// 新增应用自动出现。只存本机，改动立即生效。
import { computed, defineAsyncComponent, ref, watch, type Component } from "vue";
import Modal from "../Modal.vue";
import AppIcon from "./AppIcon.vue";
import { useAttention } from "../../composables/useAttention";
import { useWorkbench } from "../../composables/useWorkbench";
import { MAX_TABS_LIMIT, MIN_TABS, searchApps } from "../../workbench/catalog";
import { WORKBENCH_APP_SETTINGS } from "../../workbench/registry";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const { apps, categoryName, openModeOf, setOpenMode, maxTabs, setMaxTabs, resetWorkbenchSettings } = useWorkbench();
const { resetEnabled } = useAttention();
const resetAll = () => {
  resetWorkbenchSettings();
  resetEnabled();
};

const TAB_COUNTS = Array.from({ length: MAX_TABS_LIMIT - MIN_TABS + 1 }, (_, index) => MIN_TABS + index);
const keyword = ref("");
const shown = computed(() => searchApps(apps.value, keyword.value));
// 每次打开都从完整列表开始。
watch(
  () => props.open,
  open => {
    if (open) keyword.value = "";
  }
);

const settingsComponents = new Map<string, Component>();
const settingsFor = (key: string) => {
  const loader = WORKBENCH_APP_SETTINGS[key];
  if (!loader) return null;
  let component = settingsComponents.get(key);
  if (!component) {
    component = defineAsyncComponent(loader);
    settingsComponents.set(key, component);
  }
  return component;
};
</script>

<style scoped>
.cell-muted {
  font-size: var(--font-meta);
}

.wbs {
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.wbs-section {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.wbs-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  color: var(--text-title);
  font-size: var(--font-meta);
  font-weight: var(--weight-semibold);
}

.wbs-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.wbs-label {
  color: var(--text-base);
}

.wbs-select {
  width: auto;
  min-width: 110px;
}

.wbs-search {
  width: min(240px, 50%);
  margin-bottom: 0;
}

.wbs-list {
  display: flex;
  max-height: 340px;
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

.wbs-app {
  border-radius: var(--radius-sm);
}

.wbs-app:hover {
  background: var(--bg-hover);
}

.wbs-app-row {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 6px 8px;
}

.wbs-app-name {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: baseline;
  gap: 8px;
  overflow: hidden;
  color: var(--text-base);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wbs-mode {
  display: inline-flex;
  align-items: center;
  gap: 8px;
}

.wbs-app-extra {
  padding: 0 8px 8px 46px;
}

.wbs-empty {
  padding: 24px 0;
  text-align: center;
}

.wbs-foot {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-top: 16px;
}

.wbs-spacer {
  flex: 1;
}

@media (max-width: 640px) {
  .wbs-app-row {
    flex-wrap: wrap;
  }

  .wbs-search {
    width: 100%;
  }
}
</style>
