<template>
  <div class="app standalone-tool">
    <header class="standalone-tool-bar">
      <AppVersionBadge />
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
    <UpdateDialogs />
  </div>
</template>

<script setup lang="ts">
import { defineAsyncComponent, onMounted } from "vue";
import { listen } from "@tauri-apps/api/event";
import AppVersionBadge from "./components/AppVersionBadge.vue";
import ContextMenu from "./components/ContextMenu.vue";
import UpdateDialogs from "./components/UpdateDialogs.vue";
import WindowPinButton from "./components/WindowPinButton.vue";
import { useWorkbench } from "./composables/useWorkbench";
import type { WorkbenchTarget } from "./workbench/attention";
import { REGISTERED_APP_KEYS, WORKBENCH_APP_LOADERS } from "./workbench/registry";
import { requestTarget } from "./workbench/target";
import "./workbench/apps/apps.css";

const props = defineProps<{ label: string }>();
const key = props.label.replace(/^workbench-/, "");
const component = REGISTERED_APP_KEYS.includes(key) ? defineAsyncComponent(WORKBENCH_APP_LOADERS[key]) : null;
const { appMap, load, loading, loadError, installListener } = useWorkbench();

// 打开后要到达的位置（v3.2.26）：新窗口由初始化脚本带入，已打开的窗口由事件带入。
// 初始化脚本在每次重新加载时都会执行（如切换账号），只认第一次。
const TARGET_TAKEN = "workbenchTargetTaken";
const acceptTarget = (target?: WorkbenchTarget | null) => {
  if (target?.app === key) requestTarget(target);
};
if (!sessionStorage.getItem(TARGET_TAKEN)) {
  acceptTarget((window as Window & { __WORKBENCH_TARGET__?: WorkbenchTarget | null }).__WORKBENCH_TARGET__);
  sessionStorage.setItem(TARGET_TAKEN, "1");
}

onMounted(() => {
  listen<WorkbenchTarget>("workbench-open-target", ({ payload }) => acceptTarget(payload)).catch(error =>
    console.warn("[workbench] 监听打开位置失败", error)
  );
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
