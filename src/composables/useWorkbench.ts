// 工作台状态（v3.2.8，模块级单例）：目录、常用、最近使用与已打开的子应用标签。
//
// - 目录：后端在本地模式与旧服务端返回内置清单，云端模式从服务端取；取不到时用本机缓存。
// - 常用：云端模式且服务端支持时跟账号保存在服务端；离线时先存本机并标记待推送，下次加载时补推。
//   本地模式只存本机。从未设置过时用推荐应用。
// - 缓存、常用与最近使用按“账号”分开存（`local` 或 `cloud:<用户 ID>`），切换账号时互不串用。
import { computed, reactive, ref, shallowRef, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import { errorMessage } from "../format";
import { safeStorage } from "../safeStorage";
import type { WorkbenchCatalog } from "../types";
import {
  ALL_CATEGORY,
  appsInCategory,
  categoryTabs,
  nextActiveAfterClose,
  normalizeFavorites,
  normalizeMaxTabs,
  normalizeOpenModes,
  openAppTab,
  resolveOpenMode,
  touchTab,
  trimTabs,
  withOpenMode,
  type AppOpenMode,
  pushRecent,
  resolveFavorites,
  searchApps,
  toggleFavorite,
  visibleApps,
} from "../workbench/catalog";
import type { WorkbenchTarget } from "../workbench/attention";
import { REGISTERED_APP_KEYS } from "../workbench/registry";
import { requestTarget } from "../workbench/target";
import { useCloud } from "./useCloud";

type CatalogSource = "server" | "builtin" | "cache";

interface StoredFavorites {
  favorites: string[];
  /** 改过但还没推送到服务端。 */
  dirty?: boolean;
}

const catalog = shallowRef<WorkbenchCatalog | null>(null);
const source = ref<CatalogSource>("builtin");
const prefsSupported = ref(false);
const favorites = ref<string[]>([]);
/** 是否设置过常用（没有时用推荐应用，且不会写回本机）。 */
const favoritesSet = ref(false);
const recent = ref<string[]>([]);
const openTabs = ref<string[]>([]);
const activeApp = ref<string | null>(null);
const category = ref(ALL_CATEGORY);
const query = ref("");
const loading = ref(false);
const loadError = ref("");
const prefsError = ref("");
const clientVersion = ref("");
let loadedScope: string | null = null;
let listenerInstalled = false;
let loadSeq = 0;

const { cloudStatus } = useCloud();

const scope = computed(() => {
  const status = cloudStatus.value;
  return status?.mode === "cloud" && status.userId ? `cloud:${status.userId}` : "local";
});

const storageKey = (name: string) => `workbench.${name}.${scope.value}`;

const readJson = <T>(key: string): T | null => {
  const raw = safeStorage.getItem(key);
  if (!raw) return null;
  try {
    return JSON.parse(raw) as T;
  } catch {
    return null;
  }
};

const writeJson = (key: string, value: unknown) => safeStorage.setItem(key, JSON.stringify(value));

const apps = computed(() =>
  catalog.value ? visibleApps(catalog.value.apps, REGISTERED_APP_KEYS, clientVersion.value) : []
);
const appMap = computed(() => new Map(apps.value.map(app => [app.key, app])));
const categories = computed(() => catalog.value?.categories ?? []);
const tabs = computed(() => categoryTabs(categories.value, apps.value));
const searching = computed(() => query.value.trim().length > 0);
const shownApps = computed(() =>
  searching.value ? searchApps(apps.value, query.value) : appsInCategory(apps.value, categories.value, category.value)
);
const featuredKeys = computed(() => apps.value.filter(app => app.featured).map(app => app.key));
const effectiveFavorites = computed(() => (favoritesSet.value ? favorites.value : featuredKeys.value));
const favoriteApps = computed(() => resolveFavorites(effectiveFavorites.value, apps.value));
const recentApps = computed(() => resolveFavorites(recent.value, apps.value));
const categoryName = (key: string) => categories.value.find(item => item.key === key)?.name ?? "其他";

const ensureClientVersion = async () => {
  if (clientVersion.value) return;
  try {
    const { getVersion } = await import("@tauri-apps/api/app");
    clientVersion.value = await getVersion();
  } catch {
    clientVersion.value = "0.0.0";
  }
};

const restoreLocalState = () => {
  const stored = readJson<StoredFavorites>(storageKey("favorites"));
  favoritesSet.value = Boolean(stored);
  favorites.value = normalizeFavorites(stored?.favorites);
  recent.value = normalizeFavorites(readJson<string[]>(storageKey("recent")));
};

const saveLocalFavorites = (dirty: boolean) => {
  writeJson(storageKey("favorites"), { favorites: favorites.value, dirty } satisfies StoredFavorites);
};

/** 云端：本机有待推送的改动时推送，否则以服务端为准。 */
const syncFavoritesWithServer = async () => {
  if (!prefsSupported.value) return;
  const stored = readJson<StoredFavorites>(storageKey("favorites"));
  try {
    if (stored?.dirty) {
      const saved = await api.workbenchSavePrefs(normalizeFavorites(stored.favorites));
      favorites.value = normalizeFavorites(saved.favorites);
      favoritesSet.value = true;
      saveLocalFavorites(false);
    } else {
      const prefs = await api.workbenchGetPrefs();
      favoritesSet.value = Boolean(prefs.updatedAt);
      favorites.value = normalizeFavorites(prefs.favorites);
      if (prefs.updatedAt) saveLocalFavorites(false);
    }
    prefsError.value = "";
  } catch (error) {
    prefsError.value = `常用应用同步失败：${errorMessage(error)}`;
  }
};

/** 加载目录与常用；`force` 为假时同一账号只加载一次。 */
const load = async (force = false) => {
  if (!force && loadedScope === scope.value && catalog.value) return;
  const seq = (loadSeq += 1);
  const currentScope = scope.value;
  if (loadedScope !== currentScope) {
    openTabs.value = [];
    activeApp.value = null;
    category.value = ALL_CATEGORY;
    restoreLocalState();
  }
  loadedScope = currentScope;
  loading.value = true;
  await ensureClientVersion();
  try {
    const result = await api.workbenchCatalog();
    if (seq !== loadSeq) return;
    catalog.value = result.catalog;
    source.value = result.source;
    prefsSupported.value = result.prefsSupported;
    loadError.value = "";
    writeJson(storageKey("catalog"), result);
  } catch (error) {
    if (seq !== loadSeq) return;
    const cached = readJson<{ catalog: WorkbenchCatalog; prefsSupported?: boolean }>(storageKey("catalog"));
    if (cached?.catalog) {
      catalog.value = cached.catalog;
      source.value = "cache";
      prefsSupported.value = Boolean(cached.prefsSupported);
      loadError.value = "暂时连不上云端服务，显示的是上次的应用目录";
    } else {
      loadError.value = `加载应用目录失败：${errorMessage(error)}`;
    }
  } finally {
    if (seq === loadSeq) loading.value = false;
  }
  if (seq === loadSeq && source.value !== "cache") await syncFavoritesWithServer();
};

const setFavorites = async (next: string[]) => {
  favorites.value = normalizeFavorites(next);
  favoritesSet.value = true;
  saveLocalFavorites(prefsSupported.value);
  if (!prefsSupported.value || source.value === "cache") return;
  try {
    const saved = await api.workbenchSavePrefs(favorites.value);
    favorites.value = normalizeFavorites(saved.favorites);
    saveLocalFavorites(false);
    prefsError.value = "";
  } catch (error) {
    prefsError.value = `常用应用已保存在本机，连上云端后再同步：${errorMessage(error)}`;
  }
};

const isFavorite = (key: string) => effectiveFavorites.value.includes(key);
const toggleFavoriteApp = (key: string) => setFavorites(toggleFavorite(effectiveFavorites.value, key));

const recordRecent = (key: string) => {
  recent.value = pushRecent(recent.value, key);
  writeJson(storageKey("recent"), recent.value);
};

const openStandalone = async (key: string, target?: WorkbenchTarget) => {
  if (!appMap.value.has(key)) return false;
  try {
    await api.openStandalone(key, null, target);
    recordRecent(key);
    return true;
  } catch (error) {
    alert(`打开独立窗口失败：${errorMessage(error)}`);
    return false;
  }
};

// 工作台设置（v3.2.12 起的打开方式；v3.2.15 移到工作台设置，所有应用都能设置，另加标签上限）：
// 本机设置，不分账号；物品管理默认独立窗口。
const OPEN_MODES_KEY = "workbench.openModes";
const MAX_TABS_KEY = "workbench.maxTabs";
const openModes = ref<Record<string, AppOpenMode>>(normalizeOpenModes(readJson(OPEN_MODES_KEY)));
const maxTabs = ref(normalizeMaxTabs(readJson(MAX_TABS_KEY)));
/** 标签的使用顺序（最近切到的在前），超出上限时关掉最久没用的；只在本次运行中有效。 */
const tabUsage = ref<string[]>([]);
watch(activeApp, key => {
  if (key) tabUsage.value = touchTab(tabUsage.value, key);
});

const openModeOf = (key: string) => resolveOpenMode(key, openModes.value);
const setOpenMode = (key: string, mode: AppOpenMode) => {
  openModes.value = withOpenMode(openModes.value, key, mode);
  writeJson(OPEN_MODES_KEY, openModes.value);
};

/** 改标签上限：立即关掉多出来的（保留当前标签）。 */
const setMaxTabs = (value: number) => {
  maxTabs.value = normalizeMaxTabs(value);
  writeJson(MAX_TABS_KEY, maxTabs.value);
  openTabs.value = trimTabs(openTabs.value, maxTabs.value, tabUsage.value, activeApp.value);
};

const resetWorkbenchSettings = () => {
  openModes.value = {};
  maxTabs.value = normalizeMaxTabs(null);
  openTabs.value = trimTabs(openTabs.value, maxTabs.value, tabUsage.value, activeApp.value);
  safeStorage.removeItem(OPEN_MODES_KEY);
  safeStorage.removeItem(MAX_TABS_KEY);
};

const openInTab = (key: string) => {
  openTabs.value = openAppTab(openTabs.value, key, maxTabs.value, tabUsage.value);
  activeApp.value = key;
  recordRecent(key);
};

/** 按打开方式打开：独立窗口打不开时退回工作台内。`target` 为到达的位置（v3.2.26）；返回实际的打开方式。 */
const openApp = async (key: string, target?: WorkbenchTarget): Promise<AppOpenMode | null> => {
  if (!appMap.value.has(key)) return null;
  if (openModeOf(key) === "window" && (await openStandalone(key, target))) return "window";
  if (target) requestTarget(target);
  openInTab(key);
  return "tab";
};

const closeApp = (key: string) => {
  activeApp.value = nextActiveAfterClose(openTabs.value, key, activeApp.value);
  openTabs.value = openTabs.value.filter(item => item !== key);
};

const goHome = () => {
  activeApp.value = null;
};

/** 后台改了目录（SSE `workbench`）或重新连上时刷新；还没打开过工作台时不加载。 */
const installListener = async () => {
  if (listenerInstalled) return;
  listenerInstalled = true;
  try {
    await listen("workbench-changed", () => {
      if (loadedScope) void load(true);
    });
  } catch (error) {
    listenerInstalled = false;
    console.warn("[workbench] 监听目录变化失败", error);
  }
};

// 切换账号或模式：重新加载（只在打开过工作台之后）。
watch(scope, () => {
  if (loadedScope) void load(true);
});

/** 应用图标的角标数字：由 `useAttention` 按“需要关注”的条数写入（v3.2.26），只在主窗口、本次运行中有效。 */
const badges = reactive<Record<string, number>>({});
const setBadge = (appKey: string, count: number) => {
  if (count > 0) badges[appKey] = count;
  else delete badges[appKey];
};
const badgeText = (appKey: string) => {
  const count = badges[appKey] ?? 0;
  return count > 99 ? "99+" : count ? String(count) : "";
};

export const useWorkbench = () => ({
  badges,
  setBadge,
  badgeText,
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
  effectiveFavorites,
  recentApps,
  openTabs,
  activeApp,
  loading,
  loadError,
  prefsError,
  categoryName,
  load,
  installListener,
  setFavorites,
  isFavorite,
  toggleFavoriteApp,
  openApp,
  openInTab,
  openStandalone,
  openModes,
  openModeOf,
  setOpenMode,
  maxTabs,
  setMaxTabs,
  resetWorkbenchSettings,
  closeApp,
  goHome,
});
