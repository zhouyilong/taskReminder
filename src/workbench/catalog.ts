// 工作台目录的纯函数（v3.2.8）：可见应用、分类标签、搜索、常用、最近使用与已打开的标签。
import type { WorkbenchAppInfo, WorkbenchCategory } from "../types";

/** 常用应用最多几个，与服务端 `MAX_FAVORITES` 一致。 */
export const MAX_FAVORITES = 16;
/** 最近使用最多几个（只存本机）。 */
export const MAX_RECENT = 6;
/** 同时保留的应用标签：默认与可选范围（v3.2.15 起在工作台设置里修改，超过时关掉最久没用的）。 */
export const DEFAULT_MAX_TABS = 3;
export const MIN_TABS = 1;
export const MAX_TABS_LIMIT = 6;
/** 不在分类表中的应用归到“其他”。 */
export const OTHER_CATEGORY = "other";
export const ALL_CATEGORY = "all";

const parseVersion = (value: string): number[] | null => {
  const match = /^(\d+)\.(\d+)\.(\d+)/.exec(value.trim());
  return match ? match.slice(1, 4).map(Number) : null;
};

/** 客户端版本是否满足最低版本；任一方无法解析时视为满足（与服务端 `client_supports` 一致）。 */
export const clientSupports = (minVersion: string | null | undefined, clientVersion: string) => {
  if (!minVersion || !minVersion.trim()) return true;
  const min = parseVersion(minVersion);
  const client = parseVersion(clientVersion);
  if (!min || !client) return true;
  for (let i = 0; i < 3; i += 1) {
    if (client[i] !== min[i]) return client[i] > min[i];
  }
  return true;
};

const byOrder = (a: WorkbenchAppInfo, b: WorkbenchAppInfo) =>
  a.sortOrder - b.sortOrder || a.key.localeCompare(b.key);

/** 能显示的应用：内置类型、本机有代码、客户端版本满足；按排序值排列。 */
export const visibleApps = (apps: WorkbenchAppInfo[], registered: string[], clientVersion: string) =>
  apps
    .filter(app => app.kind === "builtin" && registered.includes(app.key))
    .filter(app => clientSupports(app.minClientVersion, clientVersion))
    .sort(byOrder);

export interface CategoryTab {
  key: string;
  name: string;
  count: number;
}

/** 分类标签：“全部”在前，之后只列有应用的分类（按排序值），分类表里没有的归到“其他”。 */
export const categoryTabs = (categories: WorkbenchCategory[], apps: WorkbenchAppInfo[]): CategoryTab[] => {
  const known = new Set(categories.map(category => category.key));
  const tabs: CategoryTab[] = [...categories]
    .sort((a, b) => a.sortOrder - b.sortOrder || a.key.localeCompare(b.key))
    .map(category => ({
      key: category.key,
      name: category.name,
      count: apps.filter(app => app.category === category.key).length,
    }))
    .filter(tab => tab.count > 0);
  const others = apps.filter(app => !known.has(app.category)).length;
  if (others > 0) tabs.push({ key: OTHER_CATEGORY, name: "其他", count: others });
  return [{ key: ALL_CATEGORY, name: "全部", count: apps.length }, ...tabs];
};

/** 某个分类标签下的应用。 */
export const appsInCategory = (apps: WorkbenchAppInfo[], categories: WorkbenchCategory[], tab: string) => {
  if (tab === ALL_CATEGORY) return apps;
  if (tab === OTHER_CATEGORY) {
    const known = new Set(categories.map(category => category.key));
    return apps.filter(app => !known.has(app.category));
  }
  return apps.filter(app => app.category === tab);
};

/** 搜索：空格分隔的多个词都要命中（名称、说明、关键词或 key，不区分大小写）。 */
export const searchApps = (apps: WorkbenchAppInfo[], query: string) => {
  const terms = query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  if (!terms.length) return apps;
  return apps.filter(app => {
    const haystack = [app.name, app.description, app.key, ...(app.keywords ?? [])].join("\n").toLowerCase();
    return terms.every(term => haystack.includes(term));
  });
};

/** 常用应用：按常用顺序，只取可显示的（下架或本机没有的保留在列表里但不显示）。 */
export const resolveFavorites = (favorites: string[], apps: WorkbenchAppInfo[]) =>
  favorites
    .map(key => apps.find(app => app.key === key))
    .filter((app): app is WorkbenchAppInfo => Boolean(app));

/** 规范化常用：去重、去空，最多 {@link MAX_FAVORITES} 个。 */
export const normalizeFavorites = (favorites: unknown): string[] => {
  if (!Array.isArray(favorites)) return [];
  const out: string[] = [];
  for (const item of favorites) {
    if (typeof item === "string" && item.trim() && !out.includes(item.trim())) out.push(item.trim());
    if (out.length >= MAX_FAVORITES) break;
  }
  return out;
};

/** 加入或移出常用；已满时加入无效（返回原列表）。 */
export const toggleFavorite = (favorites: string[], key: string) => {
  if (favorites.includes(key)) return favorites.filter(item => item !== key);
  return favorites.length >= MAX_FAVORITES ? favorites : [...favorites, key];
};

/** 把常用里第 from 个移到第 to 个位置。 */
export const moveFavorite = (favorites: string[], from: number, to: number) => {
  if (from === to || from < 0 || from >= favorites.length) return favorites;
  const next = [...favorites];
  const [item] = next.splice(from, 1);
  next.splice(Math.max(0, Math.min(to, next.length)), 0, item);
  return next;
};

/** 记一次使用：放到最前，最多 {@link MAX_RECENT} 个。 */
export const pushRecent = (recent: string[], key: string) => [key, ...recent.filter(item => item !== key)].slice(0, MAX_RECENT);

/** 本机保存的标签上限：只认 1–6 的整数，其他用默认值。 */
export const normalizeMaxTabs = (value: unknown): number =>
  typeof value === "number" && Number.isInteger(value) && value >= MIN_TABS && value <= MAX_TABS_LIMIT
    ? value
    : DEFAULT_MAX_TABS;

/** 记一次切到某个标签：放到最前（`usage` 按最近使用排在前面）。 */
export const touchTab = (usage: string[], key: string) => [key, ...usage.filter(item => item !== key)];

/**
 * 把标签收敛到上限：超出时关掉最久没用的（在 `usage` 里最靠后的；不在 `usage` 里的视为更久，
 * 同样久时关先打开的），`keep` 不关。保持原有的显示顺序。
 */
export const trimTabs = (open: string[], max: number, usage: string[], keep: string | null = null) => {
  const next = [...open];
  const rank = (key: string) => {
    const index = usage.indexOf(key);
    return index < 0 ? Number.MAX_SAFE_INTEGER : index;
  };
  while (next.length > Math.max(MIN_TABS, max)) {
    const candidates = next.filter(key => key !== keep);
    if (!candidates.length) break;
    const victim = candidates.reduce((oldest, key) => (rank(key) > rank(oldest) ? key : oldest));
    next.splice(next.indexOf(victim), 1);
  }
  return next;
};

/** 打开应用标签：已打开的不变；超过上限时关掉最久没用的（不关当前要打开的）。 */
export const openAppTab = (open: string[], key: string, max = DEFAULT_MAX_TABS, usage: string[] = []) => {
  if (open.includes(key)) return open;
  return trimTabs([...open, key], max, usage, key);
};

/** 关闭标签后应切到哪个：关的是当前标签时切到右边一个，没有右边就左边一个，都没有回到首页（null）。 */
export const nextActiveAfterClose = (open: string[], closing: string, active: string | null) => {
  if (active !== closing) return active;
  const index = open.indexOf(closing);
  const rest = open.filter(item => item !== closing);
  if (!rest.length) return null;
  return rest[Math.min(index, rest.length - 1)];
};

/** 子应用的打开方式（v3.2.12）：`window` 独立窗口，`tab` 主窗口工作台内的标签。 */
export type AppOpenMode = "window" | "tab";

/** 默认用独立窗口打开的应用；其他应用默认在工作台内打开。 */
export const DEFAULT_WINDOW_APPS: readonly string[] = ["inventory", "drive", "family"];

/** 本机保存的打开方式：只保留认识的值（v3.2.15 起所有应用都能设置）。 */
export const normalizeOpenModes = (value: unknown): Record<string, AppOpenMode> => {
  if (!value || typeof value !== "object" || Array.isArray(value)) return {};
  const out: Record<string, AppOpenMode> = {};
  for (const [key, mode] of Object.entries(value as Record<string, unknown>)) {
    if (key.trim() && (mode === "window" || mode === "tab")) out[key] = mode;
  }
  return out;
};

export const defaultOpenMode = (key: string): AppOpenMode => (DEFAULT_WINDOW_APPS.includes(key) ? "window" : "tab");

export const resolveOpenMode = (key: string, saved: Record<string, AppOpenMode>): AppOpenMode =>
  saved[key] ?? defaultOpenMode(key);

/** 设置打开方式：与默认值相同时不保存（以后默认值变了也跟着变）。 */
export const withOpenMode = (saved: Record<string, AppOpenMode>, key: string, mode: AppOpenMode) => {
  const next = { ...saved };
  if (mode === defaultOpenMode(key)) delete next[key];
  else next[key] = mode;
  return next;
};
