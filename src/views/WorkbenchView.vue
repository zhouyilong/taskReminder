<template>
  <div class="tab-panel workbench" @keydown.alt.left.prevent="goHome">
    <!-- 应用栏：打开过子应用后出现，在工作台页面内切换（v3.2.8）。 -->
    <div v-if="openTabs.length" class="wb-appbar" role="tablist" aria-label="已打开的应用">
      <button type="button" class="wb-home-btn" :class="{ 'is-active': !activeApp }" title="回到工作台首页（Alt+←）" @click="goHome">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M15 18l-6-6 6-6" /></svg>
        工作台
      </button>
      <span class="wb-appbar-sep" aria-hidden="true"></span>
      <div class="wb-tabs">
        <div
          v-for="key in openTabs"
          :key="key"
          class="wb-tab"
          :class="{ 'is-active': key === activeApp, 'is-removed': !appMap.has(key) }"
          role="tab"
          :aria-selected="key === activeApp"
        >
          <button type="button" class="wb-tab-main" :title="appMap.get(key)?.name ?? '该应用已下架'" @click="activate(key)">
            <AppIcon :icon="tabInfo(key).icon" :color="tabInfo(key).color" :size="20" />
            <span class="wb-tab-name">{{ tabInfo(key).name }}</span>
          </button>
          <button type="button" class="wb-tab-close" :aria-label="`关闭 ${tabInfo(key).name}`" @click="closeApp(key)">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 7l10 10M17 7L7 17" /></svg>
          </button>
        </div>
      </div>
      <button v-if="activeApp && appMap.has(activeApp)" type="button" class="button secondary wb-star-btn"
        @click="openStandalone(activeApp)">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="POPOUT" /></svg>
        独立窗口
      </button>
      <button
        v-if="activeApp && appMap.has(activeApp)"
        type="button"
        class="button secondary wb-star-btn"
        :class="{ 'is-on': isFavorite(activeApp) }"
        :title="isFavorite(activeApp) ? '移出常用' : '加入常用'"
        @click="toggleFavoriteApp(activeApp)"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="STAR" /></svg>
        常用
      </button>
    </div>

    <!-- 首页 -->
    <div v-show="!activeApp" class="wb-home">
      <div class="section-heading">
        <div class="section-title">工作台</div>
        <span class="section-meta">{{ apps.length }} 个应用</span>
        <span class="wb-spacer"></span>
        <div class="search-field wb-search">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <circle cx="11" cy="11" r="6.5" />
            <path d="M16 16l4 4" />
          </svg>
          <input v-model="query" data-shortcut="search" class="input" :placeholder="shortcutText('搜索应用（Ctrl+F）')" aria-label="搜索应用" />
        </div>
        <button type="button" class="button secondary" @click="favoritesOpen = true">管理常用</button>
        <button type="button" class="button secondary wb-settings-btn" aria-label="工作台设置" title="工作台设置：标签数量与各应用的打开方式" @click="settingsOpen = true">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="GEAR" /><circle cx="12" cy="12" r="3" /></svg>
          设置
        </button>
      </div>

      <p v-if="loadError" class="wb-notice" :class="{ 'is-error': !catalog }">
        {{ loadError }}
        <button type="button" class="wb-link" @click="load(true)">重试</button>
      </p>
      <p v-else-if="source === 'builtin' && cloudMode" class="wb-notice">当前服务端不支持应用管理，显示全部内置应用。</p>
      <p v-if="prefsError" class="wb-notice">{{ prefsError }}</p>

      <template v-if="!searching">
        <section class="wb-section">
          <div class="wb-section-head">
            <span class="wb-section-title">常用</span>
            <span class="wb-hint">{{ prefsSupported ? "跟账号同步，换设备也在" : "保存在本机" }}</span>
          </div>
          <div class="wb-fav-grid">
            <button v-for="app in favoriteApps" :key="app.key" type="button" class="wb-fav-tile" :title="app.description" @click="openApp(app.key)">
              <span class="wb-icon-wrap">
                <AppIcon :icon="app.icon" :color="app.color" :size="52" />
                <span v-if="badgeText(app.key)" class="wb-badge" :aria-label="`${badgeText(app.key)} 项需关注`">{{ badgeText(app.key) }}</span>
              </span>
              <span class="wb-fav-tile-name">{{ app.name }}</span>
            </button>
            <button type="button" class="wb-fav-tile is-add" @click="favoritesOpen = true">
              <span class="wb-add-icon" aria-hidden="true">
                <svg viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" /></svg>
              </span>
              <span class="wb-fav-tile-name">添加</span>
            </button>
          </div>
        </section>

        <section v-if="recentApps.length" class="wb-section">
          <div class="wb-section-head">
            <span class="wb-section-title">最近使用</span>
            <span class="wb-hint">只在本机</span>
          </div>
          <div class="wb-recent">
            <button v-for="app in recentApps" :key="app.key" type="button" class="wb-recent-chip" @click="openApp(app.key)">
              <AppIcon :icon="app.icon" :color="app.color" :size="22" />
              {{ app.name }}
            </button>
          </div>
        </section>
      </template>

      <section class="wb-section">
        <div class="wb-section-head">
          <span class="wb-section-title">{{ searching ? `搜索结果（${shownApps.length}）` : "全部应用" }}</span>
          <div v-if="!searching" class="segmented wb-cats" role="tablist" aria-label="应用分类">
            <button
              v-for="tab in tabs"
              :key="tab.key"
              type="button"
              role="tab"
              class="segmented-item"
              :class="{ active: category === tab.key }"
              :aria-selected="category === tab.key"
              @click="category = tab.key"
            >
              {{ tab.name }} <span class="wb-cat-count">{{ tab.count }}</span>
            </button>
          </div>
        </div>
        <div class="wb-grid">
          <div v-for="app in shownApps" :key="app.key" class="wb-card">
            <button type="button" class="wb-card-main" @click="openApp(app.key)">
              <span class="wb-icon-wrap">
                <AppIcon :icon="app.icon" :color="app.color" :size="44" />
                <span v-if="badgeText(app.key)" class="wb-badge" :aria-label="`${badgeText(app.key)} 项需关注`">{{ badgeText(app.key) }}</span>
              </span>
              <span class="wb-card-text">
                <span class="wb-card-name">{{ app.name }}</span>
                <span class="wb-card-desc">{{ app.description }}</span>
                <span class="wb-card-cat">{{ categoryName(app.category) }}</span>
              </span>
            </button>
            <button v-if="openModeOf(app.key) === 'window'" type="button" class="wb-card-star wb-popout" title="在主窗口内打开"
              :aria-label="`在主窗口内打开 ${app.name}`" @click="openInTab(app.key)">
              <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="INLINE" /></svg>
            </button>
            <button v-else type="button" class="wb-card-star wb-popout" title="在独立窗口打开"
              :aria-label="`在独立窗口打开 ${app.name}`" @click="openStandalone(app.key)">
              <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="POPOUT" /></svg>
            </button>
            <button
              type="button"
              class="wb-card-star"
              :class="{ 'is-on': isFavorite(app.key) }"
              :aria-label="isFavorite(app.key) ? `把 ${app.name} 移出常用` : `把 ${app.name} 加入常用`"
              :title="isFavorite(app.key) ? '移出常用' : '加入常用'"
              @click="toggleFavoriteApp(app.key)"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="STAR" /></svg>
            </button>
          </div>
        </div>
        <div v-if="!shownApps.length && !loading" class="table-empty">
          <span class="table-empty-title">{{ searching ? "没有匹配的应用" : "暂无可用的应用" }}</span>
          <span v-if="searching" class="table-empty-hint">换个关键词试试</span>
        </div>
      </section>
    </div>

    <!-- 已打开的子应用：同时挂载、只显示当前的，切换时保留各自的状态。 -->
    <div v-for="key in openTabs" v-show="key === activeApp" :key="key" class="wb-app-host">
      <div v-if="!appMap.has(key)" class="table-empty wb-removed">
        <span class="table-empty-title">该应用已下架</span>
        <span class="table-empty-hint">管理员已在后台下架此应用，关闭后不再显示。</span>
        <button type="button" class="button secondary" @click="closeApp(key)">关闭</button>
      </div>
      <component :is="componentFor(key)" v-else />
    </div>

    <FavoritesManager :open="favoritesOpen" @close="favoritesOpen = false" />
    <WorkbenchSettings :open="settingsOpen" @close="settingsOpen = false" />
  </div>
</template>

<script setup lang="ts">
// 工作台（v3.2.8）：子应用首页（常用、最近使用、分类与搜索）与应用栏，全部在本页内切换。
import { computed, defineAsyncComponent, onActivated, onMounted, ref, type Component } from "vue";
import AppIcon from "../components/workbench/AppIcon.vue";
import FavoritesManager from "../components/workbench/FavoritesManager.vue";
import WorkbenchSettings from "../components/workbench/WorkbenchSettings.vue";
import { useCloud } from "../composables/useCloud";
import { useWorkbench } from "../composables/useWorkbench";
import { WORKBENCH_APP_LOADERS } from "../workbench/registry";
import { shortcutText } from "../platform";
import "../workbench/apps/apps.css";

defineOptions({ name: "WorkbenchView" });

const POPOUT = "M14 4h6v6M20 4l-9 9M10 5H5v14h14v-5";
const INLINE = "M4 5h16v14H4zM4 9h16M9 9v10";
const GEAR =
  "M19.4 15a1.7 1.7 0 0 0 .3 1.8l.1.1a2 2 0 1 1-2.8 2.8l-.1-.1a1.7 1.7 0 0 0-1.8-.3 1.7 1.7 0 0 0-1 1.5V21a2 2 0 1 1-4 0v-.1a1.7 1.7 0 0 0-1.1-1.5 1.7 1.7 0 0 0-1.8.3l-.1.1a2 2 0 1 1-2.8-2.8l.1-.1a1.7 1.7 0 0 0 .3-1.8 1.7 1.7 0 0 0-1.5-1H3a2 2 0 1 1 0-4h.1a1.7 1.7 0 0 0 1.5-1.1 1.7 1.7 0 0 0-.3-1.8l-.1-.1a2 2 0 1 1 2.8-2.8l.1.1a1.7 1.7 0 0 0 1.8.3H9a1.7 1.7 0 0 0 1-1.5V3a2 2 0 1 1 4 0v.1a1.7 1.7 0 0 0 1 1.5 1.7 1.7 0 0 0 1.8-.3l.1-.1a2 2 0 1 1 2.8 2.8l-.1.1a1.7 1.7 0 0 0-.3 1.8V9a1.7 1.7 0 0 0 1.5 1H21a2 2 0 1 1 0 4h-.1a1.7 1.7 0 0 0-1.5 1z";
const STAR = "M12 3l2.8 5.7 6.2.9-4.5 4.4 1.1 6.2L12 17.3l-5.6 2.9 1.1-6.2L3 9.6l6.2-.9z";

const {
  catalog,
  source,
  prefsSupported,
  apps,
  appMap,
  tabs,
  category,
  query,
  searching,
  shownApps,
  favoriteApps,
  recentApps,
  openTabs,
  activeApp,
  loading,
  loadError,
  prefsError,
  categoryName,
  load,
  installListener,
  isFavorite,
  toggleFavoriteApp,
  openApp,
  openInTab,
  openModeOf,
  openStandalone,
  closeApp,
  goHome,
  badgeText,
} = useWorkbench();
const { isCloudMode } = useCloud();
const cloudMode = computed(() => isCloudMode.value);
const favoritesOpen = ref(false);
const settingsOpen = ref(false);

const components = new Map<string, Component>();
const componentFor = (key: string) => {
  let component = components.get(key);
  if (!component) {
    component = defineAsyncComponent(WORKBENCH_APP_LOADERS[key]);
    components.set(key, component);
  }
  return component;
};

const tabInfo = (key: string) => {
  const app = appMap.value.get(key);
  return app ? { name: app.name, icon: app.icon, color: app.color } : { name: "已下架", icon: "star", color: "slate" };
};

const activate = (key: string) => {
  activeApp.value = key;
};

onMounted(() => {
  void installListener();
  void load();
});

// 从其他页签切回来时补一次加载（例如期间切换了账号）。
onActivated(() => {
  void load();
});
</script>

<style scoped>
.workbench {
  display: flex;
  flex-direction: column;
  gap: 16px;
  overflow-y: auto;
}

.wb-home > .section-heading {
  margin-bottom: 0;
}

.wb-hint {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.wb-spacer {
  flex: 1;
}

/* 与“管理常用”按钮同高、同一水平线（v3.2.14：去掉 .search-field 默认的下边距）。 */
.wb-search {
  width: min(300px, 40vw);
  margin-bottom: 0;
}

.wb-search .input {
  height: 34px;
}

.wb-home {
  display: flex;
  flex-direction: column;
  gap: 22px;
}

.wb-notice {
  display: flex;
  align-items: center;
  gap: 10px;
  margin: 0;
  padding: 9px 12px;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: var(--warning-soft);
  color: var(--warning-text);
  font-size: var(--font-meta);
}

.wb-notice.is-error {
  border-color: transparent;
  background: var(--danger-soft);
  color: var(--danger-text);
}

.wb-link {
  padding: 0;
  border: none;
  background: none;
  color: inherit;
  font: inherit;
  text-decoration: underline;
  cursor: pointer;
}

.wb-section {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.wb-section-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.wb-section-title {
  color: var(--text-title);
  font-size: var(--font-lead);
  font-weight: var(--weight-bold);
}

.wb-cats {
  flex-wrap: wrap;
}

.wb-cat-count {
  margin-left: 2px;
  opacity: 0.7;
}

.wb-fav-grid {
  display: flex;
  flex-wrap: wrap;
  gap: 12px;
}

.wb-fav-tile {
  display: flex;
  width: 100px;
  flex-direction: column;
  align-items: center;
  gap: 9px;
  padding: 14px 6px 12px;
  border: 1px solid var(--card-border);
  border-radius: var(--radius);
  background: var(--bg-surface);
  box-shadow: var(--shadow-soft);
  color: var(--text-title);
  font: inherit;
  cursor: pointer;
  transition: transform 0.15s ease, box-shadow 0.15s ease;
}

.wb-fav-tile:hover {
  transform: translateY(-1px);
  box-shadow: var(--shadow-card-hover);
}

.wb-fav-tile.is-add {
  border-style: dashed;
  border-color: var(--border-strong);
  background: transparent;
  color: var(--text-muted);
  box-shadow: none;
}

.wb-fav-tile-name {
  max-width: 100%;
  overflow: hidden;
  font-size: var(--font-body);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.wb-add-icon {
  display: inline-flex;
  width: 52px;
  height: 52px;
  align-items: center;
  justify-content: center;
}

.wb-add-icon svg {
  width: 24px;
  height: 24px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
}

.wb-recent {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.wb-recent-chip {
  display: inline-flex;
  height: 36px;
  align-items: center;
  gap: 8px;
  padding: 0 14px 0 7px;
  border: 1px solid var(--card-border);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--text-base);
  font: inherit;
  font-size: var(--font-body);
  cursor: pointer;
}

.wb-recent-chip:hover {
  background: var(--bg-hover);
}

.wb-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(260px, 1fr));
  gap: 12px;
}

.wb-card {
  position: relative;
  border: 1px solid var(--card-border);
  border-radius: var(--radius);
  background: var(--bg-surface);
  box-shadow: var(--shadow-soft);
  transition: box-shadow 0.15s ease;
}

.wb-card:hover {
  box-shadow: var(--shadow-card-hover);
}

.wb-card-main {
  display: flex;
  width: 100%;
  align-items: flex-start;
  gap: 14px;
  padding: 16px 44px 16px 16px;
  border: none;
  border-radius: inherit;
  background: transparent;
  color: inherit;
  font: inherit;
  text-align: left;
  cursor: pointer;
}

.wb-card-text {
  display: flex;
  min-width: 0;
  flex-direction: column;
  gap: 4px;
}

.wb-card-name {
  color: var(--text-title);
  font-size: var(--font-lead);
  font-weight: var(--weight-semibold);
}

.wb-card-desc {
  color: var(--text-muted);
  font-size: var(--font-meta);
  line-height: 1.5;
}

.wb-card-cat {
  color: var(--text-faint);
  font-size: var(--font-caption);
}

.wb-card-star {
  position: absolute;
  top: 10px;
  right: 10px;
  display: inline-flex;
  width: 30px;
  height: 30px;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-faint);
  cursor: pointer;
}

.wb-card-star.wb-popout {
  top: 42px;
}

.wb-card-star:hover {
  background: var(--bg-hover);
}

.wb-card-star svg,
.wb-star-btn svg {
  width: 17px;
  height: 17px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linejoin: round;
}

.wb-settings-btn {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.wb-settings-btn svg {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.wb-card-star.is-on,
.wb-star-btn.is-on {
  color: var(--warning);
}

.wb-card-star.is-on svg,
.wb-star-btn.is-on svg {
  fill: currentColor;
}

.wb-appbar {
  display: flex;
  min-height: 46px;
  align-items: center;
  gap: 6px;
  padding: 6px 8px;
  border: 1px solid var(--card-border);
  border-radius: var(--radius);
  background: var(--bg-surface);
}

.wb-home-btn {
  display: inline-flex;
  height: 32px;
  flex: none;
  align-items: center;
  gap: 4px;
  padding: 0 12px 0 6px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-elevated);
  color: var(--text-base);
  font: inherit;
  font-size: var(--font-body);
  cursor: pointer;
}

.wb-home-btn.is-active {
  border-color: transparent;
  background: var(--primary-soft);
  color: var(--primary-text);
}

.wb-home-btn svg,
.wb-tab-close svg {
  width: 16px;
  height: 16px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.wb-appbar-sep {
  width: 1px;
  height: 22px;
  margin: 0 4px;
  background: var(--border-strong);
}

.wb-tabs {
  display: flex;
  min-width: 0;
  flex: 1;
  gap: 4px;
  overflow-x: auto;
}

.wb-tab {
  display: inline-flex;
  flex: none;
  align-items: center;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  color: var(--text-muted);
}

.wb-tab.is-active {
  border-color: var(--border-strong);
  background: var(--bg-elevated);
  color: var(--text-title);
}

.wb-tab.is-removed {
  opacity: 0.55;
}

.wb-tab-main {
  display: inline-flex;
  height: 32px;
  align-items: center;
  gap: 8px;
  padding: 0 4px 0 8px;
  border: none;
  background: transparent;
  color: inherit;
  font: inherit;
  font-size: var(--font-body);
  cursor: pointer;
}

.wb-tab-close {
  display: inline-flex;
  width: 24px;
  height: 24px;
  align-items: center;
  justify-content: center;
  margin-right: 4px;
  padding: 0;
  border: none;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-faint);
  cursor: pointer;
}

.wb-tab-close:hover {
  background: var(--bg-hover);
  color: var(--text-base);
}

.wb-tab-close svg {
  width: 13px;
  height: 13px;
}

.wb-star-btn {
  flex: none;
}

.wb-icon-wrap {
  position: relative;
  display: inline-flex;
  flex: none;
}

.wb-badge {
  position: absolute;
  top: -6px;
  right: -8px;
  min-width: 18px;
  height: 18px;
  padding: 0 5px;
  border: 2px solid var(--bg-surface);
  border-radius: var(--radius-sm);
  background: var(--danger);
  color: var(--urgent-on);
  font-size: var(--font-caption);
  font-weight: var(--weight-bold);
  line-height: 14px;
  text-align: center;
}

.wb-app-host {
  display: flex;
  min-height: 0;
  flex: 1 0 auto;
  flex-direction: column;
}

.wb-removed {
  padding: 48px 16px;
}

@media (max-width: 980px) {
  .wb-tab-name {
    display: none;
  }

  .wb-search {
    width: 100%;
    order: 10;
  }
}
</style>
