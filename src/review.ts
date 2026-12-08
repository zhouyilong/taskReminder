// 今日回顾 / 每周回顾（v3.2.2）：决定何时弹出哪一张回顾卡片，并整理卡片内容。
// 统计复用 stats.ts 的 computeStats。纯函数，便于测试。
import { taskAnchorTime } from "./due";
import { focusSecondsByTask, sessionsBetween } from "./focus";
import { addDays, dateKey, formatMonthDay, toLocalDateTimeString } from "./format";
import { computeStats, weekStart, type StatsBucket, type TagSummary } from "./stats";
import type { RecurringPreview, RecurringTask, ReminderRecord, ReviewStatus, Task, TimeSession } from "./types";

export type ReviewScope = "day" | "week";

/** 要弹出的回顾：scope 与 key（那一天，或那一周的周一，YYYY-MM-DD）。 */
export interface ReviewRequest {
  scope: ReviewScope;
  key: string;
}

/** 每个列表最多显示的条数，其余显示“还有 N 条”。 */
export const REVIEW_LIST_LIMIT = 8;

const parseDay = (key: string) => {
  const [year, month, day] = key.split("-").map(Number);
  return new Date(year, (month || 1) - 1, day || 1);
};

const clockOf = (date: Date) => toLocalDateTimeString(date).slice(11, 16);

/**
 * 根据偏好、看过的记录与当前时间决定弹出哪一张回顾（D7），没有时为 null：
 * 1. 每周回顾：上周的还没看过；
 * 2. 下班回顾：设置了下班时间、今天（按需只在工作日）已过下班时间、今天的还没看过；
 * 3. 首次打开：昨天的还没看过（看过今天下班回顾的，第二天早上不再弹昨日回顾）。
 */
export const pendingReview = (status: ReviewStatus, now: Date): ReviewRequest | null => {
  const { prefs, state } = status;
  const today = dateKey(now);
  const yesterday = dateKey(addDays(now, -1));
  const lastMonday = dateKey(addDays(weekStart(now), -7));
  if (prefs.weekly && state.weekly < lastMonday) {
    return { scope: "week", key: lastMonday };
  }
  const offworkReached =
    !!prefs.offworkTime && (!prefs.workdaysOnly || status.todayIsWorkday) && clockOf(now) >= prefs.offworkTime;
  if (offworkReached && state.daily < today) {
    return { scope: "day", key: today };
  }
  if (prefs.onFirstOpen && state.daily < yesterday) {
    return { scope: "day", key: yesterday };
  }
  return null;
};

/** 回顾卡片的标题：今日回顾 / 昨日回顾 / 上周回顾，其余写日期。 */
export const reviewTitle = (request: ReviewRequest, now: Date) => {
  const day = parseDay(request.key);
  if (request.scope === "week") {
    const lastMonday = dateKey(addDays(weekStart(now), -7));
    const thisMonday = dateKey(weekStart(now));
    if (request.key === lastMonday) return "上周回顾";
    if (request.key === thisMonday) return "本周回顾";
    return `${formatMonthDay(day)} 那一周`;
  }
  if (request.key === dateKey(now)) return "今日回顾";
  if (request.key === dateKey(addDays(now, -1))) return "昨日回顾";
  return `${formatMonthDay(day)} 回顾`;
};

export interface ReviewInput {
  now: Date;
  tasks: Task[];
  completedTasks: Task[];
  recurringTasks: RecurringTask[];
  records: ReminderRecord[];
  sessions: TimeSession[];
  /** 下一阶段（明天 / 下周）的循环提醒预估。 */
  previews: RecurringPreview[];
}

export interface PlanItem {
  key: string;
  time: string;
  title: string;
  kind: "task" | "recurring";
  task?: Task;
}

export interface ReviewData {
  scope: ReviewScope;
  /** 回顾范围的第一天与最后一天（YYYY-MM-DD）。 */
  start: string;
  end: string;
  /** 完成的待办（按完成时间先后）。 */
  completed: Task[];
  /** 循环提醒的完成与“知道了”次数。 */
  recurringDone: number;
  /** 提醒处理率（完成或知道了），没有提醒时为 null。 */
  handledRate: number | null;
  reminderTotal: number;
  /** 截至现在仍未完成且已过时间的待办，最早的在前。 */
  overdue: Task[];
  /** 下一阶段要做的事：明天（日回顾）或下周（周回顾）。 */
  plan: PlanItem[];
  planLabel: string;
  focusSeconds: number;
  pomodoros: number;
  /** 周回顾：每天的完成数。 */
  buckets: StatsBucket[];
  /** 周回顾：提醒最多的标签。 */
  topTags: TagSummary[];
  /** 专注最多的待办（标题与秒数）。 */
  topFocus: Array<{ title: string; seconds: number }>;
}

/** 卡片是否有内容：没有任何完成、逾期、计划与专注时不弹出。 */
export const isReviewEmpty = (data: ReviewData) =>
  !data.completed.length && !data.recurringDone && !data.overdue.length && !data.plan.length && !data.focusSeconds;

export const reviewRange = (request: ReviewRequest) => {
  const start = parseDay(request.key);
  const end = request.scope === "week" ? addDays(start, 6) : start;
  return { start, end, startKey: dateKey(start), endKey: dateKey(end) };
};

/** 下一阶段的范围：日回顾为后一天，周回顾为后一周。 */
export const planRange = (request: ReviewRequest) => {
  const { end } = reviewRange(request);
  const start = addDays(end, 1);
  const last = request.scope === "week" ? addDays(start, 6) : start;
  return { startKey: dateKey(start), endKey: dateKey(last) };
};

const planLabelOf = (request: ReviewRequest, now: Date) => {
  if (request.scope === "week") return "下周要做什么";
  if (request.key === dateKey(now)) return "明天要做什么";
  if (request.key === dateKey(addDays(now, -1))) return "今天要做什么";
  return "接下来要做什么";
};

export const buildReview = (request: ReviewRequest, input: ReviewInput): ReviewData => {
  const { end, startKey, endKey } = reviewRange(request);
  const from = `${startKey}T00:00:00`;
  const to = `${endKey}T23:59:59`;
  const inRange = (value?: string | null): value is string => !!value && value >= from && value <= to;
  const days = request.scope === "week" ? 7 : 1;

  const stats = computeStats({
    now: end,
    days,
    records: input.records,
    completedTasks: input.completedTasks,
    recurringTasks: input.recurringTasks,
    activeTasks: input.tasks,
  });

  const completed = input.completedTasks
    .filter(task => inRange(task.completedAt))
    .sort((a, b) => (a.completedAt ?? "").localeCompare(b.completedAt ?? ""));
  const recurringDone = input.records.filter(
    record => record.type === "RECURRING" && inRange(record.triggerTime) && (record.action === "COMPLETED" || record.action === "DISMISSED")
  ).length;

  const nowText = toLocalDateTimeString(input.now);
  const overdue = input.tasks
    .filter(task => {
      const anchor = taskAnchorTime(task);
      return !!anchor && anchor < nowText;
    })
    .sort((a, b) => (taskAnchorTime(a) ?? "").localeCompare(taskAnchorTime(b) ?? ""));

  const next = planRange(request);
  const planFrom = `${next.startKey}T00:00:00`;
  const planTo = `${next.endKey}T23:59:59`;
  const inPlan = (value?: string | null): value is string => !!value && value >= planFrom && value <= planTo;
  const recurringById = new Map(input.recurringTasks.map(task => [task.id, task]));
  const plan: PlanItem[] = [
    ...input.tasks
      .filter(task => inPlan(taskAnchorTime(task)))
      .map(task => ({ key: `task-${task.id}`, time: taskAnchorTime(task)!, title: task.description, kind: "task" as const, task })),
    ...input.previews.flatMap(preview => {
      const task = recurringById.get(preview.taskId);
      if (!task) return [];
      // 同一循环提醒在下一阶段只列一次（最早的那次），避免每小时提醒刷屏。
      const first = preview.times.find(time => inPlan(time));
      return first ? [{ key: `recurring-${task.id}`, time: first, title: task.description, kind: "recurring" as const }] : [];
    }),
  ].sort((a, b) => a.time.localeCompare(b.time));

  const sessions = sessionsBetween(input.sessions, from, to);
  const titles = new Map(input.tasks.concat(input.completedTasks).map(task => [task.id, task.description]));
  const topFocus = [...focusSecondsByTask(sessions).entries()]
    .map(([taskId, seconds]) => ({
      title: titles.get(taskId) ?? sessions.find(session => session.taskId === taskId)?.description ?? "",
      seconds,
    }))
    .sort((a, b) => b.seconds - a.seconds)
    .slice(0, 3);

  return {
    scope: request.scope,
    start: startKey,
    end: endKey,
    completed,
    recurringDone,
    handledRate: stats.handledRate,
    reminderTotal: stats.total,
    overdue,
    plan,
    planLabel: planLabelOf(request, input.now),
    focusSeconds: sessions.reduce((total, session) => total + Math.max(0, session.durationSeconds), 0),
    pomodoros: sessions.filter(session => session.kind === "POMODORO" && session.completed).length,
    buckets: request.scope === "week" ? stats.buckets : [],
    topTags: stats.tags.filter(tag => tag.tag).slice(0, 5),
    topFocus,
  };
};
