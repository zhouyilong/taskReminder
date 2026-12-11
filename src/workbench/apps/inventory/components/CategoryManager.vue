<template>
  <Modal :open="ui.categories" title="管理分类" hide-footer @close="ui.categories = false">
    <div class="inv-form">
      <div v-for="category in store.categories.value" :key="category.id" class="inv-cat-row">
        <span class="inv-tile" :class="`tone-${categoryTone(category.icon)}`"><Ico :d="categoryIcon(category.icon)" /></span>
        <input
          class="input"
          :value="category.name"
          maxlength="10"
          :aria-label="`${category.name} 的名称`"
          @change="rename(category.id, ($event.target as HTMLInputElement).value, category.name)"
        />
        <select class="input inv-select" :value="category.icon" aria-label="图标" @change="setIcon(category.id, ($event.target as HTMLSelectElement).value)">
          <option v-for="icon in CATEGORY_ICON_KEYS" :key="icon" :value="icon">{{ ICON_NAMES[icon] ?? icon }}</option>
        </select>
        <span class="inv-faint inv-cat-count">{{ counts.get(category.id) ?? 0 }} 件</span>
        <button type="button" class="button ghost is-danger inv-icon-btn" :aria-label="`删除 ${category.name}`" @click="remove(category.id, category.name)">
          <Ico :d="UI_ICONS.trash" />
        </button>
      </div>
      <form class="inv-cat-row" @submit.prevent="add">
        <span class="inv-tile tone-slate"><Ico :d="UI_ICONS.plus" /></span>
        <input v-model="newName" class="input" maxlength="10" placeholder="新分类名称" aria-label="新分类名称" />
        <select v-model="newIcon" class="input inv-select" aria-label="新分类图标">
          <option v-for="icon in CATEGORY_ICON_KEYS" :key="icon" :value="icon">{{ ICON_NAMES[icon] ?? icon }}</option>
        </select>
        <button type="submit" class="button inv-sm" :disabled="!newName.trim()">添加</button>
      </form>
      <p class="inv-faint">删除分类后，其中的物品变为“未分类”。</p>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import Modal from "../../../../components/Modal.vue";
import { CATEGORY_ICON_KEYS, categoryIcon, categoryTone, UI_ICONS } from "../icons";
import { newId } from "../logic";
import { useInventoryStore } from "../store";
import { run, ui } from "../view";
import Ico from "./Ico.vue";

const ICON_NAMES: Record<string, string> = {
  shirt: "衣物",
  cup: "饮食",
  pill: "药品",
  file: "文件",
  device: "数码",
  tool: "工具",
  home: "日用",
  sparkle: "个护",
  book: "书籍",
  toy: "玩具",
  gift: "礼物",
  box: "箱子"
};

const store = useInventoryStore();
const newName = ref("");
const newIcon = ref("box");
const counts = computed(() => {
  const map = new Map<string, number>();
  for (const item of store.items.value) {
    if (item.categoryId) map.set(item.categoryId, (map.get(item.categoryId) ?? 0) + 1);
  }
  return map;
});

const rename = (id: string, value: string, old: string) => {
  const name = value.trim();
  if (name && name !== old) void run(() => store.updateCategory(id, { name }), "已改名");
};

const setIcon = (id: string, icon: string) => void run(() => store.updateCategory(id, { icon }));

const remove = (id: string, name: string) => void run(() => store.deleteCategory(id), `已删除分类“${name}”`);

const add = async () => {
  const name = newName.value.trim();
  if (!name) return;
  if (await run(() => store.createCategory({ id: newId(), name, icon: newIcon.value }), `已添加分类“${name}”`)) {
    newName.value = "";
  }
};
</script>
