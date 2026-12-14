// 阅读成长（v3.2.14）纯函数：日期、计划默认周期与进度、连续天数、月历、年度统计、封面色。
import type {
  BookCategory,
  BookStatus,
  PlanPeriod,
  ReadingBook,
  ReadingLog,
  ReadingPlan
} from "./types";

export const CATEGORY_LABELS: Record<BookCategory, string> = {
  picture: "绘本",
  children: "童书",
  literature: "文学",
  science: "科普",
  history: "历史",
  social: "社科",
  growth: "成长",
  language: "外语",
  study: "教辅",
  other: "其他"
};

export const STATUS_LABELS: Record<BookStatus, string> = {
  want: "想读",
  reading: "在读",
  finished: "读完",
  abandoned: "放弃"
};

export const PERIOD_LABELS: Record<PlanPeriod, string> = {
  week: "每周",
  month: "每月",
  custom: "自定义"
};

export const READER_COLORS = ["green", "blue", "violet", "amber", "rose", "cyan", "orange", "slate"] as const;

/** 打卡面板的快捷分钟数。 */
export const QUICK_MINUTES = [10, 15, 20, 30, 45, 60];

export const newId = () => crypto.randomUUID();

// ---------- 日期（一律用本地日期字符串 YYYY-MM-DD） ----------

const pad = (n: number) => String(n).padStart(2, "0");

export const ymd = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;

export const parseYmd = (value: string) => {
  const [y, m, d] = value.split("-").map(Number);
  return new Date(y, m - 1, d);
};

export const addDays = (value: string, days: number) => {
  const date = parseYmd(value);
  date.setDate(date.getDate() + days);
  return ymd(date);
};

/** 两个日期之间的天数（`b - a`）。 */
export const diffDays = (a: string, b: string) =>
  Math.round((parseYmd(b).getTime() - parseYmd(a).getTime()) / 86_400_000);

/** “12月8日”。 */
export const shortDate = (value: string) => {
  const date = parseYmd(value);
  return `${date.getMonth() + 1}月${date.getDate()}日`;
};

/** 周期的默认起止：每周为本周一到周日，每月为本月 1 日到月底，自定义为今天起 30 天。 */
export const defaultRange = (period: PlanPeriod, today: string): { start: string; end: string } => {
  const date = parseYmd(today);
  if (period === "week") {
    const offset = (date.getDay() + 6) % 7;
    const start = addDays(today, -offset);
    return { start, end: addDays(start, 6) };
  }
  if (period === "month") {
    const start = new Date(date.getFullYear(), date.getMonth(), 1);
    const end = new Date(date.getFullYear(), date.getMonth() + 1, 0);
    return { start: ymd(start), end: ymd(end) };
  }
  return { start: today, end: addDays(today, 29) };
};

/** 下一期：周期顺延（每月取下个月整月）。 */
export const nextRange = (plan: Pick<ReadingPlan, "period" | "startDate" | "endDate">) => {
  const after = addDays(plan.endDate, 1);
  if (plan.period === "week") return { start: after, end: addDays(after, 6) };
  if (plan.period === "month") return defaultRange("month", after);
  const length = diffDays(plan.startDate, plan.endDate);
  return { start: after, end: addDays(after, length) };
};

/** 默认计划名：“12 月阅读计划”“12/8–12/14 周计划”“阅读计划”。 */
export const defaultPlanTitle = (period: PlanPeriod, start: string, end: string) => {
  const s = parseYmd(start);
  if (period === "month") return `${s.getMonth() + 1} 月阅读计划`;
  if (period === "week") {
    const e = parseYmd(end);
    return `${s.getMonth() + 1}/${s.getDate()}–${e.getMonth() + 1}/${e.getDate()} 周计划`;
  }
  return "阅读计划";
};

export interface PlanTemplate {
  key: string;
  label: string;
  hint: string;
  period: PlanPeriod;
  dailyMinutes: number | null;
  weeklyDays: number | null;
  /** 自定义周期的天数。 */
  days?: number;
  title?: string;
}

export const PLAN_TEMPLATES: PlanTemplate[] = [
  { key: "daily", label: "每天 20 分钟", hint: "适合养成习惯、亲子共读", period: "month", dailyMinutes: 20, weeklyDays: null },
  { key: "books", label: "本月书单", hint: "选几本书，这个月读完", period: "month", dailyMinutes: null, weeklyDays: 5 },
  { key: "week", label: "每周 5 天", hint: "每周至少读 5 天、每次 30 分钟", period: "week", dailyMinutes: 30, weeklyDays: 5 },
  {
    key: "holiday",
    label: "假期书单",
    hint: "寒暑假 6 周，每天 30 分钟",
    period: "custom",
    dailyMinutes: 30,
    weeklyDays: null,
    days: 42,
    title: "假期阅读计划"
  },
  { key: "blank", label: "空白计划", hint: "自己设定", period: "month", dailyMinutes: null, weeklyDays: null }
];

// ---------- 统计 ----------

const inRange = (date: string, from: string, to: string) => date >= from && date <= to;

export const minutesBetween = (logs: ReadingLog[], from: string, to: string) =>
  logs.reduce((sum, log) => (inRange(log.readOn, from, to) ? sum + log.minutes : sum), 0);

export const daysBetween = (logs: ReadingLog[], from: string, to: string) =>
  new Set(logs.filter(log => inRange(log.readOn, from, to)).map(log => log.readOn)).size;

/** 每天的阅读分钟。 */
export const minutesByDay = (logs: ReadingLog[]) => {
  const map = new Map<string, number>();
  for (const log of logs) map.set(log.readOn, (map.get(log.readOn) ?? 0) + log.minutes);
  return map;
};

/** 连续阅读天数：今天读过从今天算起，否则算到昨天为止（今天还有机会）。 */
export const streakOf = (logs: ReadingLog[], today: string) => {
  const days = new Set(logs.map(log => log.readOn));
  const readToday = days.has(today);
  let cursor = readToday ? today : addDays(today, -1);
  let count = 0;
  while (days.has(cursor)) {
    count += 1;
    cursor = addDays(cursor, -1);
  }
  return { days: count, readToday };
};

/** 月历格子的深浅等级：0 没读，1 < 15 分钟，2 < 30，3 < 60，4 ≥ 60。 */
export const heatLevel = (minutes: number) =>
  minutes <= 0 ? 0 : minutes < 15 ? 1 : minutes < 30 ? 2 : minutes < 60 ? 3 : 4;

export interface CalendarCell {
  date: string;
  day: number;
  inMonth: boolean;
  minutes: number;
  level: number;
}

/** 某月的月历（周一开头，6 行以内）。`month` 从 1 开始。 */
export const monthGrid = (year: number, month: number, logs: ReadingLog[]): CalendarCell[][] => {
  const byDay = minutesByDay(logs);
  const first = new Date(year, month - 1, 1);
  const start = addDays(ymd(first), -((first.getDay() + 6) % 7));
  const last = ymd(new Date(year, month, 0));
  const weeks: CalendarCell[][] = [];
  let cursor = start;
  while (cursor <= last) {
    const week: CalendarCell[] = [];
    for (let i = 0; i < 7; i += 1) {
      const date = parseYmd(cursor);
      const minutes = byDay.get(cursor) ?? 0;
      week.push({
        date: cursor,
        day: date.getDate(),
        inMonth: date.getMonth() === month - 1,
        minutes,
        level: heatLevel(minutes)
      });
      cursor = addDays(cursor, 1);
    }
    weeks.push(week);
  }
  return weeks;
};

/** 某年每月的分钟与天数，以及当年读完的书。 */
export const yearStats = (logs: ReadingLog[], books: ReadingBook[], year: number) => {
  const months = Array.from({ length: 12 }, (_, index) => ({ month: index + 1, minutes: 0, days: 0 }));
  const seen = new Set<string>();
  for (const log of logs) {
    if (!log.readOn.startsWith(`${year}-`)) continue;
    const month = Number(log.readOn.slice(5, 7));
    months[month - 1].minutes += log.minutes;
    if (!seen.has(log.readOn)) {
      seen.add(log.readOn);
      months[month - 1].days += 1;
    }
  }
  const finished = books
    .filter(book => book.status === "finished" && book.finishedOn?.startsWith(`${year}-`))
    .sort((a, b) => (b.finishedOn ?? "").localeCompare(a.finishedOn ?? ""));
  return {
    months,
    minutes: months.reduce((sum, item) => sum + item.minutes, 0),
    days: seen.size,
    finished
  };
};

// ---------- 计划进度 ----------

export type PlanPhase = "upcoming" | "active" | "ended";

export interface PlanProgress {
  phase: PlanPhase;
  totalDays: number;
  /** 已经过去的天数（不含今天；结束后等于总天数）。 */
  pastDays: number;
  /** 剩余天数（含今天）。 */
  remainingDays: number;
  /** 还有几天开始（未开始时）。 */
  startsIn: number;
  minutes: number;
  /** 整个周期的分钟目标（每日目标 × 天数），没有每日目标时为空。 */
  targetMinutes: number | null;
  readDays: number;
  /** 应读天数：设了每周天数时按周折算，否则只设每日时长时为每天。 */
  targetDays: number | null;
  booksDone: number;
  booksTotal: number;
  /** 落后几天（按分钟与天数折算，取较大者）。 */
  behindDays: number;
  /** 落后几本（按时间占比与每本的目标日期）。 */
  behindBooks: number;
  /** 超前几天（按分钟折算）。 */
  aheadDays: number;
  /** 结束时各项目标都已达成。 */
  achieved: boolean;
}

export const planProgress = (
  plan: ReadingPlan,
  logs: ReadingLog[],
  books: ReadingBook[],
  today: string
): PlanProgress => {
  const totalDays = diffDays(plan.startDate, plan.endDate) + 1;
  const phase: PlanPhase = today < plan.startDate ? "upcoming" : today > plan.endDate ? "ended" : "active";
  const pastDays = phase === "upcoming" ? 0 : phase === "ended" ? totalDays : diffDays(plan.startDate, today);
  const remainingDays = phase === "ended" ? 0 : phase === "upcoming" ? totalDays : totalDays - pastDays;
  const minutes = minutesBetween(logs, plan.startDate, plan.endDate);
  const readDays = daysBetween(logs, plan.startDate, plan.endDate);
  const daily = plan.dailyMinutes ?? null;
  const weekly = plan.weeklyDays ?? null;
  const targetMinutes = daily ? daily * totalDays : null;
  const targetDays = weekly ? Math.ceil((totalDays * weekly) / 7) : daily ? totalDays : null;

  const bookById = new Map(books.map(book => [book.id, book]));
  const planBooks = plan.books.filter(item => bookById.has(item.bookId));
  const booksTotal = planBooks.length;
  const booksDone = planBooks.filter(item => bookById.get(item.bookId)!.status === "finished").length;

  // 只按已经过去的天数比较（今天还没读不算落后）。今天读的已计入，可以抵消。
  let behindDays = 0;
  let aheadDays = 0;
  if (daily) {
    const deficit = daily * pastDays - minutes;
    if (deficit > 0) behindDays = Math.ceil(deficit / daily);
    else aheadDays = Math.floor(Math.max(0, -deficit) / daily);
  }
  if (targetDays !== null) {
    const expected = weekly ? Math.floor((pastDays * weekly) / 7) : pastDays;
    behindDays = Math.max(behindDays, expected - readDays);
  }
  let behindBooks = 0;
  if (booksTotal) {
    const expected = Math.floor((booksTotal * pastDays) / totalDays);
    const overdue = planBooks.filter(
      item => item.due && item.due < today && bookById.get(item.bookId)!.status !== "finished"
    ).length;
    behindBooks = Math.max(0, expected - booksDone, overdue);
  }
  if (behindDays > 0 || behindBooks > 0) aheadDays = 0;
  const achieved =
    phase === "ended" &&
    (targetMinutes === null || minutes >= targetMinutes) &&
    (targetDays === null || readDays >= targetDays) &&
    booksDone >= booksTotal &&
    (targetMinutes !== null || targetDays !== null || booksTotal > 0);
  return {
    phase,
    totalDays,
    pastDays,
    remainingDays,
    startsIn: phase === "upcoming" ? diffDays(today, plan.startDate) : 0,
    minutes,
    targetMinutes,
    readDays,
    targetDays,
    booksDone,
    booksTotal,
    behindDays: Math.max(0, behindDays),
    behindBooks,
    aheadDays,
    achieved
  };
};

/** 进度一句话：“落后 2 天 · 落后 1 本”“超前 1 天”“按计划进行”。 */
export const paceText = (progress: PlanProgress) => {
  if (progress.phase === "upcoming") return `${progress.startsIn} 天后开始`;
  if (progress.phase === "ended") return progress.achieved ? "已达成" : "已结束";
  const parts: string[] = [];
  if (progress.behindDays > 0) parts.push(`落后 ${progress.behindDays} 天`);
  if (progress.behindBooks > 0) parts.push(`落后 ${progress.behindBooks} 本`);
  if (parts.length) return parts.join(" · ");
  return progress.aheadDays > 0 ? `超前 ${progress.aheadDays} 天` : "按计划进行";
};

export const paceTone = (progress: PlanProgress) => {
  if (progress.phase === "ended") return progress.achieved ? "success" : "muted";
  if (progress.phase === "upcoming") return "muted";
  return progress.behindDays > 0 || progress.behindBooks > 0 ? "warning" : "success";
};

/** 百分比（0–100，取整），目标为 0 或空时为 0。 */
export const percent = (value: number, target: number | null) =>
  target ? Math.max(0, Math.min(100, Math.round((value / target) * 100))) : 0;

// ---------- 书 ----------

/** 书最近读到的页码（取最新一条带页码的记录）。 */
export const lastPage = (book: ReadingBook, logs: ReadingLog[]) => {
  let best: ReadingLog | null = null;
  for (const log of logs) {
    if (log.bookId !== book.id || log.pageTo == null) continue;
    if (!best || log.readOn > best.readOn || (log.readOn === best.readOn && log.createdAt > best.createdAt)) best = log;
  }
  return best?.pageTo ?? null;
};

/** 按书名决定书脊色（同一本书在哪台设备上都一样）。 */
export const coverTone = (title: string) => {
  let hash = 0;
  for (const char of title) hash = (hash * 31 + char.codePointAt(0)!) >>> 0;
  return READER_COLORS[hash % READER_COLORS.length];
};

/** 书名首字（封面占位）。 */
export const coverGlyph = (title: string) => [...title.trim()][0] ?? "书";

export const statusOrder: Record<BookStatus, number> = { reading: 0, want: 1, finished: 2, abandoned: 3 };

/** 计时阅读的分钟数：向上取整，至少 1 分钟，最多 600。 */
export const timerMinutes = (elapsedMs: number) => Math.min(600, Math.max(1, Math.ceil(elapsedMs / 60_000)));

/** “1 小时 5 分钟”。 */
export const formatMinutes = (minutes: number) => {
  if (minutes < 60) return `${minutes} 分钟`;
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  return rest ? `${hours} 小时 ${rest} 分钟` : `${hours} 小时`;
};

/** 计时器显示 “mm:ss” 或 “h:mm:ss”。 */
export const formatClock = (elapsedMs: number) => {
  const total = Math.floor(elapsedMs / 1000);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
};

/** 读者年龄（只有出生年份时按今年减去出生年）。 */
export const ageOf = (birthYear: number | null, today: string) =>
  birthYear ? Math.max(0, Number(today.slice(0, 4)) - birthYear) : null;
