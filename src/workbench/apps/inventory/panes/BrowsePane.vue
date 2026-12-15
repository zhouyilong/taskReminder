<template>
  <div class="inv-pane">
    <!-- 标题：搜索结果 / 位置路径 / 全部 / 未放置 -->
    <div class="inv-pane-head">
      <template v-if="searching">
        <h1 class="inv-title">找到 {{ results.length }} 件</h1>
        <span class="inv-faint">匹配名称、分类、标签、备注、借出对象与位置名 · 多个词为“且” · #标签</span>
      </template>
      <template v-else-if="location">
        <nav class="inv-crumbs" aria-label="位置路径">
          <button type="button" class="inv-link" @click="browse(null)">{{ store.space.value?.name }}</button>
          <template v-for="node in chain.slice(0, -1)" :key="node.id">
            <Ico :d="UI_ICONS.chevronRight" :size="12" />
            <button type="button" class="inv-link" @click="browse(node.id)">{{ node.name }}</button>
          </template>
          <Ico :d="UI_ICONS.chevronRight" :size="12" />
        </nav>
        <h1 class="inv-title">{{ location.name }}</h1>
        <span class="chip">{{ LOCATION_KIND_LABELS[location.kind as LocationKind] }}</span>
        <span class="inv-faint">共 {{ derived.counts.value.total.get(location.id) ?? 0 }} 件 · {{ subLocations.length }} 个子位置</span>
        <span class="inv-spacer"></span>
        <div ref="menuRoot" class="inv-menu-anchor">
          <button type="button" class="button secondary inv-icon-btn" aria-label="位置操作" :disabled="readonly" @click="menuOpen = !menuOpen">
            <Ico :d="UI_ICONS.more" />
          </button>
          <div v-if="menuOpen" class="inv-menu inv-menu-right" role="menu">
            <button type="button" role="menuitem" class="inv-menu-item" @click="menuAct(() => openLocationEditor(null, location!.id))">
              <Ico :d="UI_ICONS.plus" />新建子位置
            </button>
            <button type="button" role="menuitem" class="inv-menu-item" @click="menuAct(() => openLocationEditor(location!))">
              <Ico :d="UI_ICONS.edit" />编辑 / 移动位置
            </button>
            <button type="button" role="menuitem" class="inv-menu-item is-danger" @click="menuAct(() => (deleting = true))">
              <Ico :d="UI_ICONS.trash" />删除位置
            </button>
          </div>
        </div>
      </template>
      <template v-else>
        <h1 class="inv-title">{{ ui.locationId === UNPLACED ? "未放置" : "全部物品" }}</h1>
        <span class="inv-faint">{{ visible.length }} 件</span>
        <span class="inv-spacer"></span>
        <button v-if="ui.locationId !== UNPLACED" type="button" class="button secondary inv-sm" @click="ui.categories = true">管理分类</button>
        <button v-if="ui.locationId !== UNPLACED" type="button" class="button secondary inv-sm" @click="exportCsv">
          <Ico :d="UI_ICONS.export" :size="14" />导出 CSV
        </button>
      </template>
    </div>

    <!-- 子位置 -->
    <div v-if="!searching && location" class="inv-sub-grid">
      <button v-for="sub in subLocations" :key="sub.id" type="button" class="inv-sub-card" :data-drop-location="sub.id" @click="browse(sub.id)">
        <span class="inv-tile" :class="sub.kind === 'container' ? 'tone-amber' : 'tone-slate'"><Ico :d="locationIcon(sub.kind)" /></span>
        <span class="inv-sub-text">
          <strong>{{ sub.name }}</strong>
          <span>{{ LOCATION_KIND_LABELS[sub.kind as LocationKind] }} · {{ derived.counts.value.total.get(sub.id) ?? 0 }} 件</span>
        </span>
      </button>
      <button v-if="!readonly" type="button" class="inv-sub-card is-add" @click="openLocationEditor(null, location.id)">
        <Ico :d="UI_ICONS.plus" />子位置
      </button>
    </div>

    <!-- 工具栏 / 批量栏 -->
    <div v-if="ui.selection.length" class="inv-batch" role="toolbar" aria-label="批量操作">
      <strong>已选 {{ ui.selection.length }} 件</strong>
      <button type="button" class="button secondary inv-sm" @click="openMover(ui.selection)"><Ico :d="UI_ICONS.move" :size="14" />移动到…</button>
      <select class="input inv-select" aria-label="改分类" @change="batchCategory">
        <option value="">改分类…</option>
        <option value="__none__">未分类</option>
        <option v-for="category in store.categories.value" :key="category.id" :value="category.id">{{ category.name }}</option>
      </select>
      <select class="input inv-select" aria-label="改状态" @change="batchStatus">
        <option value="">改状态…</option>
        <option v-for="status in STATUS_ORDER.filter(s => s !== 'lent')" :key="status" :value="status">{{ STATUS_LABELS[status] }}</option>
      </select>
      <select v-if="derived.isFamily.value" class="input inv-select" aria-label="改归属" @change="batchOwner">
        <option value="">改归属…</option>
        <option value="__public__">公共</option>
        <option v-for="member in store.members.value" :key="member.userId" :value="member.userId">{{ ownerName(member.userId) }}</option>
      </select>
      <button type="button" class="button secondary inv-sm is-danger" @click="batchDelete">删除</button>
      <span class="inv-spacer"></span>
      <button type="button" class="button secondary inv-sm" @click="ui.selection = []">取消选择</button>
    </div>
    <div v-else class="inv-toolbar">
      <template v-if="!searching">
        <strong class="inv-strong">{{ location ? "本位置物品" : "物品" }}</strong>
        <span class="inv-faint">{{ visible.length }}</span>
        <label v-if="location" class="wba-check"><input v-model="ui.filter.includeChildren" type="checkbox" />包含子位置</label>
      </template>
      <span class="inv-spacer"></span>
      <select v-model="ui.filter.categoryId" class="input inv-select" aria-label="按分类筛选">
        <option :value="null">全部分类</option>
        <option v-for="category in store.categories.value" :key="category.id" :value="category.id">{{ category.name }}</option>
      </select>
      <select v-if="derived.isFamily.value" v-model="ui.filter.owner" class="input inv-select" aria-label="按归属筛选">
        <option value="all">归属：全部</option>
        <option value="mine">只看我的</option>
        <option value="public">公共</option>
        <option v-for="member in otherMembers" :key="member.userId" :value="member.userId">{{ ownerName(member.userId) }}</option>
      </select>
      <label class="wba-check"><input v-model="ui.filter.showInactive" type="checkbox" />显示已用完 / 已处理</label>
      <select v-model="ui.sort" class="input inv-select" aria-label="排序" @change="persistUi">
        <option v-for="(label, key) in SORT_LABELS" :key="key" :value="key">{{ label }}</option>
      </select>
      <div class="segmented inv-view-toggle" role="radiogroup" aria-label="显示方式">
        <button type="button" role="radio" class="segmented-item" :class="{ active: ui.viewMode === 'grid' }" :aria-checked="ui.viewMode === 'grid'" aria-label="网格" @click="setMode('grid')">
          <Ico :d="UI_ICONS.grid" :size="14" />
        </button>
        <button type="button" role="radio" class="segmented-item" :class="{ active: ui.viewMode === 'list' }" :aria-checked="ui.viewMode === 'list'" aria-label="列表" @click="setMode('list')">
          <Ico :d="UI_ICONS.list" :size="14" />
        </button>
      </div>
    </div>

    <!-- 搜索结果：突出位置路径 -->
    <div v-if="searching" class="inv-results">
      <div v-for="item in results" :key="item.id" class="inv-result" :class="{ 'is-active': ui.detailId === item.id }">
        <button type="button" class="inv-result-main" @click="openDetail(item.id)">
          <ItemCover :item="item" class="inv-result-cover" :icon-size="22" />
          <span class="inv-result-text">
            <strong>
              {{ highlight(item.name, ui.query).before }}<mark>{{ highlight(item.name, ui.query).match }}</mark>{{ highlight(item.name, ui.query).after }}
            </strong>
            <span class="inv-chips">
              <span v-if="derived.isFamily.value" class="chip">{{ ownerName(item.ownerUserId) }}</span>
              <span class="chip">{{ categoryName(item.categoryId) }}</span>
              <span v-if="statusChip(item)" class="chip" :class="statusChip(item)!.cls">{{ statusChip(item)!.text }}</span>
            </span>
          </span>
        </button>
        <button type="button" class="inv-result-path" :title="`打开 ${locationPath(item.locationId)}`" @click="item.locationId ? browse(item.locationId) : browse(UNPLACED)">
          <Ico :d="UI_ICONS.pin" />
          <span>{{ locationPath(item.locationId) }}</span>
        </button>
        <span class="inv-faint inv-result-when">{{ ownerOf(item.updatedBy) }} · {{ item.updatedAt.slice(5, 10).replace("-", "/") }}</span>
        <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="openMover([item.id])">移动到…</button>
      </div>
      <div v-if="!results.length" class="table-empty">
        <span class="table-empty-title">没有找到“{{ ui.query }}”</span>
        <span class="table-empty-hint">换个关键词，或用 #标签 搜索</span>
      </div>
      <div v-if="hiddenInactive" class="inv-hint-row">
        另有 {{ hiddenInactive }} 件已用完 / 已处理的物品未显示
        <button type="button" class="inv-link" @click="ui.filter.showInactive = true">显示</button>
      </div>
    </div>

    <!-- 网格 -->
    <div v-else-if="ui.viewMode === 'grid'" class="inv-grid">
      <div
        v-for="item in visible"
        :key="item.id"
        class="inv-card"
        :class="{ 'is-active': ui.detailId === item.id, 'is-selected': selected.has(item.id) }"
        @pointerdown="startDrag($event, item)"
      >
        <button type="button" class="inv-card-main" :aria-label="`查看 ${item.name}`" @click="clickItem(item.id)" @contextmenu.prevent="toggleSelect(item.id)">
          <ItemCover :item="item">
            <span v-if="item.photos.length > 1" class="inv-cover-badge">{{ item.photos.length }} 张</span>
          </ItemCover>
          <span class="inv-card-name">
            <strong>{{ item.name }}</strong>
            <span>{{ quantityText(item) }}</span>
          </span>
          <span class="inv-chips">
            <span v-if="derived.isFamily.value" class="chip">{{ ownerName(item.ownerUserId) }}</span>
            <span v-if="statusChip(item)" class="chip" :class="statusChip(item)!.cls">{{ statusChip(item)!.text }}</span>
          </span>
        </button>
        <button
          v-if="item.photos.length"
          type="button"
          class="inv-card-zoom"
          title="查看大图"
          :aria-label="`查看 ${item.name} 的照片`"
          @pointerdown.stop
          @click="openPhotos(item.name, item.photos)"
        >
          <Ico :d="UI_ICONS.zoom" :size="14" />
        </button>
        <label class="inv-card-check" :title="selected.has(item.id) ? '取消选择' : '选择'">
          <input type="checkbox" :checked="selected.has(item.id)" :aria-label="`选择 ${item.name}`" @change="toggleSelect(item.id)" />
        </label>
      </div>
      <button v-if="!readonly && ui.locationId !== UNPLACED" type="button" class="inv-card is-add" @click="openEditor(null, location?.id ?? null)">
        <Ico :d="UI_ICONS.plus" :size="22" />
        <span>在这里添加物品</span>
      </button>
    </div>

    <!-- 列表 -->
    <div v-else class="table-card inv-table-wrap">
      <table class="inv-table">
        <thead>
          <tr>
            <th class="inv-col-check">
              <input type="checkbox" :checked="allSelected" aria-label="全选" @change="toggleAll" />
            </th>
            <th>名称</th>
            <th>数量</th>
            <th>位置</th>
            <th>分类</th>
            <th v-if="derived.isFamily.value">归属</th>
            <th>状态</th>
            <th>更新</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="item in visible"
            :key="item.id"
            class="table-row"
            :class="{ 'is-active': ui.detailId === item.id }"
            @pointerdown="startDrag($event, item)"
            @click="clickItem(item.id)"
          >
            <td class="inv-col-check" @click.stop>
              <input type="checkbox" :checked="selected.has(item.id)" :aria-label="`选择 ${item.name}`" @change="toggleSelect(item.id)" />
            </td>
            <td class="cell-title">{{ item.name }}</td>
            <td>{{ quantityText(item) }}</td>
            <td class="cell-muted">{{ locationPath(item.locationId) }}</td>
            <td class="cell-muted">{{ categoryName(item.categoryId) }}</td>
            <td v-if="derived.isFamily.value" class="cell-muted">{{ ownerName(item.ownerUserId) }}</td>
            <td><span v-if="statusChip(item)" class="chip" :class="statusChip(item)!.cls">{{ statusChip(item)!.text }}</span></td>
            <td class="cell-time">{{ item.updatedAt.slice(5, 10).replace("-", "/") }}</td>
          </tr>
          <tr v-if="!visible.length" class="table-empty-row">
            <td :colspan="derived.isFamily.value ? 8 : 7"><div class="table-empty">这里还没有物品</div></td>
          </tr>
        </tbody>
      </table>
    </div>

    <div v-if="!searching && !visible.length && ui.viewMode === 'grid'" class="inv-empty-hint inv-faint">
      {{ location ? "这个位置还没有物品。" : ui.locationId === UNPLACED ? "没有未放置的物品。" : "还没有物品，点右上角“添加物品”开始记录。" }}
    </div>

    <!-- 删除位置 -->
    <Modal :open="deleting" title="删除位置" hide-footer @close="deleting = false">
      <div v-if="location" class="inv-form">
        <p>
          删除 <strong>{{ location.name }}</strong>？里面有 {{ subLocations.length }} 个子位置、{{ derived.counts.value.total.get(location.id) ?? 0 }} 件物品。
        </p>
        <label class="wba-check"><input v-model="deleteMode" type="radio" value="lift" />把里面的东西移到上一级（{{ locationPath(location.parentId) }}）</label>
        <label class="wba-check"><input v-model="deleteMode" type="radio" value="cascade" />连同里面的位置和物品一起删除（可在回收站恢复）</label>
        <div class="inv-form-actions">
          <button type="button" class="button secondary" @click="deleting = false">取消</button>
          <button type="button" class="button danger" @click="removeLocation">删除</button>
        </div>
      </div>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Modal from "../../../../components/Modal.vue";
import { inventory } from "../../../sdk";
import { beginItemDrag, drag } from "../drag";
import { locationIcon, UI_ICONS } from "../icons";
import {
  ancestry,
  filterItems,
  highlight,
  INACTIVE_STATUSES,
  LOCATION_KIND_LABELS,
  quantityText,
  searchItems,
  SORT_LABELS,
  sortItems,
  STATUS_LABELS,
  STATUS_ORDER,
  todayString,
  toCsv,
  UNPLACED
} from "../logic";
import { useInventoryStore } from "../store";
import type { InventoryItem, LocationKind } from "../types";
import {
  browse,
  categoryName,
  derived,
  locationPath,
  openDetail,
  openEditor,
  openLocationEditor,
  openMover,
  openPhotos,
  ownerName,
  persistUi,
  run,
  searchContext,
  toast,
  ui
} from "../view";
import Ico from "../components/Ico.vue";
import ItemCover from "../components/ItemCover.vue";

const store = useInventoryStore();
const readonly = store.readonly;
const menuOpen = ref(false);
const menuRoot = ref<HTMLElement | null>(null);
const deleting = ref(false);
const deleteMode = ref<"lift" | "cascade">("lift");

const searching = computed(() => !!ui.query.trim());
const location = computed(() =>
  ui.locationId && ui.locationId !== UNPLACED ? (derived.byId.value.get(ui.locationId) ?? null) : null
);
const chain = computed(() => ancestry(derived.byId.value, location.value?.id));
const subLocations = computed(() => (location.value ? (derived.children.value.get(location.value.id) ?? []) : []));
const otherMembers = computed(() => store.members.value.filter(m => m.userId !== derived.userId.value));

const visible = computed(() =>
  sortItems(filterItems(store.items.value, { ...ui.filter, locationId: ui.locationId }, searchContext()), ui.sort)
);
const allResults = computed(() => searchItems(store.items.value, ui.query, searchContext()));
const results = computed(() =>
  sortItems(
    allResults.value.filter(item => ui.filter.showInactive || !INACTIVE_STATUSES.includes(item.status)),
    ui.sort
  ).filter(item => filterItems([item], { ...ui.filter, locationId: null, showInactive: true }, searchContext()).length)
);
const hiddenInactive = computed(() =>
  ui.filter.showInactive ? 0 : allResults.value.filter(item => INACTIVE_STATUSES.includes(item.status)).length
);

const selected = computed(() => new Set(ui.selection));
const allSelected = computed(() => visible.value.length > 0 && visible.value.every(item => selected.value.has(item.id)));

const statusChip = (item: InventoryItem) => {
  const today = todayString();
  if (item.status === "lent") return { text: `借出 · ${item.lentTo ?? ""}`, cls: "is-violet" };
  if (item.expireDate && item.expireDate < today) return { text: "已过期", cls: "is-danger" };
  if (item.minQuantity !== null && item.quantity <= item.minQuantity) return { text: "库存不足", cls: "is-warning" };
  if (item.status === "in_use") return { text: "在用", cls: "is-success" };
  if (item.status === "used_up" || item.status === "disposed") return { text: STATUS_LABELS[item.status], cls: "" };
  return null;
};

const ownerOf = (id: string | null) => (id ? ownerName(id) : "");

const setMode = (mode: "grid" | "list") => {
  ui.viewMode = mode;
  persistUi();
};

const toggleSelect = (id: string) => {
  ui.selection = selected.value.has(id) ? ui.selection.filter(value => value !== id) : [...ui.selection, id];
};

const toggleAll = () => {
  ui.selection = allSelected.value ? [] : visible.value.map(item => item.id);
};

const clickItem = (id: string) => {
  if (drag.suppressClick) return;
  if (ui.selection.length) toggleSelect(id);
  else openDetail(id);
};

const startDrag = (event: PointerEvent, item: InventoryItem) => {
  if (readonly.value || (event.target as HTMLElement).closest("input")) return;
  const ids = selected.value.has(item.id) ? [...ui.selection] : [item.id];
  const label = ids.length > 1 ? `${ids.length} 件物品` : item.name;
  beginItemDrag(event, label, target => {
    const changed = ids.filter(id => (store.items.value.find(i => i.id === id)?.locationId ?? null) !== target);
    if (!changed.length) return;
    void run(
      () => store.batchItems({ ids: changed, locationId: target }),
      `已移到 ${locationPath(target)}`
    );
  });
};

const batchCategory = (event: Event) => {
  const select = event.target as HTMLSelectElement;
  const value = select.value;
  select.value = "";
  if (!value) return;
  void run(() => store.batchItems({ ids: ui.selection, categoryId: value === "__none__" ? null : value }), "已修改分类");
};

const batchStatus = (event: Event) => {
  const select = event.target as HTMLSelectElement;
  const value = select.value;
  select.value = "";
  if (value) void run(() => store.batchItems({ ids: ui.selection, status: value }), "已修改状态");
};

const batchOwner = (event: Event) => {
  const select = event.target as HTMLSelectElement;
  const value = select.value;
  select.value = "";
  if (!value) return;
  void run(() => store.batchItems({ ids: ui.selection, ownerUserId: value === "__public__" ? null : value }), "已修改归属");
};

const batchDelete = async () => {
  const ids = [...ui.selection];
  if (await run(() => store.deleteItems(ids))) {
    ui.selection = [];
    if (ids.includes(ui.detailId)) ui.detailId = "";
    toast(`已删除 ${ids.length} 件物品`, "ok", { label: "撤销", run: () => void run(() => store.restoreItems(ids)) });
  }
};

const removeLocation = async () => {
  const target = location.value;
  if (!target) return;
  const parent = target.parentId;
  if (await run(() => store.deleteLocation(target.id, deleteMode.value), "已删除位置")) {
    deleting.value = false;
    browse(parent);
  }
};

const menuAct = (action: () => void) => {
  menuOpen.value = false;
  action();
};

const exportCsv = async () => {
  const space = store.space.value;
  if (!space) return;
  const csv = toCsv(sortItems(store.items.value, "name"), {
    byId: derived.byId.value,
    categories: derived.categoriesById.value,
    ownerName: id => (space.kind === "family" ? ownerName(id) : "")
  });
  try {
    const path = await inventory.saveText(`${space.name}-物品清单-${todayString()}.csv`, csv);
    if (path) toast(`已导出 ${store.items.value.length} 件物品`);
  } catch (error) {
    toast(String(error), "error");
  }
};

const onDocument = (event: MouseEvent) => {
  if (menuOpen.value && menuRoot.value && !menuRoot.value.contains(event.target as Node)) menuOpen.value = false;
};
onMounted(() => document.addEventListener("mousedown", onDocument));
onBeforeUnmount(() => document.removeEventListener("mousedown", onDocument));
</script>
