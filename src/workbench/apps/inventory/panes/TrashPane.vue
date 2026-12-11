<template>
  <div class="inv-pane">
    <div class="inv-pane-head">
      <h1 class="inv-title">回收站</h1>
      <span class="inv-faint">删除的物品与位置保留 30 天，可以恢复</span>
      <span class="inv-spacer"></span>
      <button type="button" class="button secondary inv-sm is-danger" :disabled="readonly || !total" @click="purgeAll">清空回收站</button>
    </div>
    <section v-if="trash.locations.length" class="inv-section">
      <div class="inv-section-head"><h2>位置</h2><span class="chip">{{ trash.locations.length }}</span></div>
      <div v-for="location in trash.locations" :key="location.id" class="inv-trash-row">
        <span class="inv-tile tone-slate"><Ico :d="locationIcon(location.kind)" /></span>
        <span class="inv-trash-text"><strong>{{ location.name }}</strong><span class="inv-faint">{{ deletedAt(location.deletedAt) }}</span></span>
        <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="restoreLocation(location.id)">恢复</button>
        <button type="button" class="button ghost is-danger inv-sm" :disabled="readonly" @click="purge([], [location.id])">永久删除</button>
      </div>
    </section>
    <section class="inv-section">
      <div class="inv-section-head"><h2>物品</h2><span class="chip">{{ trash.items.length }}</span></div>
      <div v-for="item in trash.items" :key="item.id" class="inv-trash-row">
        <span class="inv-tile tone-slate"><Ico :d="UI_ICONS.trash" /></span>
        <span class="inv-trash-text">
          <strong>{{ item.name }}</strong>
          <span class="inv-faint">原位置 {{ locationPath(item.locationId) }} · {{ deletedAt(item.deletedAt) }}</span>
        </span>
        <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="restoreItem(item.id)">恢复</button>
        <button type="button" class="button ghost is-danger inv-sm" :disabled="readonly" @click="purge([item.id], [])">永久删除</button>
      </div>
      <p v-if="!trash.items.length" class="inv-section-empty">{{ error || (loading ? "加载中…" : "回收站是空的") }}</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { locationIcon, UI_ICONS } from "../icons";
import { errorText, useInventoryStore } from "../store";
import type { InventoryTrash } from "../types";
import { locationPath, run } from "../view";
import Ico from "../components/Ico.vue";

const store = useInventoryStore();
const readonly = store.readonly;
const trash = reactive<InventoryTrash>({ locations: [], items: [] });
const loading = ref(false);
const error = ref("");
const total = computed(() => trash.items.length + trash.locations.length);

const deletedAt = (iso: string | null) => {
  if (!iso) return "";
  const date = new Date(iso);
  return `${date.getMonth() + 1} 月 ${date.getDate()} 日删除`;
};

const load = async () => {
  loading.value = true;
  error.value = "";
  try {
    Object.assign(trash, await store.trash());
  } catch (err) {
    Object.assign(trash, { locations: [], items: [] });
    error.value = store.readonly.value ? "离线时看不到回收站" : errorText(err);
  } finally {
    loading.value = false;
  }
};

const restoreItem = async (id: string) => {
  if (await run(() => store.restoreItems([id]), "已恢复")) void load();
};

const restoreLocation = async (id: string) => {
  if (await run(() => store.restoreLocations([id]), "已恢复位置")) void load();
};

const purge = async (itemIds: string[], locationIds: string[]) => {
  if (await run(() => store.purgeTrash({ itemIds, locationIds }), "已永久删除")) void load();
};

const purgeAll = async () => {
  if (await run(() => store.purgeTrash({ all: true }), "已清空回收站")) void load();
};

watch(() => [store.space.value?.id, store.space.value?.seq], () => void load(), { immediate: true });
</script>
