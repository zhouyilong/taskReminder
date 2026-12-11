// 物品收纳（v3.2.9）纯函数：位置树与路径、计数、搜索、筛选排序、提醒分类、名称 ×数量、CSV、照片尺寸。
import type {
  InventoryCategory,
  InventoryItem,
  InventoryLocation,
  InventoryMember,
  ItemStatus,
  LocationKind,
  TodoKind
} from "./types";

export const MAX_LOCATION_DEPTH = 6;
export const MAX_PHOTOS = 6;
/** 提醒中心“即将到期”的天数。 */
export const SOON_DAYS = 30;
export const UNPLACED = "__unplaced__";

export const STATUS_LABELS: Record<ItemStatus, string> = {
  stored: "收纳中",
  in_use: "在用",
  lent: "借出",
  used_up: "已用完",
  disposed: "已处理"
};
export const STATUS_ORDER: ItemStatus[] = ["stored", "in_use", "lent", "used_up", "disposed"];
/** 默认列表里不显示的状态。 */
export const INACTIVE_STATUSES: ItemStatus[] = ["used_up", "disposed"];

export const LOCATION_KIND_LABELS: Record<LocationKind, string> = {
  room: "房间",
  furniture: "家具",
  container: "收纳容器",
  area: "区域"
};

export const statusLabel = (status: string) => STATUS_LABELS[status as ItemStatus] ?? "未知";

// ---------- 通用 ----------

export const newId = () =>
  typeof crypto !== "undefined" && "randomUUID" in crypto
    ? crypto.randomUUID()
    : "xxxxxxxx-xxxx-4xxx-8xxx-xxxxxxxxxxxx".replace(/x/g, () => Math.floor(Math.random() * 16).toString(16));

export const formatQuantity = (value: number) => {
  if (!Number.isFinite(value)) return "0";
  return Number.isInteger(value) ? String(value) : String(Math.round(value * 100) / 100);
};

export const quantityText = (item: Pick<InventoryItem, "quantity" | "unit">) =>
  `${formatQuantity(item.quantity)}${item.unit || ""}`;

/** 名称末尾的“×数量”：`电池 ×4`、`毛巾x2`、`大米 * 2.5` → 名称与数量（与服务端规则一致）。 */
export const parseNameQuantity = (raw: string): { name: string; quantity: number | null } => {
  const trimmed = raw.trim();
  const match = /^(.*?)[\s]*[×xX*＊][\s]*(\d+(?:\.\d+)?)$/.exec(trimmed);
  if (!match) return { name: trimmed, quantity: null };
  const name = match[1].trim();
  const quantity = Math.round(Number(match[2]) * 100) / 100;
  if (!name || !(quantity > 0) || quantity > 1_000_000) return { name: trimmed, quantity: null };
  return { name, quantity };
};

/** 两个 `YYYY-MM-DD` 之间相差的天数（`to - from`）。 */
export const daysBetween = (from: string, to: string) => {
  const a = Date.UTC(+from.slice(0, 4), +from.slice(5, 7) - 1, +from.slice(8, 10));
  const b = Date.UTC(+to.slice(0, 4), +to.slice(5, 7) - 1, +to.slice(8, 10));
  return Math.round((b - a) / 86_400_000);
};

export const todayString = (now = new Date()) => {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
};

export const relativeDays = (days: number) => {
  if (days === 0) return "今天";
  if (days === 1) return "明天";
  if (days === -1) return "昨天";
  return days > 0 ? `${days} 天后` : `${-days} 天前`;
};

export const memberName = (member: Pick<InventoryMember, "nickname" | "username">) =>
  member.nickname.trim() || member.username;

/** 成员头像上的一个字。 */
export const avatarText = (name: string) => Array.from(name.trim())[0] ?? "?";

const AVATAR_COLORS = ["rose", "blue", "green", "violet", "amber", "cyan", "orange", "slate"] as const;
export const avatarColor = (seed: string) => {
  let hash = 0;
  for (const ch of seed) hash = (hash * 31 + ch.charCodeAt(0)) >>> 0;
  return AVATAR_COLORS[hash % AVATAR_COLORS.length];
};

// ---------- 位置树 ----------

export interface TreeNode {
  location: InventoryLocation;
  depth: number;
  children: TreeNode[];
}

const byOrder = (a: { sortOrder: number; name: string }, b: { sortOrder: number; name: string }) =>
  a.sortOrder - b.sortOrder || a.name.localeCompare(b.name, "zh-CN");

/** 子位置表：上级 ID（顶层为 `null`）→ 排好序的子位置。上级不存在的按顶层处理。 */
export const childrenMap = (locations: InventoryLocation[]) => {
  const ids = new Set(locations.map(l => l.id));
  const map = new Map<string | null, InventoryLocation[]>();
  for (const location of locations) {
    const parent = location.parentId && ids.has(location.parentId) ? location.parentId : null;
    const list = map.get(parent) ?? [];
    list.push(location);
    map.set(parent, list);
  }
  map.forEach(list => list.sort(byOrder));
  return map;
};

export const buildTree = (locations: InventoryLocation[]): TreeNode[] => {
  const children = childrenMap(locations);
  const seen = new Set<string>();
  const build = (parent: string | null, depth: number): TreeNode[] =>
    (children.get(parent) ?? [])
      .filter(location => !seen.has(location.id) && seen.add(location.id))
      .map(location => ({ location, depth, children: build(location.id, depth + 1) }));
  return build(null, 1);
};

/** 展开状态下可见的树行（深度优先）。 */
export const flattenTree = (nodes: TreeNode[], expanded: Set<string>): TreeNode[] => {
  const rows: TreeNode[] = [];
  const walk = (list: TreeNode[]) => {
    for (const node of list) {
      rows.push(node);
      if (expanded.has(node.location.id)) walk(node.children);
    }
  };
  walk(nodes);
  return rows;
};

/** 从顶层到该位置的位置链。 */
export const ancestry = (byId: Map<string, InventoryLocation>, id: string | null | undefined) => {
  const chain: InventoryLocation[] = [];
  let current = id ? byId.get(id) : undefined;
  while (current && chain.length <= MAX_LOCATION_DEPTH * 2) {
    if (chain.some(l => l.id === current!.id)) break;
    chain.unshift(current);
    current = current.parentId ? byId.get(current.parentId) : undefined;
  }
  return chain;
};

export const pathText = (byId: Map<string, InventoryLocation>, id: string | null | undefined) => {
  const chain = ancestry(byId, id);
  return chain.length ? chain.map(l => l.name).join(" › ") : "未放置";
};

export const depthOf = (byId: Map<string, InventoryLocation>, id: string) => ancestry(byId, id).length;

/** 全部子孙位置 ID（不含自身）。 */
export const descendantIds = (children: Map<string | null, InventoryLocation[]>, id: string) => {
  const out: string[] = [];
  const stack = [id];
  while (stack.length) {
    const current = stack.pop()!;
    for (const child of children.get(current) ?? []) {
      if (child.id === id || out.includes(child.id)) continue;
      out.push(child.id);
      stack.push(child.id);
    }
  }
  return out;
};

/** 子树高度（叶子为 1）。 */
export const subtreeHeight = (children: Map<string | null, InventoryLocation[]>, id: string): number => {
  const kids = children.get(id) ?? [];
  return 1 + (kids.length ? Math.max(...kids.map(kid => subtreeHeight(children, kid.id))) : 0);
};

/** 把 `id` 移到 `target` 下是否合法（不能是自己或子孙，层数不超）。 */
export const canMoveLocation = (
  byId: Map<string, InventoryLocation>,
  children: Map<string | null, InventoryLocation[]>,
  id: string,
  target: string | null
) => {
  if (target === null) return subtreeHeight(children, id) <= MAX_LOCATION_DEPTH;
  if (target === id || descendantIds(children, id).includes(target)) return false;
  return depthOf(byId, target) + subtreeHeight(children, id) <= MAX_LOCATION_DEPTH;
};

/** 每个位置的物品数：`direct` 只算直接放在这里的，`total` 含子位置。 */
export const locationCounts = (locations: InventoryLocation[], items: InventoryItem[]) => {
  const byId = new Map(locations.map(l => [l.id, l]));
  const direct = new Map<string, number>();
  const total = new Map<string, number>();
  let unplaced = 0;
  for (const item of items) {
    if (!item.locationId || !byId.has(item.locationId)) {
      unplaced += 1;
      continue;
    }
    direct.set(item.locationId, (direct.get(item.locationId) ?? 0) + 1);
    for (const location of ancestry(byId, item.locationId)) {
      total.set(location.id, (total.get(location.id) ?? 0) + 1);
    }
  }
  return { direct, total, unplaced };
};

// ---------- 筛选、搜索、排序 ----------

export interface ItemFilter {
  /** 位置：`null` 为全部，`UNPLACED` 为未放置。 */
  locationId?: string | null;
  includeChildren?: boolean;
  categoryId?: string | null;
  /** `all` / `mine` / `public` / 成员 ID */
  owner?: string;
  showInactive?: boolean;
}

export interface SearchContext {
  byId: Map<string, InventoryLocation>;
  categories: Map<string, InventoryCategory>;
  children: Map<string | null, InventoryLocation[]>;
  userId: string;
}

export const filterItems = (items: InventoryItem[], filter: ItemFilter, ctx: SearchContext) => {
  let scope: Set<string> | null = null;
  if (filter.locationId && filter.locationId !== UNPLACED) {
    scope = new Set([filter.locationId]);
    if (filter.includeChildren) descendantIds(ctx.children, filter.locationId).forEach(id => scope!.add(id));
  }
  return items.filter(item => {
    if (!filter.showInactive && INACTIVE_STATUSES.includes(item.status)) return false;
    if (filter.locationId === UNPLACED && item.locationId && ctx.byId.has(item.locationId)) return false;
    if (scope && !(item.locationId && scope.has(item.locationId))) return false;
    if (filter.categoryId && item.categoryId !== filter.categoryId) return false;
    const owner = filter.owner ?? "all";
    if (owner === "mine" && item.ownerUserId !== ctx.userId) return false;
    if (owner === "public" && item.ownerUserId) return false;
    if (owner !== "all" && owner !== "mine" && owner !== "public" && item.ownerUserId !== owner) return false;
    return true;
  });
};

export const searchTerms = (query: string) =>
  query
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .filter(Boolean);

/** 搜索：名称、分类、标签、备注、借出对象与位置路径；多个词为“且”，`#词` 只匹配标签（前缀）。 */
export const searchItems = (items: InventoryItem[], query: string, ctx: SearchContext) => {
  const terms = searchTerms(query);
  if (!terms.length) return [];
  return items.filter(item => {
    const category = item.categoryId ? (ctx.categories.get(item.categoryId)?.name ?? "") : "";
    const path = pathText(ctx.byId, item.locationId);
    const tags = item.tags.map(tag => tag.toLowerCase());
    const haystack = [item.name, category, item.note, item.lentTo ?? "", path, ...item.tags].join("\n").toLowerCase();
    return terms.every(term =>
      term.startsWith("#") && term.length > 1 ? tags.some(tag => tag.startsWith(term.slice(1))) : haystack.includes(term)
    );
  });
};

/** 名称里命中的第一个词的位置，用于高亮。 */
export const highlight = (text: string, query: string) => {
  const lower = text.toLowerCase();
  for (const term of searchTerms(query)) {
    if (term.startsWith("#")) continue;
    const index = lower.indexOf(term);
    if (index >= 0) {
      return { before: text.slice(0, index), match: text.slice(index, index + term.length), after: text.slice(index + term.length) };
    }
  }
  return { before: text, match: "", after: "" };
};

export type SortKey = "updated" | "name" | "created" | "expire" | "quantity";

export const SORT_LABELS: Record<SortKey, string> = {
  updated: "最近更新",
  created: "最近添加",
  name: "名称",
  expire: "到期日",
  quantity: "数量"
};

export const sortItems = (items: InventoryItem[], key: SortKey) => {
  const list = [...items];
  switch (key) {
    case "name":
      return list.sort((a, b) => a.name.localeCompare(b.name, "zh-CN"));
    case "created":
      return list.sort((a, b) => b.createdAt.localeCompare(a.createdAt));
    case "expire":
      return list.sort((a, b) => (a.expireDate ?? "9999").localeCompare(b.expireDate ?? "9999") || a.name.localeCompare(b.name, "zh-CN"));
    case "quantity":
      return list.sort((a, b) => a.quantity - b.quantity);
    default:
      return list.sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
  }
};

// ---------- 提醒 ----------

export interface ReminderEntry {
  item: InventoryItem;
  kind: TodoKind;
  /** 对应的日期（到期日、保修截止、应还日期）；库存不足为空。 */
  date: string | null;
  /** 距今天数（负数为已过）。 */
  days: number | null;
}

export interface ReminderGroups {
  expired: ReminderEntry[];
  soon: ReminderEntry[];
  warranty: ReminderEntry[];
  lowStock: ReminderEntry[];
  lent: ReminderEntry[];
}

export const isLowStock = (item: InventoryItem) =>
  item.minQuantity !== null && item.minQuantity !== undefined && item.quantity <= item.minQuantity;

export const reminderGroups = (items: InventoryItem[], today: string, soonDays = SOON_DAYS): ReminderGroups => {
  const groups: ReminderGroups = { expired: [], soon: [], warranty: [], lowStock: [], lent: [] };
  for (const item of items) {
    if (INACTIVE_STATUSES.includes(item.status)) continue;
    if (item.expireDate) {
      const days = daysBetween(today, item.expireDate);
      if (days < 0) groups.expired.push({ item, kind: "expire", date: item.expireDate, days });
      else if (days <= soonDays) groups.soon.push({ item, kind: "expire", date: item.expireDate, days });
    }
    if (item.warrantyUntil) {
      const days = daysBetween(today, item.warrantyUntil);
      if (days >= 0 && days <= soonDays) groups.warranty.push({ item, kind: "warranty", date: item.warrantyUntil, days });
    }
    if (isLowStock(item)) groups.lowStock.push({ item, kind: "lowstock", date: null, days: null });
    if (item.status === "lent") {
      groups.lent.push({
        item,
        kind: "lent",
        date: item.lentDue,
        days: item.lentDue ? daysBetween(today, item.lentDue) : null
      });
    }
  }
  const byDays = (a: ReminderEntry, b: ReminderEntry) => (a.days ?? 99999) - (b.days ?? 99999);
  groups.expired.sort(byDays);
  groups.soon.sort(byDays);
  groups.warranty.sort(byDays);
  groups.lent.sort(byDays);
  groups.lowStock.sort((a, b) => a.item.name.localeCompare(b.item.name, "zh-CN"));
  return groups;
};

export const reminderCount = (groups: ReminderGroups) =>
  groups.expired.length + groups.soon.length + groups.warranty.length + groups.lowStock.length + groups.lent.length;

/** 提醒条目的状态文案。 */
export const reminderState = (entry: ReminderEntry) => {
  const { kind, days, item } = entry;
  if (kind === "lowstock") return `剩 ${quantityText(item)}`;
  if (days === null) return kind === "lent" ? "未约定归还" : "";
  if (kind === "expire") return days < 0 ? `过期 ${-days} 天` : days === 0 ? "今天到期" : `${days} 天后到期`;
  if (kind === "warranty") return days === 0 ? "保修今天到期" : `保修 ${days} 天后到期`;
  return days < 0 ? `超期 ${-days} 天` : days === 0 ? "今天应还" : `${days} 天后应还`;
};

/** “加入待办”的标题。 */
export const todoTitle = (entry: ReminderEntry) => {
  const name = entry.item.name;
  switch (entry.kind) {
    case "expire":
      return (entry.days ?? 0) < 0 ? `[收纳] ${name} 已过期` : `[收纳] ${name} 到期（${entry.date}）`;
    case "warranty":
      return `[收纳] ${name} 保修到期（${entry.date}）`;
    case "lent":
      return `[收纳] 找 ${entry.item.lentTo ?? "对方"} 要回 ${name}`;
    case "lowstock":
      return `[收纳] 补货：${name}`;
    default:
      return `[收纳] ${name}`;
  }
};

/** 购物清单便签：标题 + 带复选框的 Markdown 正文。 */
export const shoppingList = (items: InventoryItem[], today: string) => ({
  title: `[收纳] 购物清单（${today.slice(5).replace("-", "/")}）`,
  content: items.map(item => `- [ ] ${item.name}${item.unit ? `（${item.unit}）` : ""}`).join("\n")
});

// ---------- 导出 ----------

const csvCell = (value: unknown) => {
  const text = value === null || value === undefined ? "" : String(value);
  return /[",\n\r]/.test(text) ? `"${text.replace(/"/g, '""')}"` : text;
};

export const CSV_HEADERS = [
  "名称",
  "位置",
  "数量",
  "单位",
  "分类",
  "标签",
  "归属",
  "状态",
  "购买日期",
  "价格",
  "到期日",
  "保修截止",
  "借给",
  "应还日期",
  "低库存提醒",
  "备注",
  "照片数",
  "更新时间"
];

export const toCsv = (
  items: InventoryItem[],
  ctx: { byId: Map<string, InventoryLocation>; categories: Map<string, InventoryCategory>; ownerName: (id: string | null) => string }
) => {
  const rows = [CSV_HEADERS];
  for (const item of items) {
    rows.push([
      item.name,
      pathText(ctx.byId, item.locationId),
      formatQuantity(item.quantity),
      item.unit,
      item.categoryId ? (ctx.categories.get(item.categoryId)?.name ?? "") : "",
      item.tags.join("、"),
      ctx.ownerName(item.ownerUserId),
      statusLabel(item.status),
      item.purchaseDate ?? "",
      item.price === null ? "" : item.price.toFixed(2),
      item.expireDate ?? "",
      item.warrantyUntil ?? "",
      item.lentTo ?? "",
      item.lentDue ?? "",
      item.minQuantity === null ? "" : formatQuantity(item.minQuantity),
      item.note,
      String(item.photos.length),
      item.updatedAt.slice(0, 10)
    ]);
  }
  // UTF-8 BOM：Excel 直接打开不乱码。
  return "﻿" + rows.map(row => row.map(csvCell).join(",")).join("\r\n");
};

// ---------- 照片 ----------

/** 照片压缩参数（评审要求：看得清楚、占用最小）。 */
export const PHOTO_SPEC = {
  maxEdge: 1280,
  fallbackEdge: 1024,
  thumbEdge: 240,
  targetBytes: 200 * 1024,
  qualities: [0.72, 0.62, 0.52],
  thumbQuality: 0.6
} as const;

/** 等比缩放到长边不超过 `maxEdge`（不放大）。 */
export const fitWithin = (width: number, height: number, maxEdge: number) => {
  const longest = Math.max(width, height);
  if (longest <= maxEdge || longest <= 0) return { width: Math.max(1, Math.round(width)), height: Math.max(1, Math.round(height)) };
  const scale = maxEdge / longest;
  return { width: Math.max(1, Math.round(width * scale)), height: Math.max(1, Math.round(height * scale)) };
};

/** 依次尝试的（长边, 质量）组合：先 1280 px 降质量，仍超过目标再缩到 1024 px。 */
export const encodePlan = () => [
  ...PHOTO_SPEC.qualities.map(quality => ({ edge: PHOTO_SPEC.maxEdge, quality })),
  ...PHOTO_SPEC.qualities.slice(1).map(quality => ({ edge: PHOTO_SPEC.fallbackEdge, quality }))
];

/** 字节数的简短写法。 */
export const formatBytes = (bytes: number) => {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${Math.round(bytes / 102.4) / 10} KB`;
  return `${Math.round(bytes / 104857.6) / 10} MB`;
};
