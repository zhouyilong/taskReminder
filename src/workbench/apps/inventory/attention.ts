// 物品管理在“今天”页的“需要关注”（v3.2.26），纯函数：只保留可能用到的行，并由数据得到条目。
import { ATTENTION_RANK, type AttentionItem } from "../../attention";
import { daysBetween, INACTIVE_STATUSES, pathText, reminderGroups, reminderState, todoTitle, type ReminderEntry } from "./logic";
import { needByText, pendingItemIds } from "./purchase";
import type { InventoryInvite, InventoryItem, InventoryLocation, InventoryPurchase, InventorySnapshot, InventorySpace } from "./types";

/** “今天”页只提前 7 天（应用内的提醒页为 30 天）。 */
export const ATTENTION_DAYS = 7;

/** 一个空间里可能需要关注的数据。 */
export interface AttentionSpace {
  space: InventorySpace;
  seq: number;
  items: InventoryItem[];
  purchases: InventoryPurchase[];
  /** 位置只用于“加入待办”的说明。 */
  locations: InventoryLocation[];
}

const relevantItem = (item: InventoryItem) =>
  !item.deletedAt &&
  !INACTIVE_STATUSES.includes(item.status) &&
  Boolean(item.expireDate || item.warrantyUntil || item.minQuantity != null || item.status === "lent");
const relevantPurchase = (purchase: InventoryPurchase) => !purchase.deletedAt && purchase.status === "pending";

/** 先按 ID 去掉旧行再判断新行：到期日被清除、已入库的会随之消失。 */
const merge = <T extends { id: string }>(rows: T[], changed: T[] | undefined, keep: (row: T) => boolean) => {
  if (!changed?.length) return rows;
  const ids = new Set(changed.map(row => row.id));
  return [...rows.filter(row => !ids.has(row.id)), ...changed.filter(keep)];
};

export const attentionSpace = (snapshot: InventorySnapshot): AttentionSpace => ({
  space: snapshot.space,
  seq: snapshot.seq,
  items: snapshot.items.filter(relevantItem),
  purchases: (snapshot.purchases ?? []).filter(relevantPurchase),
  locations: snapshot.locations.filter(location => !location.deletedAt)
});

export const mergeAttentionSpace = (data: AttentionSpace, changes: InventorySnapshot): AttentionSpace => ({
  space: changes.space,
  seq: Math.max(data.seq, changes.seq),
  items: merge(data.items, changes.items, relevantItem),
  purchases: merge(data.purchases, changes.purchases, relevantPurchase),
  locations: merge(data.locations, changes.locations, location => !location.deletedAt)
});

const mine = (owner: string | null | undefined, userId: string) => !owner || owner === userId;

const spaceItems = (data: AttentionSpace, userId: string, today: string): AttentionItem[] => {
  const { space } = data;
  const note = space.kind === "family" ? space.name : "";
  const byId = new Map(data.locations.map(location => [location.id, location]));
  const groups = reminderGroups(data.items.filter(item => mine(item.ownerUserId, userId)), today, ATTENTION_DAYS);
  const buying = pendingItemIds(data.purchases);

  const dated = (entry: ReminderEntry): AttentionItem => {
    const days = entry.days ?? 0;
    const date = entry.date ?? today;
    return {
      key: `inventory:${entry.kind}:${entry.item.id}`,
      app: "inventory",
      title: entry.kind === "lent" && entry.item.lentTo ? `${entry.item.name}（借给 ${entry.item.lentTo}）` : entry.item.name,
      note,
      status: reminderState(entry),
      tone: days < 0 ? "danger" : "warning",
      rank: days < 0 ? ATTENTION_RANK.overdue : days === 0 ? ATTENTION_RANK.today : ATTENTION_RANK.soon,
      date,
      todo: {
        itemId: entry.item.id,
        kind: entry.kind,
        date,
        title: todoTitle(entry),
        content: `位置：${pathText(byId, entry.item.locationId)}`
      },
      target: { app: "inventory", spaceId: space.id, view: "reminders", itemId: entry.item.id }
    };
  };

  const result = [
    ...groups.expired,
    ...groups.soon,
    ...groups.warranty,
    // 没约定归还日期、还没到日子的不提。
    ...groups.lent.filter(entry => entry.days !== null && entry.days <= 0)
  ].map(dated);

  for (const { item } of groups.lowStock) {
    if (buying.has(item.id)) continue;
    result.push({
      key: `inventory:lowstock:${item.id}`,
      app: "inventory",
      title: item.name,
      note,
      status: `库存不足 · ${reminderState({ item, kind: "lowstock", date: null, days: null })}`,
      tone: "warning",
      rank: ATTENTION_RANK.stock,
      date: null,
      todo: null,
      target: { app: "inventory", spaceId: space.id, view: "reminders", itemId: item.id }
    });
  }

  const due = data.purchases
    // 已发到家庭待办的由家庭日历提醒，已买到的等入库（v3.2.28）。
    .filter(purchase => !purchase.familyEntryId && !purchase.boughtAt)
    .filter(purchase => purchase.needBy && purchase.needBy <= today && mine(purchase.assigneeUserId, userId))
    .sort((a, b) => a.needBy!.localeCompare(b.needBy!));
  if (due.length) {
    const earliest = due[0].needBy!;
    const overdue = daysBetween(today, earliest) < 0;
    result.push({
      key: `inventory:purchase:${space.id}`,
      app: "inventory",
      title: due.length === 1 ? `该买 ${due[0].name} 了` : `${due.length} 件东西该买了：${due.slice(0, 3).map(p => p.name).join("、")}${due.length > 3 ? "…" : ""}`,
      note,
      status: needByText(earliest, today)!.text,
      tone: overdue ? "danger" : "warning",
      rank: overdue ? ATTENTION_RANK.overdue : ATTENTION_RANK.today,
      // 用最晚的一天：之后又有到日子的，忽略过也会重新出现。
      date: due[due.length - 1].needBy,
      todo: null,
      target: { app: "inventory", spaceId: space.id, view: "purchases" }
    });
  }
  return result;
};

export const inventoryAttention = (
  spaces: readonly AttentionSpace[],
  invites: readonly InventoryInvite[],
  userId: string,
  today: string
): AttentionItem[] => [
  ...invites.map(
    (invite): AttentionItem => ({
      key: `inventory:invite:${invite.id}`,
      app: "inventory",
      title: `${invite.inviterName} 邀请你加入家庭“${invite.spaceName}”`,
      note: "",
      status: "待处理",
      tone: "info",
      rank: ATTENTION_RANK.invite,
      date: null,
      todo: null,
      target: null
    })
  ),
  ...spaces.flatMap(data => spaceItems(data, userId, today))
];
