// 倒数天数（v3.2.0）：按日历日计算，与钟点无关（今天 23:59 到期也算“今天到期”）。
import type { RecurringMode, RecurringTask, Task } from "./types";

export type CountdownTone = "overdue" | "today" | "soon" | "later";

export interface Countdown {
  label: string;
  tone: CountdownTone;
  /** 距今的天数，已过去为负数。 */
  days: number;
}

/** 7 天以内算“临近”。 */
export const SOON_DAYS = 7;

/** 本地时间（YYYY-MM-DD…）距今天的日历天数；无法解析时为 null。 */
export const daysUntil = (value: string | null | undefined, now = new Date()): number | null => {
  const [year, month, day] = (value ?? "").slice(0, 10).split("-").map(Number);
  if (!year || !month || !day) return null;
  const target = Date.UTC(year, month - 1, day);
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate());
  return Math.round((target - today) / 86_400_000);
};

/** 待办截止时间的倒数：“已逾期 N 天”“今天到期”“明天到期”“还剩 N 天”；没有截止时间时为 null。 */
export const dueCountdown = (task: Pick<Task, "dueAt">, now = new Date()): Countdown | null => {
  const days = daysUntil(task.dueAt, now);
  if (days === null) return null;
  if (days < 0) return { label: `已逾期 ${-days} 天`, tone: "overdue", days };
  if (days === 0) return { label: "今天到期", tone: "today", days };
  if (days === 1) return { label: "明天到期", tone: "soon", days };
  return { label: `还剩 ${days} 天`, tone: days <= SOON_DAYS ? "soon" : "later", days };
};

/** 时间标签的颜色：逾期为警示色，今天与 7 天内为强调色，更远的不着色。 */
export const countdownChipClass = (countdown: Countdown | null) =>
  !countdown ? "" : countdown.tone === "overdue" ? "is-overdue" : countdown.tone === "later" ? "" : "is-upcoming";

/** 周期不少于一个月的模式，列表中显示“N 天后”更直观。 */
const LONG_PERIOD_MODES: readonly RecurringMode[] = [
  "MONTHLY",
  "MONTHLY_LAST_DAY",
  "MONTHLY_LAST_WORKDAY",
  "EVERY_N_MONTHS",
  "YEARLY",
  "LUNAR_YEARLY"
];

/** 循环提醒下次触发的倒数：“今天”“明天”“N 天后”；暂停或周期较短的模式返回空字符串。 */
export const recurringCountdown = (
  task: Pick<RecurringTask, "repeatMode" | "nextTrigger" | "isPaused">,
  now = new Date()
): string => {
  if (task.isPaused || !LONG_PERIOD_MODES.includes(task.repeatMode)) return "";
  const days = daysUntil(task.nextTrigger, now);
  if (days === null || days < 0) return "";
  if (days === 0) return "今天";
  if (days === 1) return "明天";
  return `${days} 天后`;
};
