// “今天”页“需要关注”（v3.2.26）：条目类型、排序、忽略与截取，纯函数。
// 各应用在 `apps/<key>/attention.ts` 里由数据得到条目，在 `registry.ts` 的 `WORKBENCH_ATTENTION` 登记数据来源；
// 调度、缓存时机与角标在 `composables/useAttention.ts`。
import type { TodoKind } from "./apps/inventory/types";

/** 展示顺序：数字小的在前。 */
export const ATTENTION_RANK = { invite: 0, overdue: 1, assigned: 1.5, today: 2, soon: 3, stock: 4, reading: 5 } as const;

export type AttentionTone = "danger" | "warning" | "info";

/** 打开应用后要到达的位置。 */
export type WorkbenchTarget =
  | { app: "inventory"; spaceId: string; view: "reminders" | "purchases" | "browse"; itemId?: string }
  | { app: "reading"; readerId: string; tab: "overview" | "plans" }
  /** 家庭日历（v3.2.27）：`date` 为日历要显示的那天，`entryId` 要打开的内容，`add` 直接打开新增框。 */
  | { app: "family"; spaceId?: string; page: "calendar" | "todos"; date?: string; entryId?: string; occurrence?: string; add?: boolean };

export interface AttentionTodo {
  itemId: string;
  kind: TodoKind;
  date: string;
  title: string;
  content: string;
}

export interface AttentionItem {
  /** 应用 + 条目，不含日期；与 `date` 一起决定“不再显示这条”是否仍有效。 */
  key: string;
  app: string;
  title: string;
  /** 来自哪里（家庭空间名），没有时为空。 */
  note: string;
  status: string;
  tone: AttentionTone;
  rank: number;
  date: string | null;
  /** 可以“加入待办”的内容，没有时不提供。 */
  todo: AttentionTodo | null;
  /** 打开应用后到达的位置；为空时只打开应用。 */
  target: WorkbenchTarget | null;
  /** 点开看过就不再显示（v3.2.27）。 */
  dismissOnOpen?: boolean;
}

/** 数据来源：每个账号一个实例，切换账号时丢弃并新建。 */
export interface AttentionSource {
  /** 读本机缓存（启动时先显示上次的数据）。 */
  restore: () => Promise<void>;
  /** 从服务端核对；`ids` 为只刷新的空间或读者，省略时核对全部。网络不通时保留现有数据。 */
  refresh: (ids?: string[]) => Promise<void>;
  /** 数据有改动时回调要刷新的 ID，`null` 为全部。 */
  listen: (handler: (id: string | null) => void) => Promise<() => void>;
  items: (today: string) => AttentionItem[];
  state: () => AttentionSourceState;
  dispose: () => void;
}

export interface AttentionSourceState {
  /** 最近一次核对是否连上了服务端。 */
  online: boolean;
  /** 最近一次成功核对的时间（ISO）；没有数据时为空。 */
  syncedAt: string;
}

export const sortAttention = (items: readonly AttentionItem[]) =>
  [...items].sort(
    (a, b) =>
      a.rank - b.rank || (a.date ?? "9999").localeCompare(b.date ?? "9999") || a.title.localeCompare(b.title, "zh-CN")
  );

/** 忽略记录：条目键 → 忽略时的日期（没有日期的为空字符串）。日期变了就重新显示。 */
export type IgnoredAttention = Record<string, string>;

export const isIgnored = (item: Pick<AttentionItem, "key" | "date">, ignored: IgnoredAttention) =>
  ignored[item.key] === (item.date ?? "");

export const ignoreAttention = (ignored: IgnoredAttention, item: Pick<AttentionItem, "key" | "date">): IgnoredAttention => ({
  ...ignored,
  [item.key]: item.date ?? ""
});

/** 去掉已经不存在的条目的忽略记录（如库存补足），下次再出现时照常显示。只处理 `app` 自己的。 */
export const pruneIgnored = (ignored: IgnoredAttention, app: string, items: readonly AttentionItem[]): IgnoredAttention => {
  const keys = new Set(items.map(item => item.key));
  return Object.fromEntries(Object.entries(ignored).filter(([key]) => !key.startsWith(`${app}:`) || keys.has(key)));
};

export const parseIgnored = (raw: unknown): IgnoredAttention =>
  raw && typeof raw === "object" && !Array.isArray(raw)
    ? Object.fromEntries(Object.entries(raw).filter((entry): entry is [string, string] => typeof entry[1] === "string"))
    : {};

/** 待办状态：`none` 没加过、`active` 未完成、`done` 已完成或已删除。 */
export type TodoState = "none" | "active" | "done";

export const todoStateKey = (todo: Pick<AttentionTodo, "itemId" | "kind" | "date">) => `${todo.itemId}:${todo.kind}:${todo.date}`;

/** 已有未完成待办的不再显示；还没查到状态的先不显示，避免闪一下。 */
export const visibleAttention = (
  items: readonly AttentionItem[],
  ignored: IgnoredAttention,
  todoStates: Readonly<Record<string, TodoState>>
) =>
  sortAttention(
    items.filter(item => {
      if (isIgnored(item, ignored)) return false;
      if (!item.todo) return true;
      const state = todoStates[todoStateKey(item.todo)];
      return state === "none" || state === "done";
    })
  );

/** 没展开时最多显示的条数。 */
export const ATTENTION_LIMIT = 5;
