// 家庭日历的纯函数（v3.2.27）：文字说明、提醒、改期、待办分组与编辑草稿。
// 重复规则的展开只在后端做（`family_occurrences`），这里不重复实现。
import type {
  EntryKind,
  EntryPatch,
  FamilyBoard,
  FamilyCompletion,
  FamilyEntry,
  FamilyOccurrenceRow,
  FamilyPerson,
  FamilyRule,
  FamilyTodoRow,
  RuleFreq
} from "./types";

export const ONCE = "once";
export const MAX_TITLE = 60;
export const MAX_LOCATION = 60;
export const MAX_REMINDERS = 3;
export const MAX_REMIND_MINUTES = 30 * 24 * 60;
export const PERSON_COLORS = ["blue", "rose", "green", "amber", "violet", "cyan", "orange", "slate"] as const;
export const WEEKDAY_NAMES = ["一", "二", "三", "四", "五", "六", "日"] as const;
const DAY_MINUTES = 24 * 60;

// ---------- 日期 ----------

const pad = (value: number) => String(value).padStart(2, "0");

export const ymd = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
export const hm = (date: Date) => `${pad(date.getHours())}:${pad(date.getMinutes())}`;

export const toDate = (key: string) => {
  const [year, month, day] = key.split("-").map(Number);
  return new Date(year, month - 1, day);
};

export const addDays = (key: string, days: number) => {
  const date = toDate(key);
  date.setDate(date.getDate() + days);
  return ymd(date);
};

/** 从 `from` 到 `to` 有几天（同一天为 0）。 */
export const daysBetween = (from: string, to: string) => Math.round((toDate(to).getTime() - toDate(from).getTime()) / 86_400_000);

/** 周几：1 = 周一 … 7 = 周日。 */
export const weekdayOf = (key: string) => ((toDate(key).getDay() + 6) % 7) + 1;

const clockMinutes = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));
const clockText = (minutes: number) => `${pad(Math.floor(minutes / 60))}:${pad(minutes % 60)}`;

/** “今天”“明天”“周五”（7 天内）或“12月25日”（跨年带年份）。 */
export const dayText = (key: string, today: string) => {
  const diff = daysBetween(today, key);
  if (diff === 0) return "今天";
  if (diff === 1) return "明天";
  if (diff === 2) return "后天";
  if (diff === -1) return "昨天";
  const date = toDate(key);
  const text = `${date.getMonth() + 1}月${date.getDate()}日`;
  return date.getFullYear() === toDate(today).getFullYear() ? text : `${date.getFullYear()}年${text}`;
};

export const dayTitle = (key: string) => {
  const date = toDate(key);
  return `${date.getMonth() + 1}月${date.getDate()}日 周${WEEKDAY_NAMES[weekdayOf(key) - 1]}`;
};

type Timed = Pick<FamilyEntry, "startTime" | "endTime">;

/** 当天内的时间：“15:00–16:00”“15:00”；全天为空字符串。 */
export const clockRange = (entry: Timed) =>
  entry.startTime ? (entry.endTime ? `${entry.startTime}–${entry.endTime}` : entry.startTime) : "";

/** 某一次的时间说明：“今天 15:00–16:00”“12月25日 – 12月27日”“明天 22:00 – 后天 08:00”。 */
export const whenText = (entry: Timed, startDate: string | null, endDate: string | null, today: string) => {
  if (!startDate) return "";
  if (!endDate || endDate === startDate) {
    return [dayText(startDate, today), clockRange(entry)].filter(Boolean).join(" ");
  }
  const from = [dayText(startDate, today), entry.startTime].filter(Boolean).join(" ");
  const to = [dayText(endDate, today), entry.endTime].filter(Boolean).join(" ");
  return `${from} – ${to}`;
};

/** UTC 时间在本机的说明：“今天 18:20”“12月25日 18:20”。 */
export const momentText = (iso: string | null, today: string) => {
  if (!iso) return "";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  return `${dayText(ymd(date), today)} ${hm(date)}`;
};

// ---------- 重复 ----------

export const FREQ_OPTIONS: Array<{ value: "" | RuleFreq; label: string }> = [
  { value: "", label: "不重复" },
  { value: "daily", label: "每天" },
  { value: "weekly", label: "每周" },
  { value: "monthly", label: "每月" },
  { value: "yearly", label: "每年" },
  { value: "lunarYearly", label: "每年（农历）" }
];

const weekdaysText = (days: number[]) => {
  const sorted = [...days].sort((a, b) => a - b);
  if (sorted.length === 7) return "每天";
  const contiguous = sorted.length > 2 && sorted.every((day, index) => index === 0 || day === sorted[index - 1] + 1);
  return contiguous
    ? `周${WEEKDAY_NAMES[sorted[0] - 1]}至周${WEEKDAY_NAMES[sorted[sorted.length - 1] - 1]}`
    : `周${sorted.map(day => WEEKDAY_NAMES[day - 1]).join("、")}`;
};

/** 重复规则的说明；`lunarText` 为开始日期的农历月日（农历重复用）。 */
export const ruleText = (rule: FamilyRule | null, startDate: string | null, lunarText = "") => {
  if (!rule) return "";
  const date = startDate ? toDate(startDate) : null;
  const until = rule.until ? `，到 ${rule.until}` : "";
  switch (rule.freq) {
    case "daily":
      return `每天${until}`;
    case "weekly": {
      const days = weekdaysText(rule.weekdays.length ? rule.weekdays : startDate ? [weekdayOf(startDate)] : []);
      return `${rule.interval > 1 ? `每 ${rule.interval} 周 ${days}` : days === "每天" ? days : `每${days}`}${until}`;
    }
    case "monthly":
      return `${rule.interval > 1 ? `每 ${rule.interval} 个月` : "每月"}${date ? ` ${date.getDate()} 日` : ""}${until}`;
    case "yearly":
      return `每年${date ? ` ${date.getMonth() + 1}月${date.getDate()}日` : ""}${until}`;
    default:
      return `每年农历${lunarText ? ` ${lunarText}` : ""}${until}`;
  }
};

// ---------- 家人与提醒对象 ----------

export const isActive = (person: FamilyPerson) => !person.leftAt && !person.deletedAt;

export const personLabel = (person: FamilyPerson) =>
  person.deletedAt ? `${person.name}（已移除）` : person.leftAt ? `${person.name}（已退出）` : person.name;

/** 提醒谁（规则同 core 的 `reminder_targets`）：相关的人里还在家且有账号的，一个都没有时为全家。 */
export const reminderTargets = (chosen: string[], people: FamilyPerson[]) => {
  const reachable = people.filter(person => person.userId && isActive(person));
  const picked = reachable.filter(person => chosen.includes(person.id));
  return picked.length ? picked : reachable;
};

// ---------- 提醒 ----------

export const defaultReminders = (kind: EntryKind, hasDate: boolean, allDay: boolean) =>
  !hasDate ? [] : allDay ? [-540] : kind === "todo" ? [0] : [30];

export const reminderPresets = (allDay: boolean) => (allDay ? [-540, 240, 3 * DAY_MINUTES - 540] : [0, 10, 30, 60, DAY_MINUTES]);

export const reminderLabel = (minutes: number, allDay: boolean) => {
  if (allDay) {
    // 相对当天 0 点：先算在哪天、几点。
    const days = Math.max(0, Math.ceil(minutes / DAY_MINUTES));
    const clock = clockText(days * DAY_MINUTES - minutes);
    return `${days === 0 ? "当天" : days === 1 ? "前一天" : `提前 ${days} 天`} ${clock}`;
  }
  if (minutes === 0) return "准时";
  if (minutes % DAY_MINUTES === 0) return `提前 ${minutes / DAY_MINUTES} 天`;
  if (minutes % 60 === 0) return `提前 ${minutes / 60} 小时`;
  return `提前 ${minutes} 分钟`;
};

/** 全天内容的自定义提醒：提前几天、几点。 */
export const allDayReminder = (days: number, time: string) => days * DAY_MINUTES - clockMinutes(time);

export const normalizeReminders = (values: number[]) => [...new Set(values)].sort((a, b) => b - a).slice(0, MAX_REMINDERS);

// ---------- 改期 ----------

export interface EntryTimes {
  startDate: string | null;
  startTime: string | null;
  endDate: string | null;
  endTime: string | null;
}

/** 把一次内容整体平移到另一天；`hour` 为拖到周视图的某个时段（保留分钟），`null` 为拖到“全天”那一行。 */
export const moveTimes = (times: EntryTimes, days: number, hour?: number | null): EntryTimes => {
  if (!times.startDate) return times;
  const startDate = addDays(times.startDate, days);
  const span = times.endDate ? daysBetween(times.startDate, times.endDate) : 0;
  if (hour === null) return { startDate, startTime: null, endDate: span ? addDays(startDate, span) : null, endTime: null };
  if (hour === undefined || (!times.startTime && span)) {
    return { ...times, startDate, endDate: span ? addDays(startDate, span) : null };
  }
  const start = hour * 60 + (times.startTime ? clockMinutes(times.startTime) % 60 : 0);
  if (!times.startTime || !times.endTime) return { startDate, startTime: clockText(start), endDate: null, endTime: null };
  const duration = span * DAY_MINUTES + clockMinutes(times.endTime) - clockMinutes(times.startTime);
  const end = start + duration;
  const endDays = Math.floor(end / DAY_MINUTES);
  return {
    startDate,
    startTime: clockText(start),
    endDate: endDays ? addDays(startDate, endDays) : null,
    endTime: clockText(end % DAY_MINUTES)
  };
};

/** 某一次的起止（重复内容的 `endDate` 换成这一次的）。 */
export const occurrenceTimes = (entry: FamilyEntry, startDate: string | null, endDate: string | null): EntryTimes => ({
  startDate,
  startTime: entry.startTime,
  endDate: endDate && endDate !== startDate ? endDate : null,
  endTime: entry.endTime
});

const TIME_KEYS = ["startDate", "startTime", "endDate", "endTime"] as const;

/** 只留有变化的时间字段；结束日期总是跟着开始日期一起传，避免服务端再平移一次。 */
export const timesPatch = (before: EntryTimes, after: EntryTimes): EntryPatch => {
  const patch: EntryPatch = {};
  for (const key of TIME_KEYS) if (before[key] !== after[key]) patch[key] = after[key];
  if (Object.keys(patch).length) patch.endDate = after.endDate;
  return patch;
};

// ---------- 日历 ----------

export interface DayItem {
  key: string;
  row: FamilyOccurrenceRow;
  entry: FamilyEntry;
  /** 这一天是这一次的第几天（0 为第一天）。 */
  index: number;
  allDay: boolean;
  /** 当天内开始的时刻；全天、跨天的后续几天为空。 */
  time: string;
}

/** 按天归类：跨多天的每天都有一条；同一天内全天的在前，其余按时间。 */
export const bucketByDay = (
  rows: FamilyOccurrenceRow[],
  entryOf: (id: string) => FamilyEntry | undefined,
  from: string,
  to: string
) => {
  const buckets = new Map<string, DayItem[]>();
  for (const row of rows) {
    const entry = entryOf(row.entryId);
    if (!entry) continue;
    const span = daysBetween(row.startDate, row.endDate);
    for (let index = 0; index <= span; index += 1) {
      const day = addDays(row.startDate, index);
      if (day < from || day > to) continue;
      const time = index === 0 ? entry.startTime ?? "" : "";
      const item = { key: `${row.entryId}|${row.occurrence}|${index}`, row, entry, index, allDay: !entry.startTime || index > 0, time };
      const list = buckets.get(day);
      if (list) list.push(item);
      else buckets.set(day, [item]);
    }
  }
  for (const list of buckets.values()) {
    list.sort(
      (a, b) =>
        a.time.localeCompare(b.time) ||
        a.row.startDate.localeCompare(b.row.startDate) ||
        a.entry.createdAt.localeCompare(b.entry.createdAt)
    );
  }
  return buckets;
};

// ---------- 待办 ----------

export interface TodoItem {
  key: string;
  entry: FamilyEntry;
  occurrence: string;
  date: string | null;
  overdue: boolean;
  done: FamilyCompletion | null;
}

export interface TodoGroup {
  key: "overdue" | "today" | "later" | "undated";
  label: string;
  items: TodoItem[];
}

export const groupTodos = (rows: FamilyTodoRow[], entryOf: (id: string) => FamilyEntry | undefined, today: string): TodoGroup[] => {
  const groups: TodoGroup[] = [
    { key: "overdue", label: "已逾期", items: [] },
    { key: "today", label: "今天", items: [] },
    { key: "later", label: "之后", items: [] },
    { key: "undated", label: "没有日期", items: [] }
  ];
  for (const row of rows) {
    const entry = entryOf(row.entryId);
    if (!entry) continue;
    const item: TodoItem = {
      key: `${row.entryId}|${row.occurrence}`,
      entry,
      occurrence: row.occurrence,
      date: row.date,
      overdue: row.overdue,
      done: null
    };
    const index = row.overdue ? 0 : !row.date ? 3 : row.date <= today ? 1 : 2;
    groups[index].items.push(item);
  }
  return groups.filter(group => group.items.length);
};

/** 最近完成的待办，新的在前；`since` 为 UTC 时间。 */
export const recentDone = (board: FamilyBoard, entryOf: (id: string) => FamilyEntry | undefined, since: string): TodoItem[] =>
  board.completions
    .flatMap(done => {
      const entry = entryOf(done.entryId);
      if (!done.doneAt || done.doneAt < since || entry?.kind !== "todo") return [];
      const date = done.occurrence === ONCE ? entry.startDate : done.occurrence;
      return [{ key: `${done.entryId}|${done.occurrence}`, entry, occurrence: done.occurrence, date, overdue: false, done }];
    })
    .sort((a, b) => (b.done.doneAt ?? "").localeCompare(a.done.doneAt ?? ""));

// ---------- 编辑 ----------

/** 编辑框里的内容；空字符串表示没有填。 */
export interface EntryDraft {
  kind: EntryKind;
  title: string;
  location: string;
  note: string;
  allDay: boolean;
  startDate: string;
  startTime: string;
  endDate: string;
  endTime: string;
  freq: "" | RuleFreq;
  interval: number;
  weekdays: number[];
  until: string;
  people: string[];
  reminders: number[];
}

export const emptyDraft = (kind: EntryKind, date: string): EntryDraft => ({
  kind,
  title: "",
  location: "",
  note: "",
  allDay: true,
  startDate: date,
  startTime: "",
  endDate: "",
  endTime: "",
  freq: "",
  interval: 1,
  weekdays: [],
  until: "",
  people: [],
  reminders: defaultReminders(kind, Boolean(date), true)
});

/** 由已有内容得到草稿；`single` 为只改这一次的起止日期（不带重复规则）。 */
export const draftOf = (entry: FamilyEntry, single: { startDate: string; endDate: string } | null = null): EntryDraft => {
  const times = single
    ? occurrenceTimes(entry, single.startDate, single.endDate)
    : { startDate: entry.startDate, startTime: entry.startTime, endDate: entry.endDate, endTime: entry.endTime };
  const rule = single ? null : entry.rule;
  return {
    kind: entry.kind,
    title: entry.title,
    location: entry.location,
    note: entry.note,
    allDay: !entry.startTime,
    startDate: times.startDate ?? "",
    startTime: times.startTime ?? "",
    endDate: times.endDate ?? "",
    endTime: times.endTime ?? "",
    freq: rule?.freq ?? "",
    interval: rule?.interval ?? 1,
    weekdays: rule?.weekdays ?? [],
    until: rule?.until ?? "",
    people: [...entry.people],
    reminders: [...entry.reminders]
  };
};

export type EntryFields = Required<Omit<EntryPatch, "noteRev">>;

/** 草稿换成要提交的字段：去掉当前类型与是否全天下不适用的内容。 */
export const fieldsOf = (draft: EntryDraft): EntryFields => {
  const dated = Boolean(draft.startDate);
  const timed = dated && !draft.allDay && Boolean(draft.startTime);
  const event = draft.kind === "event";
  const endDate = event && dated && draft.endDate && draft.endDate !== draft.startDate ? draft.endDate : null;
  return {
    kind: draft.kind,
    title: draft.title.trim(),
    location: event ? draft.location.trim() : "",
    note: draft.note.trimEnd(),
    startDate: draft.startDate || null,
    startTime: timed ? draft.startTime : null,
    endDate,
    endTime: event && timed && draft.endTime ? draft.endTime : null,
    rule:
      dated && draft.freq
        ? {
            freq: draft.freq,
            interval: draft.freq === "weekly" || draft.freq === "monthly" ? draft.interval : 1,
            weekdays: draft.freq === "weekly" ? [...draft.weekdays].sort((a, b) => a - b) : [],
            until: draft.until || null
          }
        : null,
    people: [...draft.people],
    reminders: dated ? normalizeReminders(draft.reminders) : []
  };
};

/** 保存前的检查，返回要显示的错误；服务端还会再校验一遍。 */
export const draftError = (draft: EntryDraft) => {
  if (!draft.title.trim()) return "请填写标题";
  if (draft.kind === "event" && !draft.startDate) return "日程需要日期";
  if (!draft.startDate) return draft.freq ? "重复的待办需要日期" : "";
  if (!draft.allDay && !draft.startTime) return draft.kind === "event" ? "请选择开始时间，或勾选“全天”" : "请选择时间，或取消时间";
  if (draft.kind === "event") {
    if (draft.endDate && draft.endDate < draft.startDate) return "结束日期不能早于开始日期";
    const sameDay = !draft.endDate || draft.endDate === draft.startDate;
    if (!draft.allDay && draft.endTime && sameDay && draft.endTime <= draft.startTime) return "结束时间需晚于开始时间";
    if (!draft.allDay && !draft.endTime && !sameDay) return "请填写结束时间";
  }
  if (draft.freq && draft.until && draft.until < draft.startDate) return "重复的结束日期不能早于开始日期";
  return "";
};

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** 两份字段的差别；时间只要有一项变化，结束日期就一起传（否则服务端会按原来的跨度平移）。 */
export const patchBetween = (before: EntryFields, after: EntryFields): EntryPatch => {
  const patch: Record<string, unknown> = {};
  for (const key of Object.keys(after) as Array<keyof EntryFields>) {
    if (!same(before[key], after[key])) patch[key] = after[key];
  }
  if ("startDate" in patch) patch.endDate = after.endDate;
  return patch as EntryPatch;
};

/** 在“只改这一次”与“全部”之间切换时，保留已经改过的内容；日期与重复规则换成新范围的。 */
export const switchDraft = (from: EntryDraft, edited: EntryDraft, to: EntryDraft): EntryDraft => {
  const next = { ...to } as Record<string, unknown>;
  for (const key of ["kind", "title", "location", "note", "allDay", "startTime", "endTime", "people", "reminders"] as const) {
    if (!same(from[key], edited[key])) next[key] = edited[key];
  }
  return next as unknown as EntryDraft;
};
