<template>
  <div class="app standalone-tool">
    <header class="standalone-tool-bar">
      <span class="cell-muted standalone-tool-hint">{{ appMap.get(key)?.description }}</span>
      <WindowPinButton />
    </header>
    <main class="standalone-tool-body">
      <component :is="component" v-if="component && appMap.has(key)" />
      <div v-else class="table-empty">
        <span>{{ loading ? "正在加载…" : loadError || "该应用已下架或当前版本不支持" }}</span>
        <button v-if="!loading" class="button secondary" type="button" @click="load(true)">重新加载</button>
      </div>
    </main>
    <ContextMenu />
  </div>
</template>

<script setup lang="ts">
import { defineAsyncComponent, onMounted } from "vue";
import ContextMenu from "./components/ContextMenu.vue";
import WindowPinButton from "./components/WindowPinButton.vue";
import { useWorkbench } from "./composables/useWorkbench";
import { REGISTERED_APP_KEYS, WORKBENCH_APP_LOADERS } from "./workbench/registry";
import "./workbench/apps/apps.css";

const props = defineProps<{ label: string }>();
const key = props.label.replace(/^workbench-/, "");
const component = REGISTERED_APP_KEYS.includes(key) ? defineAsyncComponent(WORKBENCH_APP_LOADERS[key]) : null;
const { appMap, load, loading, loadError, installListener } = useWorkbench();
onMounted(() => {
  void installListener();
  void load();
});
</script>

<style scoped>
.standalone-tool-bar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 10px 16px 0;
}

.standalone-tool-hint {
  flex: 1;
  font-size: var(--font-meta);
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

/* 与工作台标签内的 .wb-app-host 一致用纵向 flex，子应用根节点的 flex: 1 才能撑满窗口高度。 */
.standalone-tool-body {
  display: flex;
  flex: 1;
  flex-direction: column;
  min-height: 0;
  box-sizing: border-box;
  overflow: auto;
  padding: 10px 16px 16px;
}
</style>
