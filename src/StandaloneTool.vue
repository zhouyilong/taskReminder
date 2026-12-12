<template>
  <main class="app standalone-tool">
    <component :is="component" v-if="component && appMap.has(key)" />
    <div v-else class="table-empty">
      <span>{{ loading ? "正在加载…" : loadError || "该应用已下架或当前版本不支持" }}</span>
      <button v-if="!loading" class="button secondary" type="button" @click="load(true)">重新加载</button>
    </div>
    <ContextMenu />
  </main>
</template>

<script setup lang="ts">
import { defineAsyncComponent, onMounted } from "vue";
import ContextMenu from "./components/ContextMenu.vue";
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
.standalone-tool {
  box-sizing: border-box;
  overflow: auto;
  padding: 16px;
}
</style>
