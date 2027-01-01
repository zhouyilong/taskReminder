<template>
  <div class="inv-root">
    <!-- 本地模式 / 服务端不支持 / 加载失败 -->
    <div v-if="state.phase !== 'ready'" class="inv-gate">
      <span class="inv-tile is-hero tone-amber"><Ico :d="CATEGORY_ICON_PATHS.box" :size="30" /></span>
      <template v-if="state.phase === 'loading'">
        <h1 class="inv-title">正在加载…</h1>
      </template>
      <template v-else-if="state.phase === 'local'">
        <h1 class="inv-title">物品管理需要云端模式</h1>
        <p class="inv-faint">物品与家庭共享的数据保存在云端服务器上，登录云端账号后即可使用。本地模式下的待办数据不受影响。</p>
      </template>
      <template v-else-if="state.phase === 'unsupported'">
        <h1 class="inv-title">当前服务端版本不支持物品管理</h1>
        <p class="inv-faint">请联系管理员把云端服务升级到 3.2.9 或更新的版本。</p>
      </template>
      <template v-else>
        <h1 class="inv-title">加载失败</h1>
        <p class="inv-faint">{{ state.error }}</p>
        <button type="button" class="button" @click="store.init()">重试</button>
      </template>
    </div>

    <div v-else class="inv-layout" :class="{ 'has-detail': !!ui.detailId }">
      <!-- 左栏 -->
      <aside class="inv-rail">
        <SpaceSwitcher />
        <nav class="inv-nav" aria-label="物品管理">
          <button type="button" class="inv-nav-item" :class="{ 'is-active': ui.view === 'overview' }" @click="goto('overview')">
            <Ico :d="UI_ICONS.home" />概览
          </button>
          <button
            type="button"
            class="inv-nav-item"
            :class="{ 'is-active': ui.view === 'browse' && ui.locationId === null && !ui.query }"
            @click="browse(null)"
          >
            <Ico :d="UI_ICONS.grid" />全部物品<span class="inv-count">{{ store.items.value.length }}</span>
          </button>
          <button
            v-if="derived.purchaseEnabled.value"
            type="button"
            class="inv-nav-item"
            :class="{ 'is-active': ui.view === 'purchases' && !ui.query }"
            @click="goto('purchases')"
          >
            <Ico :d="UI_ICONS.cart" />采购<span v-if="derived.pendingPurchases.value.length" class="inv-count">{{ derived.pendingPurchases.value.length }}</span>
          </button>
          <button type="button" class="inv-nav-item" :class="{ 'is-active': ui.view === 'reminders' }" @click="goto('reminders')">
            <Ico :d="UI_ICONS.bell" />提醒<span v-if="derived.reminderCount.value" class="inv-badge">{{ derived.reminderCount.value }}</span>
          </button>
          <button type="button" class="inv-nav-item" :class="{ 'is-active': ui.view === 'activity' }" @click="goto('activity')">
            <Ico :d="UI_ICONS.activity" />动态
          </button>
        </nav>
        <div class="inv-rail-head">
          <span class="inv-faint">位置</span>
          <button type="button" class="button ghost inv-icon-btn is-tiny" aria-label="新建位置" :disabled="readonly" @click="openLocationEditor(null, null)">
            <Ico :d="UI_ICONS.plus" :size="14" />
          </button>
        </div>
        <LocationTree class="inv-rail-tree" />
        <div class="inv-rail-foot">
          <button type="button" class="inv-nav-item" :class="{ 'is-active': ui.view === 'trash' }" @click="goto('trash')">
            <Ico :d="UI_ICONS.trash" />回收站
          </button>
          <button type="button" class="inv-nav-item" :class="{ 'is-active': ui.view === 'family' }" @click="goto('family')">
            <Ico :d="UI_ICONS.users" />家庭与成员
          </button>
        </div>
      </aside>

      <!-- 主区 -->
      <main class="inv-main">
        <div class="inv-topbar">
          <div class="search-field inv-search">
            <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
            <input
              v-model="ui.query"
              data-shortcut="search"
              class="input"
              :placeholder="shortcutText('找东西：名称、位置、#标签…（Ctrl+F）')"
              aria-label="找东西"
              @focus="ui.view = 'browse'"
              @keydown.esc.stop="ui.query = ''"
            />
          </div>
          <button type="button" class="button secondary" :disabled="readonly" @click="openLocationEditor(null, currentLocation)">
            <Ico :d="UI_ICONS.plus" :size="14" />新建位置
          </button>
          <button type="button" class="button" :disabled="readonly" @click="openEditor(null, currentLocation)">
            <Ico :d="UI_ICONS.plus" :size="14" />添加物品
          </button>
        </div>
        <div v-if="readonly" class="inv-offline" role="status">
          <Ico :d="UI_ICONS.offline" />
          <span>离线，只能查看{{ syncedText }}的数据，连上后自动刷新。</span>
          <button type="button" class="button secondary inv-sm" @click="reconnect">立即重试</button>
        </div>
        <p v-else-if="state.error" class="wba-status is-error">{{ state.error }}</p>
        <div class="inv-main-scroll">
          <OverviewPane v-if="ui.view === 'overview' && !ui.query" />
          <PurchasePane v-else-if="ui.view === 'purchases' && !ui.query" />
          <RemindersPane v-else-if="ui.view === 'reminders' && !ui.query" />
          <ActivityPane v-else-if="ui.view === 'activity' && !ui.query" />
          <TrashPane v-else-if="ui.view === 'trash' && !ui.query" />
          <FamilyPane v-else-if="ui.view === 'family' && !ui.query" />
          <BrowsePane v-else />
        </div>
      </main>

      <ItemDetail />
    </div>

    <ItemEditModal />
    <LocationEditModal />
    <PurchaseEditModal />
    <ReceiveModal />
    <SendFamilyModal />
    <CreateFamilyModal />
    <CategoryManager />
    <PhotoViewer />
    <LocationPicker
      :open="ui.mover.open"
      :title="`移动 ${ui.mover.ids.length} 件物品到…`"
      allow-space
      hint="也可以直接把物品拖到左侧位置树上；切换空间可移到个人空间或其他家庭（照片随行）。"
      @close="ui.mover.open = false"
      @pick="onMove"
    />

    <div v-if="drag.active" class="inv-drag-ghost" :style="{ left: `${drag.x + 12}px`, top: `${drag.y + 12}px` }">
      <Ico :d="UI_ICONS.move" :size="14" />{{ drag.label }}
    </div>
    <div v-if="ui.toast" class="inv-toast" :class="`is-${ui.toast.tone}`" role="status">
      <span>{{ ui.toast.text }}</span>
      <button v-if="ui.toast.action" type="button" class="inv-link" @click="ui.toast.action!(); ui.toast = null">{{ ui.toast.actionLabel }}</button>
    </div>
  </div>
</template>

<script setup lang="ts">
// 物品管理（v3.2.9，v3.2.24 由“物品收纳”改名并加入采购）：东西放在哪、采购与库存，家人一起管理。
// 只在云端模式可用，数据只存服务端。
import { computed, onBeforeUnmount, onMounted } from "vue";
import { useOpenTarget } from "../../sdk";
import "./inventory.css";
import { drag } from "./drag";
import { CATEGORY_ICON_PATHS, UI_ICONS } from "./icons";
import { UNPLACED } from "./logic";
import { useInventoryStore } from "./store";
import { browse, derived, goto, locationPath, openDetail, openEditor, openLocationEditor, run, ui } from "./view";
import ActivityPane from "./panes/ActivityPane.vue";
import BrowsePane from "./panes/BrowsePane.vue";
import FamilyPane from "./panes/FamilyPane.vue";
import OverviewPane from "./panes/OverviewPane.vue";
import PurchasePane from "./panes/PurchasePane.vue";
import RemindersPane from "./panes/RemindersPane.vue";
import TrashPane from "./panes/TrashPane.vue";
import CategoryManager from "./components/CategoryManager.vue";
import CreateFamilyModal from "./components/CreateFamilyModal.vue";
import Ico from "./components/Ico.vue";
import ItemDetail from "./components/ItemDetail.vue";
import ItemEditModal from "./components/ItemEditModal.vue";
import PhotoViewer from "./components/PhotoViewer.vue";
import LocationEditModal from "./components/LocationEditModal.vue";
import LocationPicker from "./components/LocationPicker.vue";
import LocationTree from "./components/LocationTree.vue";
import PurchaseEditModal from "./components/PurchaseEditModal.vue";
import ReceiveModal from "./components/ReceiveModal.vue";
import SendFamilyModal from "./components/SendFamilyModal.vue";
import SpaceSwitcher from "./components/SpaceSwitcher.vue";
import { shortcutText } from "../../../platform";

const store = useInventoryStore();
const { state, readonly } = store;

/** 新建时默认放在当前浏览的位置。 */
const currentLocation = computed(() =>
  ui.view === "browse" && ui.locationId && ui.locationId !== UNPLACED ? ui.locationId : null
);

const syncedText = computed(() => {
  if (!state.syncedAt) return "上次同步";
  const date = new Date(state.syncedAt);
  const pad = (n: number) => String(n).padStart(2, "0");
  return ` ${date.getMonth() + 1}/${date.getDate()} ${pad(date.getHours())}:${pad(date.getMinutes())} 同步`;
});

const onMove = async (spaceId: string, locationId: string | null) => {
  const ids = [...ui.mover.ids];
  ui.mover.open = false;
  if (spaceId === state.currentId) {
    await run(() => store.batchItems({ ids, locationId }), `已移到 ${locationPath(locationId)}`);
  } else {
    const target = state.spaces.find(space => space.id === spaceId)?.name ?? "其他空间";
    if (await run(() => store.transferItems(ids, spaceId, locationId), `已移到「${target}」`)) {
      if (ids.includes(ui.detailId)) ui.detailId = "";
    }
  }
  ui.selection = [];
};

const reconnect = () => void store.init();

// 从“今天”页打开（v3.2.26）：切到那个空间与页面；空间或物品已不存在时停在现在的页面。
useOpenTarget(
  "inventory",
  () => state.phase === "ready",
  async target => {
    // 刚加入的家庭可能还不在列表里。
    if (!state.spaces.some(space => space.id === target.spaceId)) await store.loadSpaces();
    if (!state.spaces.some(space => space.id === target.spaceId)) return;
    goto(target.view);
    if (target.view === "purchases") ui.purchaseTab = "pending";
    if (state.currentId !== target.spaceId || !store.space.value) await store.openSpace(target.spaceId);
    if (state.currentId === target.spaceId && target.itemId && derived.itemsById.value.has(target.itemId)) openDetail(target.itemId);
  }
);

const onOnline = () => {
  if (state.phase === "ready" && !state.online) void store.init();
};

onMounted(() => {
  void store.init();
  window.addEventListener("online", onOnline);
  window.addEventListener("focus", onOnline);
});

onBeforeUnmount(() => {
  store.dispose();
  window.removeEventListener("online", onOnline);
  window.removeEventListener("focus", onOnline);
});
</script>
