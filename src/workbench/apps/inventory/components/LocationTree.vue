<template>
  <div class="inv-tree" role="tree" aria-label="位置">
    <div
      v-for="row in rows"
      :key="row.location.id"
      class="inv-tree-row"
      :class="{
        'is-active': ui.view === 'browse' && !ui.query && ui.locationId === row.location.id,
        'is-drop': drag.active && drag.overId === row.location.id
      }"
      :style="{ paddingLeft: `${(row.depth - 1) * 16 + 4}px` }"
      role="treeitem"
      :aria-expanded="row.children.length ? isOpen(row.location.id) : undefined"
      :data-drop-location="row.location.id"
      @contextmenu.prevent.stop="openMenu($event, row.location.id)"
    >
      <button
        type="button"
        class="inv-tree-caret"
        :class="{ 'is-empty': !row.children.length }"
        :aria-label="isOpen(row.location.id) ? '收起' : '展开'"
        :tabindex="row.children.length ? 0 : -1"
        @click="toggle(row.location.id)"
      >
        <Ico v-if="row.children.length" :d="isOpen(row.location.id) ? UI_ICONS.chevronDown : UI_ICONS.chevronRight" :size="12" />
      </button>
      <button type="button" class="inv-tree-main" :title="row.location.note || row.location.name" @click="browse(row.location.id)">
        <Ico :d="locationIcon(row.location.kind)" :size="15" />
        <span class="inv-tree-name">{{ row.location.name }}</span>
        <span class="inv-tree-count">{{ derived.counts.value.total.get(row.location.id) ?? "" }}</span>
      </button>
    </div>
    <div
      class="inv-tree-row"
      :class="{
        'is-active': ui.view === 'browse' && !ui.query && ui.locationId === UNPLACED,
        'is-drop': drag.active && drag.overId === UNPLACED
      }"
      :data-drop-location="UNPLACED"
    >
      <span class="inv-tree-caret is-empty"></span>
      <button type="button" class="inv-tree-main" @click="browse(UNPLACED)">
        <Ico :d="UI_ICONS.help" :size="15" />
        <span class="inv-tree-name">未放置</span>
        <span class="inv-tree-count">{{ derived.counts.value.unplaced || "" }}</span>
      </button>
    </div>
    <p v-if="!rows.length" class="inv-faint inv-tree-empty">还没有位置，点上方“+”新建房间</p>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { copyText, useContextMenu } from "../../../sdk";
import { drag } from "../drag";
import { locationIcon, UI_ICONS } from "../icons";
import { buildTree, flattenTree, UNPLACED } from "../logic";
import { useInventoryStore } from "../store";
import { browse, derived, locationPath, persistUi, toast, ui } from "../view";
import Ico from "./Ico.vue";

const store = useInventoryStore();
const tree = computed(() => buildTree(store.locations.value));
const expanded = computed(() => new Set(ui.expanded));
const rows = computed(() => flattenTree(tree.value, expanded.value));
const isOpen = (id: string) => expanded.value.has(id);

const { showContextMenu } = useContextMenu();
const openMenu = (event: MouseEvent, id: string) => {
  const space = store.space.value;
  if (!space) return;
  const path = `${space.name} › ${locationPath(id)}`;
  showContextMenu(event, [{
    label: "复制位置路径",
    action: async () => {
      if (await copyText(path)) toast("已复制位置路径");
      else toast("复制失败，请检查剪贴板权限", "error");
    }
  }]);
};

const toggle = (id: string) => {
  ui.expanded = isOpen(id) ? ui.expanded.filter(value => value !== id) : [...ui.expanded, id];
  persistUi();
};
</script>
