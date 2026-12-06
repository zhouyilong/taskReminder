// 截止时间与提前提醒（v2.1）：提醒时间 = 截止时间 - 提前量，仍存于 reminderTime。
import { toLocalDateTimeString } from "./format";
import type { Task } from "./types";

/** 提前提醒选项（分钟）；-1 表示只记截止时间、不提醒。 */
export const LEAD_OPTIONS: Array<{ value: number; label: string }> = [
  { value: 0, label: "准时提醒" },
  { value: 5, label: "提前 5 分钟" },
  { value: 15, label: "提前 15 分钟" },
  { value: 30, label: "提前 30 分钟" },
  { value: 60, label: "提前 1 小时" },
  { value: 1440, label: "提前 1 天" },
  { value: -1, label: "不提醒" }
];

export const NO_REMINDER = -1;
export type LeadChoice = number | "custom";

const parseLocal = (value?: string | null) => {
  if (!value) return null;
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date;
};

/** 按截止时间与提前量算出提醒时间（`datetime-local` 格式）；不提醒或截止时间无效时为空字符串。 */
export const reminderForDue = (dueLocal: string, lead: number): string => {
  const due = parseLocal(dueLocal);
  if (!due || lead < 0) return "";
  return toLocalDateTimeString(new Date(due.getTime() - lead * 60_000)).slice(0, 16);
};

/** 从截止时间与提醒时间反推提前量：对应某个选项时返回该选项，否则为 "custom"。 */
export const leadOf = (dueLocal: string, reminderLocal: string): LeadChoice => {
  if (!reminderLocal) return NO_REMINDER;
  const due = parseLocal(dueLocal);
  const reminder = parseLocal(reminderLocal);
  if (!due || !reminder) return "custom";
  const minutes = Math.round((due.getTime() - reminder.getTime()) / 60_000);
  return LEAD_OPTIONS.some(option => option.value === minutes && option.value >= 0) ? minutes : "custom";
};

/** 列表、日历、时间线中待办所在的时间：有截止时间时按截止时间，否则按提醒时间。 */
export const taskAnchorTime = (task: Pick<Task, "dueAt" | "reminderTime">) => task.dueAt || task.reminderTime || null;

/** 提醒时间与截止时间不同（提前提醒）时，返回提醒时间，用于在截止时间旁附注。 */
export const separateReminder = (task: Pick<Task, "dueAt" | "reminderTime">) =>
  task.dueAt && task.reminderTime && task.reminderTime.slice(0, 16) !== task.dueAt.slice(0, 16) ? task.reminderTime : null;

/**
 * 把待办移到新的时间（日历拖动改期）：有截止时间时移动截止时间，提醒时间随之平移、保持提前量；
 * 没有截止时间时只改提醒时间。返回要提交的字段。
 */
export const moveTaskTimes = (
  task: Pick<Task, "dueAt" | "reminderTime">,
  anchor: string
): { reminderTime: string | null; dueAt?: string | null } => {
  if (!task.dueAt) {
    return { reminderTime: anchor };
  }
  const from = parseLocal(task.dueAt);
  const to = parseLocal(anchor);
  const reminder = parseLocal(task.reminderTime);
  if (!from || !to || !reminder) {
    return { dueAt: anchor, reminderTime: task.reminderTime ?? null };
  }
  const shifted = new Date(reminder.getTime() + (to.getTime() - from.getTime()));
  return { dueAt: anchor, reminderTime: toLocalDateTimeString(shifted) };
};

// ---------- 多次提醒（v3.2.0） ----------

/** 一个待办最多几个提醒点，与后端 MAX_REMINDER_POINTS 一致。 */
export const MAX_REMINDER_POINTS = 5;
/** 提醒点最多提前多少分钟（30 天），与后端 MAX_REMINDER_OFFSET_MINUTES 一致。 */
export const MAX_REMINDER_OFFSET_MINUTES = 30 * 24 * 60;

/** 可以多选的提前量（不含“不提醒”）。 */
export const MULTI_LEAD_OPTIONS = LEAD_OPTIONS.filter(option => option.value >= 0);

/** 规范化提前量：去掉越界值与重复，按提前量从大到小（最早的提醒点在前），最多 5 个。 */
export const normalizeOffsets = (values: number[]): number[] =>
  [...new Set(values.filter(value => Number.isInteger(value) && value >= 0 && value <= MAX_REMINDER_OFFSET_MINUTES))]
    .sort((a, b) => b - a)
    .slice(0, MAX_REMINDER_POINTS);

/** 提前量的说明，如“准时”“提前 15 分钟”“提前 2 小时”“提前 1 天”。 */
export const formatLead = (minutes: number) => {
  if (minutes <= 0) return "准时";
  if (minutes % 1440 === 0) return `提前 ${minutes / 1440} 天`;
  if (minutes % 60 === 0) return `提前 ${minutes / 60} 小时`;
  return `提前 ${minutes} 分钟`;
};

/** 多次提醒的摘要，如“提前 1 天、提前 1 小时、准时”；不是多次提醒时返回空字符串。 */
export const formatReminderOffsets = (task: Pick<Task, "dueAt" | "reminderOffsets">) => {
  const offsets = task.dueAt ? normalizeOffsets(task.reminderOffsets ?? []) : [];
  return offsets.length >= 2 ? offsets.map(formatLead).join("、") : "";
};

/**
 * 多次提醒的下一个提醒点（`datetime-local` 格式），与后端 `reminder_points::cursor_for` 一致：
 * 第一个晚于现在的提醒点；都已过去时取最后一个。提醒点不足两个或截止时间无效时返回空字符串。
 */
export const nextReminderPoint = (dueLocal: string, offsets: number[], now = new Date()) => {
  const due = parseLocal(dueLocal);
  const normalized = normalizeOffsets(offsets);
  if (!due || normalized.length < 2) return "";
  const points = normalized.map(minutes => new Date(due.getTime() - minutes * 60_000));
  const next = points.find(point => point.getTime() > now.getTime()) ?? points[points.length - 1];
  return toLocalDateTimeString(next).slice(0, 16);
};

/**
 * 新建待办时的提醒安排（自然语言识别出多个提前量时，v3.2.0）：多次提醒取第一个还没到的提醒点；
 * 提醒点都已过去而截止时间未到时只记截止时间、不提醒。不是多次提醒时原样返回。
 */
export const resolveTaskReminder = (
  due: Date | null,
  reminder: Date | null,
  offsets: number[] | null,
  now = new Date()
): { reminder: Date | null; offsets: number[] | null } => {
  const normalized = normalizeOffsets(offsets ?? []);
  if (!due || normalized.length < 2) {
    return { reminder, offsets: null };
  }
  const points = normalized.map(minutes => new Date(due.getTime() - minutes * 60_000));
  const next = points.find(point => point.getTime() > now.getTime());
  if (next) return { reminder: next, offsets: normalized };
  // 截止时间也过了：交给调用方按“提醒时间需晚于当前时间”报错。
  return { reminder: due.getTime() > now.getTime() ? null : points[points.length - 1], offsets: null };
};
