// 家庭日历的界面状态与操作（v3.2.27）：当前页面、筛选、弹窗、提示条、右键菜单，以及带撤销的删除、完成与改期。
import { computed, reactive } from "vue";
import { appStorage, copyText, FamilyApiError, useContextMenu } from "../../sdk";
import type { ContextMenuItem } from "../../../composables/useContextMenu";
import {
  completeEntry,
  deleteEntry,
  entryOf,
  errorText,
  loadSpaces,
  newId,
  readonly,
  restoreEntry,
  splitEntry,
  today,
  updateEntry
} from "./store";
import { draftOf, emptyDraft, moveTimes, occurrenceTimes, ONCE, timesPatch, type EntryDraft } from "./logic";
import type { DeleteScope, EntryKind, EntryPatch, FamilyEntry } from "./types";

export type Page = "calendar" | "todos" | "activity" | "people";
export const PAGES: Array<{ key: Page; label: string }> = [
  { key: "calendar", label: "日历" },
  { key: "todos", label: "待办" },
  { key: "activity", label: "动态" },
  { key: "people", label: "家人" }
];

const storage = appStorage("family");

/** 操作的是哪条内容的哪一次。 */
export interface Target {
  entry: FamilyEntry;
  occurrence: string;
  /** 这一次的起止日期；没有日期的待办为空。 */
  startDate: string | null;
  endDate: string | null;
}

export const ui = reactive({
  page: storage.get<Page>("page", "calendar"),
  /** 只看某位家人的；为空时不筛选。 */
  person: "",
  /** 日历上选中的那天，以及要显示的月 / 周里的一天。 */
  selected: "",
  mineOnly: storage.get<boolean>("mineOnly", false),
  editor: { open: false, entry: null as FamilyEntry | null, occurrence: ONCE, draft: null as EntryDraft | null, series: false },
  quickEdit: { open: false, mode: "when" as "when" | "people", target: null as Target | null },
  remove: { open: false, target: null as Target | null },
  trash: false,
  confirm: { open: false, title: "", message: "", resolve: null as null | ((ok: boolean) => void) },
  toast: null as null | { text: string; tone: "ok" | "error"; action: { label: string; run: () => void } | null }
});

export const setPage = (page: Page) => {
  ui.page = page;
  storage.set("page", page);
};
export const setMineOnly = (value: boolean) => {
  ui.mineOnly = value;
  storage.set("mineOnly", value);
};
export const matchesPerson = (entry: FamilyEntry) => !ui.person || entry.people.includes(ui.person);
export const selectedDay = computed(() => ui.selected || today.value);

// ---------- 提示与确认 ----------

let toastTimer: ReturnType<typeof setTimeout> | null = null;
export const toast = (text: string, tone: "ok" | "error" = "ok", action: { label: string; run: () => void } | null = null) => {
  if (toastTimer) clearTimeout(toastTimer);
  ui.toast = { text, tone, action };
  toastTimer = setTimeout(() => (ui.toast = null), action ? 8000 : tone === "error" ? 4000 : 2600);
};
export const closeToast = () => {
  if (toastTimer) clearTimeout(toastTimer);
  ui.toast = null;
};

/** 执行写操作：成功提示 `okText`，失败提示错误。返回结果，失败时为 null。 */
export const run = async <T>(task: () => Promise<T>, okText?: string): Promise<T | null> => {
  try {
    const result = await task();
    if (okText) toast(okText);
    return result ?? (true as T);
  } catch (error) {
    toast(errorText(error), "error");
    return null;
  }
};

/** 确认框：可能在独立窗口里运行，不依赖主窗口的全局弹窗。 */
export const askConfirm = (title: string, message: string) =>
  new Promise<boolean>(resolve => {
    ui.confirm.resolve?.(false);
    ui.confirm = { open: true, title, message, resolve };
  });
export const answerConfirm = (ok: boolean) => {
  const { resolve } = ui.confirm;
  ui.confirm = { open: false, title: "", message: "", resolve: null };
  resolve?.(ok);
};

// ---------- 新增与编辑 ----------

export const openNew = (kind: EntryKind = "event", date = "", draft: EntryDraft | null = null) => {
  const next = draft ?? emptyDraft(kind, date || (kind === "event" ? selectedDay.value : ""));
  ui.editor = { open: true, entry: null, occurrence: ONCE, draft: next, series: true };
};

/** 打开编辑框；重复内容先选“只改这一次”。 */
export const openEntry = (target: Target) => {
  ui.editor = { open: true, entry: target.entry, occurrence: target.occurrence, draft: null, series: !target.entry.rule };
};

export const duplicate = (target: Target) => {
  const single = target.startDate ? { startDate: target.startDate, endDate: target.endDate ?? target.startDate } : null;
  openNew(target.entry.kind, "", draftOf(target.entry, target.entry.rule ? single : null));
};

// ---------- 完成、删除、改期 ----------

export const toggleDone = async (target: Pick<Target, "entry" | "occurrence">, done: boolean) => {
  const { entry, occurrence } = target;
  const ok = await run(() => completeEntry(entry.id, occurrence, done));
  if (ok && done) {
    toast(`已完成“${entry.title}”`, "ok", { label: "撤销", run: () => void run(() => completeEntry(entry.id, occurrence, false), "已取消完成") });
  }
};

export const askRemove = (target: Target) => {
  if (target.entry.rule) ui.remove = { open: true, target };
  else void remove(target, "all");
};

export const remove = async (target: Target, scope: DeleteScope) => {
  const { entry, occurrence } = target;
  const rule = entry.rule;
  const result = await run(() => deleteEntry(entry.id, scope, scope === "all" ? null : occurrence));
  if (!result) return;
  // 从第一次起“这次及以后”等于删除整条，以返回的结果为准。
  const gone = result.entries.some(item => item.id === entry.id && item.deletedAt);
  const undo =
    gone || scope === "all"
      ? () => restoreEntry(entry.id)
      : scope === "one"
        ? () => restoreEntry(entry.id, occurrence)
        : () => updateEntry(entry.id, { rule });
  toast(gone || scope === "all" ? "已删除，30 天内可在“最近删除”恢复" : "已删除", "ok", {
    label: "撤销",
    run: () => void run(undo, "已恢复")
  });
};

/** 改一次内容：重复的拿出来单独改，不重复的直接改。 */
export const patchOne = (target: Target, patch: EntryPatch) =>
  target.entry.rule ? splitEntry(target.entry.id, target.occurrence, newId(), patch) : updateEntry(target.entry.id, patch);

/** 拖到另一天（或周视图的某个时段）。`days` 为移动的天数。 */
export const moveTarget = async (target: Target, days: number, hour?: number | null) => {
  const before = occurrenceTimes(target.entry, target.startDate, target.endDate);
  const patch = timesPatch(before, moveTimes(before, days, hour));
  if (!Object.keys(patch).length) return;
  await run(() => patchOne(target, patch), target.entry.rule ? "已改期（只改这一次）" : "已改期");
};

// ---------- 右键菜单 ----------

export const openMenu = (event: MouseEvent, target: Target, done: boolean) => {
  const items: ContextMenuItem[] = [];
  if (!readonly.value) {
    if (target.entry.kind === "todo") {
      items.push({ label: done ? "取消完成" : "完成", action: () => void toggleDone(target, !done) });
    }
    items.push(
      { label: "编辑…", action: () => openEntry(target) },
      { label: "改期…", action: () => (ui.quickEdit = { open: true, mode: "when", target }) },
      { label: "改相关的人…", action: () => (ui.quickEdit = { open: true, mode: "people", target }) },
      { label: "复制…", action: () => duplicate(target) }
    );
  } else {
    items.push({ label: "查看", action: () => openEntry(target) });
  }
  items.push({ label: "复制标题", action: () => void copyText(target.entry.title).then(() => toast("已复制标题")) });
  if (!readonly.value) items.push({ label: "删除", danger: true, action: () => askRemove(target) });
  useContextMenu().showContextMenu(event, items);
};

/** 备注冲突（409）里带回的当前内容。 */
export const conflictEntry = (error: unknown): FamilyEntry | null => {
  if (!(error instanceof FamilyApiError) || error.status !== 409) return null;
  const body = error.body as { code?: string; entry?: FamilyEntry } | null;
  return body?.code === "NOTE_CONFLICT" && body.entry ? body.entry : null;
};

/** 应用设置、提示里要用到的“找到内容的最新版本”。 */
export const latest = (entry: FamilyEntry) => entryOf(entry.id) ?? entry;

/** 邀请、家庭列表在物品管理里改动后回来时刷新。 */
export const onFocus = () => void loadSpaces();
