// 家庭便签（v3.2.27）：便签集合里的家庭待办、“便签”页的行，以及便签窗口的编辑与冲突处理。
import { reactive } from "vue";
import { toLocalDateTimeString } from "./format";
import { formatTempTime } from "./recurring";
import type { TodoTone } from "./todoSticky";
import type { StickyNoteSummary } from "./types";
import { dayText, ymd } from "./workbench/apps/family/logic";
import type { FamilyMutation, FamilyStickyNote, FamilyStickyRow, FamilyTodoCard } from "./workbench/apps/family/types";

type Dated = Pick<FamilyTodoCard, "date" | "time" | "overdue">;

/** “今天 20:00”“12月25日”；没有日期时为空。 */
export const familyStickyWhen = (item: Dated, now = new Date()) => {
  if (!item.date) return "";
  return item.time ? formatTempTime(`${item.date}T${item.time}:00`, now) : dayText(item.date, ymd(now));
};

export const familyStickyTone = (item: Dated, now = new Date()): TodoTone => {
  if (!item.date) return "none";
  if (item.overdue) return "overdue";
  return item.date <= ymd(now) ? "today" : "later";
};

export const familyTodoKey = (item: Pick<FamilyTodoCard, "entryId" | "occurrence">) => `${item.entryId}|${item.occurrence}`;

/** 换成“便签”页的一行，与普通便签一起搜索、筛选、排序。 */
export const familyStickySummary = (row: FamilyStickyRow): StickyNoteSummary => ({
  taskId: row.entryId,
  title: row.title,
  noteType: "TASK",
  content: row.note,
  posX: 0,
  posY: 0,
  width: 0,
  height: 0,
  isOpen: row.isOpen,
  isPinned: false,
  createdAt: toLocalDateTimeString(new Date(row.createdAt)),
  updatedAt: toLocalDateTimeString(new Date(row.updatedAt)),
  color: row.stickyColor,
  visible: row.visible,
  family: { spaceId: row.spaceId, spaceName: row.spaceName, occurrence: row.occurrence, date: row.date }
});

// ---------- 便签窗口 ----------

export interface StickyConflict {
  /** 对方的名称；还不知道时为空。 */
  by: string;
  note: string;
  noteRev: number;
}

export interface StickyPatch {
  title?: string;
  note?: string;
  noteRev?: number;
}

export interface StickySessionDeps {
  load: (occurrence: string | null) => Promise<FamilyStickyNote | null>;
  save: (note: FamilyStickyNote, patch: StickyPatch) => Promise<FamilyMutation>;
  /** 备注冲突时返回服务端的当前内容，其他错误返回 null。 */
  conflictOf: (error: unknown) => { note: string; noteRev: number } | null;
  copy: (text: string) => Promise<boolean>;
}

/** 服务端会去掉末尾空白，比较时不计。 */
const sameText = (a: string, b: string) => a.trimEnd() === b.trimEnd();

/**
 * 便签窗口的标题与备注：没有未保存的改动时跟着别人的改动走；有改动而对方先保存了时保留自己的文字，
 * 由用户选择用谁的。读取与保存排队进行，自己保存引起的刷新不会被当成冲突。
 */
export const createStickySession = (deps: StickySessionDeps) => {
  const state = reactive({
    note: null as FamilyStickyNote | null,
    title: "",
    content: "",
    conflict: null as StickyConflict | null,
    /** 这一次已经做完，或内容不在了（被删除、自己退出家庭）。 */
    ended: "" as "" | "done" | "gone",
    failed: false
  });
  const base = { title: "", content: "", noteRev: -1 };
  let occurrence: string | null = null;
  let queue: Promise<unknown> = Promise.resolve();
  const enqueue = <T>(run: () => Promise<T>): Promise<T> => {
    const next = queue.then(run, run);
    queue = next.catch(() => undefined);
    return next;
  };

  const titleChanged = () => Boolean(state.title.trim()) && state.title.trim() !== base.title;
  const contentChanged = () => !sameText(state.content, base.content);
  const dirty = () => titleChanged() || contentChanged();

  const merge = (row: FamilyStickyNote) => {
    const first = !state.note;
    state.note = row;
    if (first || !titleChanged()) state.title = row.title;
    base.title = row.title;
    if (row.noteRev !== base.noteRev) {
      if (first || !contentChanged() || sameText(state.content, row.note)) {
        if (first || !sameText(state.content, row.note)) state.content = row.note;
        Object.assign(base, { content: row.note, noteRev: row.noteRev });
        state.conflict = null;
      } else {
        state.conflict = { by: row.updatedBy, note: row.note, noteRev: row.noteRev };
      }
    }
    occurrence ??= row.occurrence;
    if (row.done || !row.occurrence) {
      state.ended = "done";
    } else {
      // 重复的到了新的一次：便签换成现在这一次。
      occurrence = row.occurrence;
      state.ended = "";
    }
  };

  const refresh = () =>
    enqueue(async () => {
      const row = await deps.load(occurrence);
      if (row) merge(row);
      else state.ended = "gone";
    });

  /** 再次打开时从现在要做的那一次重新开始。 */
  const reopen = () => {
    occurrence = null;
    state.ended = "";
    return refresh();
  };

  const saveNow = async (): Promise<boolean> => {
    if (!state.title.trim()) state.title = base.title;
    if (!state.note || !dirty()) {
      state.failed = false;
      return true;
    }
    if (state.conflict || state.ended === "gone") return false;
    const sent = { title: state.title.trim(), content: state.content };
    const patch: StickyPatch = {
      ...(titleChanged() ? { title: sent.title } : {}),
      ...(contentChanged() ? { note: sent.content, noteRev: base.noteRev } : {})
    };
    try {
      const result = await deps.save(state.note, patch);
      const saved = result.entries.find(entry => entry.id === state.note?.entryId);
      base.title = sent.title;
      if (patch.note !== undefined) {
        Object.assign(base, { content: sent.content, noteRev: saved?.noteRev ?? base.noteRev + 1 });
      }
      state.failed = false;
      return true;
    } catch (error) {
      const theirs = deps.conflictOf(error);
      if (!theirs) {
        state.failed = true;
        throw error;
      }
      if (sameText(theirs.note, sent.content)) {
        // 上次其实已经保存成功，只是没收到结果。
        Object.assign(base, { content: theirs.note, noteRev: theirs.noteRev });
        return saveNow();
      }
      state.conflict = { by: "", ...theirs };
      return false;
    }
  };
  const save = () => enqueue(saveNow);

  const useMine = () => {
    const theirs = state.conflict;
    if (!theirs) return Promise.resolve(true);
    Object.assign(base, { content: theirs.note, noteRev: theirs.noteRev });
    state.conflict = null;
    return save();
  };

  /** 换成对方的内容；自己的文字先放进剪贴板，放不进去时不换。 */
  const useTheirs = async () => {
    const theirs = state.conflict;
    if (!theirs || !(await deps.copy(state.content))) return false;
    state.content = theirs.note;
    Object.assign(base, { content: theirs.note, noteRev: theirs.noteRev });
    state.conflict = null;
    return true;
  };

  return { state, dirty, refresh, reopen, save, useMine, useTheirs };
};
