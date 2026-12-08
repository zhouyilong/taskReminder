// 专注计时（v3.2.2）：时长格式化、倒计时进度与计时记录汇总。纯函数，便于测试。
import { addDays, dateKey } from "./format";
import { weekStart } from "./stats";
import type { FocusPhase, FocusSnapshot, TimeSession } from "./types";

/** 正计时连续计时提醒休息的选项（分钟，0 为关闭），与后端 `REST_REMINDER_OPTIONS` 一致。 */
export const REST_REMINDER_OPTIONS = [0, 30, 45, 60, 90, 120];

export const PHASE_LABELS: Record<FocusPhase, string> = {
  idle: "未开始",
  focus: "专注",
  short_break: "短休息",
  long_break: "长休息",
  stopwatch: "正计时",
};

export const isBreakPhase = (phase: FocusPhase) => phase === "short_break" || phase === "long_break";

/** 累计时长：“1 小时 20 分”“25 分钟”，不足 1 分钟为“不到 1 分钟”。 */
export const formatFocusDuration = (seconds: number) => {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  if (minutes < 1) return "不到 1 分钟";
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (!hours) return `${minutes} 分钟`;
  return rest ? `${hours} 小时 ${rest} 分` : `${hours} 小时`;
};

/** 统计卡片中的数字：分钟（不足 100 分钟）或保留一位小数的小时，单位写在标签里。 */
export const focusTileValue = (seconds: number) => {
  const minutes = Math.floor(Math.max(0, seconds) / 60);
  if (minutes < 100) return { value: String(minutes), unit: "分钟" };
  return { value: (minutes / 60).toFixed(1).replace(/\.0$/, ""), unit: "小时" };
};

/** 计时器显示：MM:SS，满 1 小时为 H:MM:SS。 */
export const formatTimer = (seconds: number) => {
  const total = Math.max(0, Math.floor(seconds));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  const pad = (value: number) => String(value).padStart(2, "0");
  return hours ? `${hours}:${pad(minutes)}:${pad(secs)}` : `${pad(minutes)}:${pad(secs)}`;
};

/**
 * 按收到快照后经过的时间推算当前计时秒数（计时中才前进）。`receivedAt` 与 `now` 为毫秒时间戳。
 * 倒计时不超过目标。
 */
export const liveElapsed = (snapshot: FocusSnapshot | null, receivedAt: number, now: number) => {
  if (!snapshot) return 0;
  const delta = snapshot.status === "running" ? Math.max(0, Math.floor((now - receivedAt) / 1000)) : 0;
  const elapsed = snapshot.elapsedSeconds + delta;
  const target = snapshot.state.targetSeconds;
  return target > 0 ? Math.min(elapsed, target) : elapsed;
};

/** 倒计时剩余秒数；正计时为 null。 */
export const liveRemaining = (snapshot: FocusSnapshot | null, elapsed: number) => {
  const target = snapshot?.state.targetSeconds ?? 0;
  return target > 0 ? Math.max(0, target - elapsed) : null;
};

/** 圆环进度 0–1：倒计时按已过比例；正计时按当前小时内的分钟数转一圈。 */
export const timerProgress = (snapshot: FocusSnapshot | null, elapsed: number) => {
  if (!snapshot || snapshot.status === "idle") return 0;
  const target = snapshot.state.targetSeconds;
  if (target > 0) return Math.min(1, elapsed / target);
  return (elapsed % 3600) / 3600;
};

/** 各待办累计专注秒数（不含未关联待办的记录）。 */
export const focusSecondsByTask = (sessions: readonly TimeSession[]) => {
  const totals = new Map<string, number>();
  for (const session of sessions) {
    if (!session.taskId || session.deletedAt) continue;
    totals.set(session.taskId, (totals.get(session.taskId) ?? 0) + Math.max(0, session.durationSeconds));
  }
  return totals;
};

/** 开始时间落在 [start, end] 内的计时记录（本地时间字符串比较）。 */
export const sessionsBetween = (sessions: readonly TimeSession[], start: string, end: string) =>
  sessions.filter(session => !session.deletedAt && session.startedAt >= start && session.startedAt <= end);

export interface FocusRank {
  /** 待办 ID；未关联待办为空字符串。 */
  taskId: string;
  description: string;
  seconds: number;
  count: number;
}

/** 按待办汇总（未关联待办的合为一条），按时长降序。 */
export const rankByTask = (sessions: readonly TimeSession[], titles: ReadonlyMap<string, string> = new Map()) => {
  const ranks = new Map<string, FocusRank>();
  for (const session of sessions) {
    const key = session.taskId ?? "";
    const rank = ranks.get(key) ?? {
      taskId: key,
      description: key ? titles.get(key) ?? session.description : "未关联任务",
      seconds: 0,
      count: 0,
    };
    rank.seconds += Math.max(0, session.durationSeconds);
    rank.count += 1;
    ranks.set(key, rank);
  }
  return [...ranks.values()].sort((a, b) => b.seconds - a.seconds || a.description.localeCompare(b.description, "zh-CN"));
};

export interface FocusSummary {
  todaySeconds: number;
  /** 今天完整结束的番茄数。 */
  todayPomodoros: number;
  weekSeconds: number;
  /** 本周（周一开始）按待办排行。 */
  weekRanks: FocusRank[];
  /** 本周每天的专注秒数（周一至周日）。 */
  weekDays: Array<{ date: string; seconds: number }>;
}

export const summarizeFocus = (
  sessions: readonly TimeSession[],
  now: Date,
  titles: ReadonlyMap<string, string> = new Map()
): FocusSummary => {
  const today = dateKey(now);
  const monday = weekStart(now);
  const weekDates = Array.from({ length: 7 }, (_, index) => dateKey(addDays(monday, index)));
  const week = sessionsBetween(sessions, `${weekDates[0]}T00:00:00`, `${weekDates[6]}T23:59:59`);
  const todays = week.filter(session => session.startedAt.slice(0, 10) === today);
  const sum = (items: readonly TimeSession[]) => items.reduce((total, item) => total + Math.max(0, item.durationSeconds), 0);
  return {
    todaySeconds: sum(todays),
    todayPomodoros: todays.filter(session => session.kind === "POMODORO" && session.completed).length,
    weekSeconds: sum(week),
    weekRanks: rankByTask(week, titles),
    weekDays: weekDates.map(date => ({ date, seconds: sum(week.filter(session => session.startedAt.slice(0, 10) === date)) })),
  };
};
