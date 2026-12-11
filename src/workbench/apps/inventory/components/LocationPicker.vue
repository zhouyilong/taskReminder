<template>
  <Modal :open="open" :title="title" hide-footer @close="emit('close')">
    <div class="inv-form inv-picker">
      <div class="inv-picker-top">
        <select v-if="allowSpace && spaces.length > 1" v-model="spaceId" class="input inv-select" aria-label="空间">
          <option v-for="space in spaces" :key="space.id" :value="space.id">{{ space.name }}{{ space.kind === "personal" ? "（个人）" : "" }}</option>
        </select>
        <div class="search-field inv-picker-search">
          <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
          <input v-model="query" class="input" placeholder="搜索位置" aria-label="搜索位置" />
        </div>
      </div>
      <div v-if="recent.length && !query" class="inv-picker-recent">
        <span class="inv-faint">最近用过</span>
        <div class="inv-chips">
          <button v-for="id in recent" :key="id" type="button" class="chip inv-chip-btn" @click="choose(id)">{{ pathOf(id) }}</button>
        </div>
      </div>
      <div class="inv-picker-list" role="listbox" aria-label="位置">
        <p v-if="loading" class="inv-faint">正在加载位置…</p>
        <button
          v-for="row in rows"
          :key="row.id"
          type="button"
          role="option"
          class="inv-picker-row"
          :class="{ 'is-active': selected === row.id }"
          :aria-selected="selected === row.id"
          :style="{ paddingLeft: `${row.indent}px` }"
          @click="selected = row.id"
          @dblclick="confirm"
        >
          <Ico :d="row.id ? locationIcon(row.kind) : UI_ICONS.help" :size="15" />
          <span>{{ row.label }}</span>
          <span v-if="row.disabled" class="inv-faint">（不能移到这里）</span>
        </button>
      </div>
      <p class="inv-faint">{{ hint }}</p>
      <div class="inv-form-actions">
        <button type="button" class="button secondary" @click="emit('close')">取消</button>
        <button type="button" class="button" :disabled="!canConfirm" @click="confirm">{{ confirmText }}</button>
      </div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 位置选择器：移动物品 / 位置、添加物品时选位置。可切换空间（移到个人空间或其他家庭）。
import { computed, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { appStorage, inventory } from "../../../sdk";
import { locationIcon, UI_ICONS } from "../icons";
import { buildTree, flattenTree, pathText, searchTerms } from "../logic";
import { useInventoryStore } from "../store";
import type { InventoryLocation, InventorySnapshot } from "../types";
import Ico from "./Ico.vue";

const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    /** 允许切换到其他空间。 */
    allowSpace?: boolean;
    /** 不能选的位置（移动位置时：自己与子孙）。 */
    exclude?: string[];
    initial?: string | null;
    hint?: string;
  }>(),
  { allowSpace: false, exclude: () => [], initial: null, hint: "双击位置直接确定。" }
);
const emit = defineEmits<{ close: []; pick: [spaceId: string, locationId: string | null] }>();

const storage = appStorage("inventory");
const store = useInventoryStore();
const spaces = computed(() => store.state.spaces);
const spaceId = ref("");
const query = ref("");
const selected = ref<string | null>(null);
const loading = ref(false);
const otherLocations = ref<InventoryLocation[]>([]);

const locations = computed(() => (spaceId.value === store.state.currentId ? store.locations.value : otherLocations.value));
const byId = computed(() => new Map(locations.value.map(l => [l.id, l])));
const pathOf = (id: string) => pathText(byId.value, id);
const recent = computed(() => storage.get<string[]>(`recent:${spaceId.value}`, []).filter(id => byId.value.has(id)).slice(0, 5));

interface Row {
  id: string;
  label: string;
  kind: string;
  indent: number;
  disabled: boolean;
}

const rows = computed<Row[]>(() => {
  const excluded = new Set(props.exclude);
  const terms = searchTerms(query.value);
  const unplaced: Row = { id: "", label: "未放置", kind: "", indent: 8, disabled: false };
  if (terms.length) {
    const matches = locations.value
      .filter(location => terms.every(term => pathOf(location.id).toLowerCase().includes(term)))
      .map(location => ({ id: location.id, label: pathOf(location.id), kind: location.kind, indent: 8, disabled: excluded.has(location.id) }));
    return matches;
  }
  const all = new Set(locations.value.map(l => l.id));
  const tree = flattenTree(buildTree(locations.value), all);
  return [
    ...tree.map(node => ({
      id: node.location.id,
      label: node.location.name,
      kind: node.location.kind,
      indent: 8 + (node.depth - 1) * 18,
      disabled: excluded.has(node.location.id)
    })),
    unplaced
  ];
});

const canConfirm = computed(() => {
  if (selected.value === null) return false;
  const row = rows.value.find(r => r.id === (selected.value ?? ""));
  return !!row && !row.disabled && !loading.value;
});

const confirmText = computed(() => {
  if (selected.value === null) return "选择位置";
  const target = selected.value ? pathOf(selected.value) : "未放置";
  return spaceId.value !== store.state.currentId ? `移到「${spaces.value.find(s => s.id === spaceId.value)?.name}」· ${target}` : `移到 ${target}`;
});

const choose = (id: string) => {
  selected.value = id;
  confirm();
};

const confirm = () => {
  if (!canConfirm.value) return;
  const id = selected.value || null;
  if (id) {
    const list = [id, ...storage.get<string[]>(`recent:${spaceId.value}`, []).filter(value => value !== id)].slice(0, 8);
    storage.set(`recent:${spaceId.value}`, list);
  }
  emit("pick", spaceId.value, id);
};

watch(
  () => props.open,
  open => {
    if (!open) return;
    spaceId.value = store.state.currentId;
    query.value = "";
    selected.value = props.initial ?? null;
  }
);

watch(spaceId, async id => {
  if (!id || id === store.state.currentId) return;
  loading.value = true;
  otherLocations.value = [];
  selected.value = "";
  try {
    const snapshot = await inventory.request<InventorySnapshot>("GET", `spaces/${id}/snapshot`);
    if (spaceId.value === id) otherLocations.value = snapshot.locations;
  } catch {
    otherLocations.value = [];
  } finally {
    loading.value = false;
  }
});
</script>
