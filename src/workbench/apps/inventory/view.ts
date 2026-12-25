// 物品管理的界面状态（v3.2.9）：当前视图、选中、筛选、弹窗与提示，以及由数据派生的查找表。
import { computed, reactive } from "vue";
import { appStorage, inventory, openAppWindow, openStickyNote } from "../../sdk";
import {
  childrenMap,
  locationCounts,
  memberName,
  newId,
  pathText,
  reminderCount,
  reminderGroups,
  todayString,
  todoTitle,
  type ItemFilter,
  type ReminderEntry,
  type SortKey
} from "./logic";
import { boughtOf, pendingItemIds, pendingOf, restockDraft, toBuyOf, type PurchaseGroupBy } from "./purchase";
import { errorText, useInventoryStore } from "./store";
import type { InventoryItem, InventoryLocation, InventoryPhoto, InventoryPurchase, PurchaseDraft } from "./types";

export type View = "overview" | "browse" | "purchases" | "reminders" | "activity" | "trash" | "family";

const storage = appStorage("inventory");
const store = useInventoryStore();

export const ui = reactive({
  view: "browse" as View,
  /** 浏览的位置：`null` 为全部物品，`UNPLACED` 为未放置。 */
  locationId: null as string | null,
  query: "",
  detailId: "",
  selection: [] as string[],
  expanded: storage.get<string[]>("expanded", []),
  viewMode: storage.get<"grid" | "list">("viewMode", "grid"),
  sort: storage.get<SortKey>("sort", "updated"),
  filter: { categoryId: null, owner: "all", showInactive: false, includeChildren: false } as ItemFilter,
  toast: null as null | { text: string; tone: "ok" | "error"; actionLabel?: string; action?: () => void },
  editor: { open: false, item: null as InventoryItem | null, locationId: null as string | null },
  mover: { open: false, ids: [] as string[] },
  locationEditor: {
    open: false,
    location: null as InventoryLocation | null,
    parentId: null as string | null
  },
  createFamily: false,
  categories: false,
  /** 正在查看的照片（v3.2.16）。 */
  photoViewer: null as null | { spaceId: string; name: string; photos: InventoryPhoto[]; initial: string; openedAt: number },
  /** 本次运行里已加入待办的提醒（键：物品 + 类型 + 日期）。 */
  todoDone: [] as string[],
  // ---- 采购（v3.2.24） ----
  purchaseTab: "pending" as "pending" | "received",
  purchaseGroup: storage.get<PurchaseGroupBy>("purchaseGroup", "category"),
  purchaseSelection: [] as string[],
  purchaseEditor: { open: false, purchase: null as InventoryPurchase | null, draft: null as PurchaseDraft | null },
  receiver: { open: false, ids: [] as string[] },
  /** 发到家庭待办（v3.2.28）。 */
  sender: { open: false, ids: [] as string[] }
});

export const persistUi = () => {
  storage.set("expanded", ui.expanded.slice(-300));
  storage.set("viewMode", ui.viewMode);
  storage.set("sort", ui.sort);
  storage.set("purchaseGroup", ui.purchaseGroup);
};

/** 用图片查看器打开一组照片，从第 `index` 张开始。 */
export const openPhotos = (name: string, photos: readonly InventoryPhoto[], index = 0) => {
  const spaceId = store.space.value?.id;
  const initial = photos[index]?.sha256;
  if (!spaceId || !initial) return;
  ui.photoViewer = { spaceId, name: name.trim() || "照片", photos: [...photos], initial, openedAt: Date.now() };
};

// ---------- 派生 ----------

const reminders = computed(() => reminderGroups(store.items.value, todayString()));

export const derived = {
  byId: computed(() => new Map(store.locations.value.map(l => [l.id, l]))),
  children: computed(() => childrenMap(store.locations.value)),
  categoriesById: computed(() => new Map(store.categories.value.map(c => [c.id, c]))),
  members: computed(() => new Map(store.members.value.map(m => [m.userId, memberName(m)]))),
  counts: computed(() => locationCounts(store.locations.value, store.items.value)),
  reminders: reminders,
  reminderCount: computed(() => reminderCount(reminders.value)),
  userId: computed(() => store.state.status?.userId ?? ""),
  isFamily: computed(() => store.space.value?.kind === "family"),
  isOwner: computed(() => store.space.value?.myRole === "owner"),
  itemsById: computed(() => new Map(store.items.value.map(i => [i.id, i]))),
  pendingPurchases: computed(() => pendingOf(store.purchases.value)),
  /** 还没买到的、已买到待入库的（v3.2.28）。 */
  toBuy: computed(() => toBuyOf(store.purchases.value)),
  bought: computed(() => boughtOf(store.purchases.value)),
  /** 有待购买采购项的物品。 */
  pendingItems: computed(() => pendingItemIds(store.purchases.value)),
  /** 显示采购入口：服务端支持，或本机缓存里已经有采购数据。 */
  purchaseEnabled: computed(() => store.state.purchase || store.purchases.value.length > 0),
  /** 可以把采购发到家庭待办（v3.2.28）：个人空间没有家庭待办。 */
  familyTodoEnabled: computed(() => store.state.purchaseFamily && store.space.value?.kind === "family")
};

export const ownerName = (id: string | null | undefined) => {
  if (!id) return "公共";
  if (id === derived.userId.value) return "我";
  return derived.members.value.get(id) ?? "已退出成员";
};

export const locationPath = (id: string | null | undefined) => pathText(derived.byId.value, id);

export const categoryName = (id: string | null | undefined) =>
  (id && derived.categoriesById.value.get(id)?.name) || "未分类";

export const searchContext = () => ({
  byId: derived.byId.value,
  categories: derived.categoriesById.value,
  children: derived.children.value,
  userId: derived.userId.value
});

// ---------- 提示与动作 ----------

let toastTimer: ReturnType<typeof setTimeout> | null = null;

export const toast = (text: string, tone: "ok" | "error" = "ok", action?: { label: string; run: () => void }) => {
  if (toastTimer) clearTimeout(toastTimer);
  ui.toast = { text, tone, actionLabel: action?.label, action: action?.run };
  toastTimer = setTimeout(() => (ui.toast = null), tone === "error" ? 6000 : 4000);
};

/** 执行写操作：成功时提示，失败时显示服务端原因；返回是否成功。 */
export const run = async (task: () => Promise<unknown>, success?: string) => {
  if (store.readonly.value) {
    toast("离线中，只能查看", "error");
    return false;
  }
  try {
    await task();
    if (success) toast(success);
    return true;
  } catch (error) {
    toast(errorText(error), "error");
    return false;
  }
};

export const todoKey = (entry: ReminderEntry) => `${entry.item.id}:${entry.kind}:${entry.date ?? ""}`;

/** “加入待办”：生成到本人的待办（同一物品同一日期只生成一次）。 */
export const addTodo = async (entry: ReminderEntry) => {
  try {
    const result = await inventory.createTodo({
      itemId: entry.item.id,
      kind: entry.kind,
      date: entry.date ?? todayString(),
      title: todoTitle(entry),
      content: `位置：${locationPath(entry.item.locationId)}`
    });
    ui.todoDone.push(todoKey(entry));
    toast(result.created ? `已加入待办 · 截止 ${result.dueAt.slice(5, 16)}` : "这条之前已经加入过待办", "ok", {
      label: "打开便签",
      run: () => void openStickyNote(result.taskId)
    });
  } catch (error) {
    toast(errorText(error), "error");
  }
};

// ---------- 导航 ----------

export const goto = (view: View) => {
  ui.view = view;
  ui.query = "";
  ui.selection = [];
  ui.purchaseSelection = [];
  // 概览、提醒等页面需要整块宽度：关闭详情（从这些页面点物品时再打开）。
  ui.detailId = "";
};

export const browse = (locationId: string | null) => {
  ui.view = "browse";
  ui.query = "";
  ui.locationId = locationId;
  ui.selection = [];
  // 展开到这个位置。
  let current = locationId ? derived.byId.value.get(locationId) : undefined;
  while (current?.parentId) {
    if (!ui.expanded.includes(current.parentId)) ui.expanded.push(current.parentId);
    current = derived.byId.value.get(current.parentId);
  }
  persistUi();
};

export const openDetail = (id: string) => {
  ui.detailId = id;
};

export const openEditor = (item: InventoryItem | null, locationId: string | null = null) => {
  ui.editor = { open: true, item, locationId };
};

export const openMover = (ids: string[]) => {
  if (ids.length) ui.mover = { open: true, ids: [...ids] };
};

export const openPurchaseEditor = (purchase: InventoryPurchase | null, draft: PurchaseDraft | null = null) => {
  ui.purchaseEditor = { open: true, purchase, draft };
};

export const openReceiver = (ids: string[]) => {
  if (ids.length) ui.receiver = { open: true, ids: [...ids] };
};

export const openSender = (ids: string[]) => {
  if (ids.length) ui.sender = { open: true, ids: [...ids] };
};

/** 打开家庭日历里的那条待办（v3.2.28）。 */
export const openFamilyTodo = (entryId: string) => {
  const spaceId = store.space.value?.id;
  if (spaceId) void openAppWindow("family", { app: "family", spaceId, page: "todos", entryId });
};

/** 把物品加入采购清单（补货）；已有待购买的跳过。返回加入的件数。 */
export const addRestock = async (items: InventoryItem[]) => {
  const todo = items.filter(item => !derived.pendingItems.value.has(item.id));
  if (!todo.length) {
    toast("已经在采购清单里了");
    return 0;
  }
  const ok = await run(async () => {
    for (const item of todo) {
      const draft = restockDraft(item);
      await store.createPurchase({ ...draft, id: newId(), name: draft.name ?? item.name });
    }
  });
  if (ok) {
    toast(todo.length === 1 ? `已把“${todo[0].name}”加入采购清单` : `已把 ${todo.length} 件物品加入采购清单`, "ok", {
      label: "查看",
      run: () => goto("purchases")
    });
  }
  return ok ? todo.length : 0;
};

export const openLocationEditor = (location: InventoryLocation | null, parentId: string | null = null) => {
  ui.locationEditor = { open: true, location, parentId };
};
