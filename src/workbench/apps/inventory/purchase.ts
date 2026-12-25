// 采购（v3.2.24）纯函数：快速添加解析与关联已有物品、统计、分组、入库默认值、发到家庭待办（v3.2.28）。
import { daysBetween, formatQuantity, INACTIVE_STATUSES, isLowStock, parseNameQuantity } from "./logic";
import type { InventoryItem, InventoryPurchase, PurchaseDraft } from "./types";

export type PurchaseGroupBy = "category" | "channel";

export const GROUP_LABELS: Record<PurchaseGroupBy, string> = {
  category: "按分类",
  channel: "按渠道"
};

/** 名称比较：忽略首尾空白与大小写。 */
const sameName = (a: string, b: string) => a.trim().toLowerCase() === b.trim().toLowerCase();

/** 名称与空间里某件物品完全相同（不含已处理的）时返回它，用于快速添加时自动关联补货。 */
export const matchItem = (items: InventoryItem[], name: string): InventoryItem | null => {
  const candidates = items.filter(item => item.status !== "disposed" && sameName(item.name, name));
  if (!candidates.length) return null;
  return [...candidates].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))[0];
};

/** 由物品得到采购项的默认字段（补货）。 */
export const restockDraft = (item: InventoryItem, quantity?: number | null): PurchaseDraft => ({
  itemId: item.id,
  name: item.name,
  quantity: quantity ?? Math.max(1, Math.ceil(item.minQuantity ?? 1)),
  unit: item.unit,
  categoryId: item.categoryId,
  locationId: item.locationId,
  estPrice: item.price
});

/** 快速添加：“牛奶 ×2”→ 名称与数量；名称与已有物品相同时关联补货。 */
export const quickDraft = (text: string, items: InventoryItem[]): PurchaseDraft | null => {
  const { name, quantity } = parseNameQuantity(text);
  if (!name) return null;
  const item = matchItem(items, name);
  if (item) return { ...restockDraft(item, quantity ?? 1), name: item.name };
  return { name, quantity: quantity ?? 1, unit: "" };
};

/** 还没入库的：没买到的与已买到待入库的。 */
export const pendingOf = (purchases: InventoryPurchase[]) => purchases.filter(p => p.status === "pending");

/** 还没买到的。 */
export const toBuyOf = (purchases: InventoryPurchase[]) => pendingOf(purchases).filter(p => !p.boughtAt);

/** 家庭待办勾了完成、待入库的（v3.2.28），先买到的在前。 */
export const boughtOf = (purchases: InventoryPurchase[]) =>
  pendingOf(purchases)
    .filter(p => p.boughtAt)
    .sort((a, b) => a.boughtAt!.localeCompare(b.boughtAt!) || a.createdAt.localeCompare(b.createdAt));

export const receivedOf = (purchases: InventoryPurchase[]) =>
  purchases
    .filter(p => p.status === "received")
    .sort(
      (a, b) =>
        (b.purchaseDate ?? "").localeCompare(a.purchaseDate ?? "") || (b.receivedAt ?? "").localeCompare(a.receivedAt ?? "")
    );

/** 有待购买采购项的物品 ID。 */
export const pendingItemIds = (purchases: InventoryPurchase[]) =>
  new Set(pendingOf(purchases).flatMap(p => (p.itemId ? [p.itemId] : [])));

const round2 = (value: number) => Math.round(value * 100) / 100;

/** 预计金额：预计单价 × 数量（没填单价为 null）。 */
export const estimatedTotal = (p: Pick<InventoryPurchase, "estPrice" | "quantity">) =>
  p.estPrice === null || p.estPrice === undefined ? null : round2(p.estPrice * p.quantity);

export const moneyText = (value: number) => `¥${formatQuantity(round2(value))}`;

export interface PurchaseStats {
  /** 还没买到的项数。 */
  pending: number;
  /** 待购买的预计合计（没填单价的不计）。 */
  estimated: number;
  /** 本月（按购买日期）已入库的实付合计。 */
  monthSpent: number;
}

export const purchaseStats = (purchases: InventoryPurchase[], today: string): PurchaseStats => {
  const month = today.slice(0, 7);
  let pending = 0;
  let estimated = 0;
  let monthSpent = 0;
  for (const p of purchases) {
    if (p.status === "pending") {
      if (p.boughtAt) continue;
      pending += 1;
      estimated += estimatedTotal(p) ?? 0;
    } else if (p.purchaseDate?.startsWith(month)) {
      monthSpent += p.paidAmount ?? 0;
    }
  }
  return { pending, estimated: round2(estimated), monthSpent: round2(monthSpent) };
};

export interface PurchaseGroup {
  key: string;
  label: string;
  purchases: InventoryPurchase[];
}

/** 待购买分组：按分类（未分类在最后）或渠道（未填在最后）；组内先按希望日期，再按添加顺序。 */
export const groupPending = (
  pending: InventoryPurchase[],
  by: PurchaseGroupBy,
  categoryName: (id: string | null) => string,
  categoryOrder: (id: string | null) => number
): PurchaseGroup[] => {
  const groups = new Map<string, PurchaseGroup>();
  for (const p of pending) {
    const key = by === "category" ? (p.categoryId ?? "") : p.channel.trim();
    const label = by === "category" ? (p.categoryId ? categoryName(p.categoryId) : "未分类") : key || "未填渠道";
    const group = groups.get(key) ?? { key, label, purchases: [] };
    group.purchases.push(p);
    groups.set(key, group);
  }
  const list = [...groups.values()];
  list.forEach(group =>
    group.purchases.sort(
      (a, b) => (a.needBy ?? "9999").localeCompare(b.needBy ?? "9999") || a.createdAt.localeCompare(b.createdAt)
    )
  );
  return list.sort((a, b) => {
    if (!a.key !== !b.key) return a.key ? -1 : 1;
    if (by === "category") return categoryOrder(a.key || null) - categoryOrder(b.key || null);
    return a.label.localeCompare(b.label, "zh-CN");
  });
};

export interface MonthGroup {
  month: string;
  label: string;
  total: number;
  purchases: InventoryPurchase[];
}

/** 已入库按月（购买日期）分组，新的在前。 */
export const groupByMonth = (received: InventoryPurchase[]): MonthGroup[] => {
  const groups = new Map<string, MonthGroup>();
  for (const p of receivedOf(received)) {
    const month = (p.purchaseDate ?? p.receivedAt ?? "").slice(0, 7);
    const group = groups.get(month) ?? {
      month,
      label: month ? `${Number(month.slice(0, 4))} 年 ${Number(month.slice(5, 7))} 月` : "日期未知",
      total: 0,
      purchases: []
    };
    group.purchases.push(p);
    group.total = round2(group.total + (p.paidAmount ?? 0));
    groups.set(month, group);
  }
  return [...groups.values()];
};

/** 希望买到的日期的提示文字与是否已过。 */
export const needByText = (needBy: string | null, today: string) => {
  if (!needBy) return null;
  const days = daysBetween(today, needBy);
  if (days < 0) return { text: `已过 ${-days} 天`, late: true };
  if (days === 0) return { text: "今天要买", late: false };
  if (days === 1) return { text: "明天前", late: false };
  return { text: `${needBy.slice(5).replace("-", "/")} 前`, late: false };
};

/** 入库默认位置：补货为物品现在的位置（物品还在时），否则为计划位置。 */
export const defaultReceiveLocation = (p: InventoryPurchase, items: Map<string, InventoryItem>) => {
  const item = p.itemId ? items.get(p.itemId) : undefined;
  return item ? item.locationId : p.locationId;
};

/** 入库后的去向说明。 */
export const receiveTarget = (p: InventoryPurchase, items: Map<string, InventoryItem>) => {
  const item = p.itemId ? items.get(p.itemId) : undefined;
  return item ? { merge: true, item } : { merge: false, item: null };
};

/** 单价（实付 ÷ 数量），两位小数。 */
export const unitPrice = (paid: number | null, quantity: number) =>
  paid === null || !(quantity > 0) ? null : round2(paid / quantity);

/** 这件物品的采购记录（已入库，新的在前）。 */
export const itemHistory = (purchases: InventoryPurchase[], itemId: string) =>
  receivedOf(purchases.filter(p => p.receivedItemId === itemId || p.itemId === itemId));

/** 库存不足、还没有待购买采购项的物品（提醒页“加入采购清单”）。 */
export const restockCandidates = (items: InventoryItem[], purchases: InventoryPurchase[]) => {
  const pending = pendingItemIds(purchases);
  return items.filter(item => !INACTIVE_STATUSES.includes(item.status) && isLowStock(item) && !pending.has(item.id));
};

// ---------- 发到家庭待办（v3.2.28） ----------

/** 可以发到家庭待办的：还没买到、也不在别的家庭待办里。 */
export const sendableOf = (purchases: InventoryPurchase[]) => toBuyOf(purchases).filter(p => !p.familyEntryId);

/** 发送时默认的日期：最早的希望日期，已经过去的不算。 */
export const defaultTodoDate = (purchases: InventoryPurchase[], today: string) =>
  purchases.flatMap(p => (p.needBy && p.needBy >= today ? [p.needBy] : [])).sort()[0] ?? "";

/** 发送时默认由谁去买：每一项都指定了人时为这些人，否则为谁都可以。 */
export const defaultTodoUsers = (purchases: InventoryPurchase[], members: readonly string[]) => {
  if (!purchases.length || purchases.some(p => !p.assigneeUserId)) return [];
  const chosen = new Set(purchases.map(p => p.assigneeUserId));
  return members.filter(id => chosen.has(id));
};

/** 名称摘要，如“牛奶、鸡蛋 等 5 项”。 */
export const purchaseNames = (purchases: InventoryPurchase[], limit = 3) => {
  const names = purchases.slice(0, limit).map(p => p.name).join("、");
  return purchases.length > limit ? `${names} 等 ${purchases.length} 项` : names;
};
