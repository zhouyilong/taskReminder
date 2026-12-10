// 待办清单便签（v2.2.4）：列表顺序、时间文案与输入框新建待办的解析（纯函数，测试在 todoSticky.spec.ts）。
// v2.2.5：拖拽调整顺序（与待办页“手动顺序”共用 sortOrder）、加急标识。
import { dueCountdown } from "./countdown";
import { resolveTaskReminder, taskAnchorTime } from "./due";
import { toLocalDateTimeString } from "./format";
import { parseQuickInput } from "./nlp";
import { buildRecurringPayload, formatTempTime, validateRecurringDraft } from "./recurring";
import { isTodo, priorityOf } from "./tasks";
import type { Task } from "./types";

export type TodoTone = "overdue" | "today" | "later" | "none";

export interface TodoStickyItem {
  task: Task;
  /** 待办标题（多行时只取第一行）。 */
  title: string;
  /** 截止时间或提醒时间的简短文案（今天 / 明天 / 月日 + 钟点）；没有时为空字符串。 */
  when: string;
  /** 截止时间的倒数（v3.2.0），如“还剩 5 天”“已逾期 2 天”；今天、明天到期的已在 when 中体现，为空。 */
  countdown: string;
  tone: TodoTone;
  /** 加急（v2.2.5）。 */
  urgent: boolean;
  /** 优先级 0–3（v3.2.7 起在清单中显示）。 */
  priority: number;
}

const hasOrder = (task: Task) => typeof task.sortOrder === "number" && Number.isFinite(task.sortOrder);

const firstLine = (value: string) => value.split(/\r?\n/).find(line => line.trim())?.trim() ?? "";

const toneOf = (anchor: string | null, now: Date): TodoTone => {
  if (!anchor) return "none";
  const nowText = toLocalDateTimeString(now);
  if (anchor < nowText) return "overdue";
  return anchor.slice(0, 10) === nowText.slice(0, 10) ? "today" : "later";
};

type Anchored = { task: Task; anchor: string | null };

/** 没有手动顺序时的默认顺序：有时间的按先后，没有时间的按优先级从高到低，相同时按创建时间。 */
const compareDefault = (a: Anchored, b: Anchored) => {
  if (a.anchor && b.anchor) return a.anchor.localeCompare(b.anchor) || a.task.createdAt.localeCompare(b.task.createdAt);
  if (a.anchor) return -1;
  if (b.anchor) return 1;
  return priorityOf(b.task) - priorityOf(a.task) || a.task.createdAt.localeCompare(b.task.createdAt);
};

/**
 * 清单中的待办：只列未完成、未删除的。拖动排过的（有 sortOrder，与待办页“手动顺序”共用）按位置在前；
 * 其余（还没排过、或之后新建的）排在后面，按默认顺序：有时间的按时间先后（过期的自然在最前），
 * 没有时间的按优先级从高到低；相同时按创建时间。
 */
export const todoStickyItems = (tasks: ReadonlyArray<Task>, now = new Date()): TodoStickyItem[] =>
  tasks
    .filter(task => task.status !== "COMPLETED" && !task.deletedAt && isTodo(task))
    .map(task => ({ task, anchor: taskAnchorTime(task) }))
    .sort((a, b) => {
      const ordered = Number(hasOrder(b.task)) - Number(hasOrder(a.task));
      if (ordered) return ordered;
      if (hasOrder(a.task)) return (a.task.sortOrder as number) - (b.task.sortOrder as number) || compareDefault(a, b);
      return compareDefault(a, b);
    })
    .map(({ task, anchor }) => ({
      task,
      title: firstLine(task.description) || "（无标题）",
      when: anchor ? formatTempTime(anchor, now) : "",
      countdown: stickyCountdown(task, now),
      tone: toneOf(anchor, now),
      urgent: Boolean(task.urgent),
      priority: priorityOf(task),
    }));

const stickyCountdown = (task: Task, now: Date) => {
  const countdown = dueCountdown(task, now);
  return countdown && Math.abs(countdown.days) >= 2 ? countdown.label : "";
};

/** 清单头部的计数文案：“3 项 · 1 项加急 · 1 项已过期”。 */
export const todoStickySummary = (items: ReadonlyArray<TodoStickyItem>) => {
  if (!items.length) return "没有待办";
  const parts = [`${items.length} 项`];
  const urgent = items.filter(item => item.urgent).length;
  if (urgent) parts.push(`${urgent} 项加急`);
  const overdue = items.filter(item => item.tone === "overdue").length;
  if (overdue) parts.push(`${overdue} 项已过期`);
  return parts.join(" · ");
};

/** 拖动时的插入位置（0 … 行数）：指针在某行上半部分时插到它前面，下半部分时插到它后面。 */
export const dropIndexAt = (rows: ReadonlyArray<{ top: number; height: number }>, y: number) => {
  for (let index = 0; index < rows.length; index += 1) {
    const row = rows[index];
    if (y < row.top + row.height / 2) return index;
  }
  return rows.length;
};

export type TodoInputResult =
  | {
      kind: "task";
      payload: {
        description: string;
        reminderTime: string | null;
        dueAt: string | null;
        tags: string[];
        project: string;
        priority: number;
        /** 多次提醒（v3.2.0）的提前量，空数组为单次提醒。 */
        reminderOffsets: number[];
      };
      hint: string;
    }
  | { kind: "recurring"; payload: ReturnType<typeof buildRecurringPayload>; hint: string }
  | { kind: "error"; message: string };

/** 便签集合新建待办的默认截止钟点（v3.2.5）。 */
export const DEFAULT_TODO_DUE_HOUR = 17;
export const DEFAULT_TODO_DUE_MINUTE = 30;

/** 没写时间时的默认截止时间：今天 17:30；已过 17:30 时为明天 17:30。 */
export const defaultTodoDue = (now = new Date()) => {
  const due = new Date(now.getFullYear(), now.getMonth(), now.getDate(), DEFAULT_TODO_DUE_HOUR, DEFAULT_TODO_DUE_MINUTE);
  if (due.getTime() <= now.getTime()) due.setDate(due.getDate() + 1);
  return due;
};

/**
 * 解析输入框中的一行（与快速添加相同的自然语言识别）：识别出的时间、标签、项目、优先级从标题中去掉；
 * 识别出循环规则时新建循环提醒。截止时间算出的提醒时间已过时只记截止时间、不提醒。
 * 没有写时间时截止时间默认今天 17:30（已过则明天），见 {@link defaultTodoDue}。
 */
export const parseTodoInput = (input: string, now = new Date()): TodoInputResult | null => {
  const text = input.trim();
  if (!text) return null;
  const parsed = parseQuickInput(text, now);
  const title = parsed.title || text;
  if (parsed.recurring) {
    const draft = { ...parsed.recurring, description: title, tags: parsed.tags };
    const invalid = validateRecurringDraft(draft);
    if (invalid) return { kind: "error", message: invalid };
    return { kind: "recurring", payload: buildRecurringPayload(draft), hint: "已添加为循环提醒" };
  }
  // 没写任何时间：默认今天 17:30 截止（v3.2.5），只截止不提醒。
  const due = parsed.dueTime ?? (parsed.reminderTime ? null : defaultTodoDue(now));
  const resolved = resolveTaskReminder(due, parsed.reminderTime, parsed.reminderOffsets, now);
  let reminder = resolved.reminder;
  if (due && reminder && reminder.getTime() <= now.getTime() && due.getTime() > now.getTime()) {
    reminder = null;
  }
  if (reminder && reminder.getTime() <= now.getTime()) {
    return { kind: "error", message: "提醒时间需晚于当前时间" };
  }
  const reminderTime = reminder ? toLocalDateTimeString(reminder) : null;
  const dueAt = due ? toLocalDateTimeString(due) : null;
  const shown = dueAt ?? reminderTime;
  return {
    kind: "task",
    payload: {
      description: title,
      reminderTime,
      dueAt,
      tags: parsed.tags,
      project: parsed.project,
      priority: parsed.priority,
      reminderOffsets: resolved.offsets ?? [],
    },
    hint: shown ? `已添加，${formatTempTime(shown, now)}${dueAt ? " 截止" : " 提醒"}` : "已添加",
  };
};
