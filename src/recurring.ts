// 循环提醒的规则展示、表单草稿、校验与提交载荷，新建与编辑共用。
import { lunarDayName, lunarMonthName, lunarYearOf } from "./lunar";
import { normalizeTags } from "./tasks";
import type { RecurringMode, RecurringTask, RepeatOptions, RestPeriod } from "./types";
import {
  WEEKDAY_MASK_ALL,
  WEEKDAY_MASK_WORKDAYS,
  firstWeekday,
  formatWeekdayMask,
  resolveWeekdayMask
} from "./weekdays";

export const recurringModeOptions: { value: RecurringMode; label: string }[] = [
  { value: "INTERVAL_RANGE", label: "区间间隔" },
  { value: "DAILY", label: "每天固定时间" },
  { value: "WORKDAY", label: "法定工作日" },
  { value: "WEEKLY", label: "每周固定时间" },
  { value: "MONTHLY", label: "每月固定时间" },
  { value: "MONTHLY_LAST_DAY", label: "每月最后一天" },
  { value: "MONTHLY_LAST_WORKDAY", label: "每月最后一个工作日" },
  { value: "YEARLY", label: "每年（公历）" },
  { value: "LUNAR_YEARLY", label: "每年（农历）" },
  { value: "EVERY_N_WEEKS", label: "每隔几周" },
  { value: "EVERY_N_MONTHS", label: "每隔几个月" },
  { value: "CRON", label: "Cron 表达式" },
];

/**
 * v3.2.0 新增、参数存在 `repeatOptions` 里的模式。云端模式下服务端要声明支持
 * `recurring.repeatOptions` 才能使用（见 `cloudMode.ts` 的 `supportsSyncFeature`）。
 */
export const REPEAT_OPTIONS_MODES: readonly RecurringMode[] = ["YEARLY", "LUNAR_YEARLY", "EVERY_N_WEEKS", "EVERY_N_MONTHS"];

export const usesRepeatOptions = (mode?: string | null) =>
  REPEAT_OPTIONS_MODES.includes(mode as RecurringMode);

/** 云端服务端不支持附加参数时选择新模式的提示。 */
export const REPEAT_OPTIONS_UNSUPPORTED_HINT =
  "当前云端服务版本过低，不支持这种重复规则，请先将服务端升级到 v3.2.0 或以上";

/**
 * 模式下拉的选项：服务端不支持附加参数时，新模式置灰并注明（当前已选中的仍可显示）。
 */
export const recurringModeChoices = (repeatOptionsSupported: boolean) =>
  recurringModeOptions.map(option => {
    const disabled = !repeatOptionsSupported && usesRepeatOptions(option.value);
    return { ...option, disabled, label: disabled ? `${option.label}（需升级服务端）` : option.label };
  });

/** 间隔范围，与后端 `recurrence::extended` 一致。 */
export const MIN_REPEAT_INTERVAL = 2;
export const MAX_WEEK_INTERVAL = 52;
export const MAX_MONTH_INTERVAL = 12;

/** 本版本按模式管理的附加参数键；其他键（更新版本加入的参数）原样带回。 */
const RULE_OPTION_KEYS = [
  "month",
  "leap",
  "includeLeap",
  "interval",
  "anchor",
  "advanceDays",
  "advanceWorkday",
  "sinceYear",
  "workdayOnly",
  "todoOnTrigger",
  "restPeriods",
];

/** 休息时段（v3.2.19）最多几段，与后端 `recurrence::rest::MAX_REST_PERIODS` 一致。 */
export const MAX_REST_PERIODS = 6;

export const REST_PERIODS_HINT = "落在休息时段的提醒直接跳过，结束后不补，其余仍按原来的间隔";

const DEFAULT_REST_PERIODS: RestPeriod[] = [
  { start: "12:00", end: "14:00" },
  { start: "18:00", end: "19:00" },
  { start: "22:00", end: "08:00" },
];

/** 点“添加时段”时的初始值：依次给出午休、晚饭、夜间中还没用过的。 */
export const nextRestPeriod = (current: RestPeriod[]): RestPeriod => ({
  ...(DEFAULT_REST_PERIODS.find(item => !current.some(period => period.start === item.start)) ?? DEFAULT_REST_PERIODS[0]),
});

/** 从附加参数中读出休息时段，格式不对的忽略。 */
export const restPeriodsOf = (options?: RepeatOptions | null): RestPeriod[] =>
  (Array.isArray(options?.restPeriods) ? options.restPeriods : [])
    .filter(item => typeof item?.start === "string" && typeof item?.end === "string")
    .map(item => ({ start: item.start.slice(0, 5), end: item.end.slice(0, 5) }));

/** 如“12:00 - 14:00、18:00 - 19:00 不提醒”，没有时为空；与后端 `describe_rest` 一致。 */
export const formatRestPeriods = (periods: RestPeriod[]) =>
  periods.length ? `${periods.map(item => `${item.start} - ${item.end}`).join("、")} 不提醒` : "";

/**
 * 可以勾选“仅法定工作日生效”（v3.2.3）的模式：除法定工作日、每月最后一个工作日（本身已按工作日计算）
 * 外的全部已知模式，与后端 `RepeatMode::supports_workday_only` 一致。
 */
export const supportsWorkdayOnly = (mode?: string | null) =>
  Boolean(mode) &&
  mode !== "WORKDAY" &&
  mode !== "MONTHLY_LAST_WORKDAY" &&
  recurringModeOptions.some(option => option.value === mode);

/** 循环提醒是否勾选了“仅法定工作日生效”且本模式支持。 */
export const isWorkdayOnly = (task: Pick<RecurringTask, "repeatMode" | "repeatOptions">) =>
  supportsWorkdayOnly(task.repeatMode) && task.repeatOptions?.workdayOnly === true;

export const WORKDAY_ONLY_HINT = "遇法定节假日和周末跳过，调休上班日照常提醒";

/**
 * 可以勾选“到点生成便签待办”（v3.2.8）的模式：区间间隔一天触发多次，不提供；
 * 与后端 `RepeatMode::supports_todo_on_trigger` 一致。
 */
export const supportsTodoOnTrigger = (mode?: string | null) =>
  Boolean(mode) && mode !== "INTERVAL_RANGE" && recurringModeOptions.some(option => option.value === mode);

/** 循环提醒是否勾选了“到点生成便签待办”且本模式支持（v3.2.8）。 */
export const isTodoOnTrigger = (task: Pick<RecurringTask, "repeatMode" | "repeatOptions">) =>
  supportsTodoOnTrigger(task.repeatMode) && task.repeatOptions?.todoOnTrigger === true;

export const TODO_ON_TRIGGER_HINT = "到点时新建一条待办：标题为提醒描述，当天 17:30 截止（晚于 17:30 则次日），出现在便签集合；一天最多一条，删掉的不会再生成";

/** 提前提醒避开非工作日（v3.2.22）的说明，与后端 `recurrence::extended::shift_to_workday` 一致。 */
export const ADVANCE_WORKDAY_HINT = "提前的那天是周末或法定节假日时继续往前，在最近的工作日提醒";

/** 提前提醒（v3.2.0）可选的天数。 */
export const ADVANCE_DAY_OPTIONS = [1, 2, 3, 7, 14, 30];

/**
 * 本模式最多可提前几天，与后端 `recurrence::extended::max_advance_days` 一致；不支持时为 0。
 * 每月类最多 14 天，每隔 N 周为 7N - 1 天，每隔几个月与每年类最多 30 天。
 */
export const maxAdvanceDays = (mode: RecurringMode | string, weekInterval = MIN_REPEAT_INTERVAL) => {
  switch (mode) {
    case "MONTHLY":
    case "MONTHLY_LAST_DAY":
    case "MONTHLY_LAST_WORKDAY":
      return 14;
    case "EVERY_N_WEEKS":
      return Math.min(30, Math.max(MIN_REPEAT_INTERVAL, weekInterval) * 7 - 1);
    case "EVERY_N_MONTHS":
    case "YEARLY":
    case "LUNAR_YEARLY":
      return 30;
    default:
      return 0;
  }
};

/** 草稿当前模式下可选的提前天数。 */
export const advanceDayChoices = (draft: Pick<RecurringDraft, "mode" | "weekInterval">) => {
  const max = maxAdvanceDays(draft.mode, draft.weekInterval);
  return ADVANCE_DAY_OPTIONS.filter(days => days <= max);
};

/** 草稿实际生效的提前天数：本模式不支持时为 0。 */
const effectiveAdvanceDays = (draft: RecurringDraft) =>
  draft.advanceDays > 0 && draft.advanceDays <= maxAdvanceDays(draft.mode, draft.weekInterval) ? draft.advanceDays : 0;

/** 公历月份的最多天数（按闰年算，2 月为 29 天）。 */
export const maxSolarDay = (month: number) => (month === 2 ? 29 : [4, 6, 9, 11].includes(month) ? 30 : 31);

/**
 * 本版本是否认识这个循环模式。不认识的模式来自更新版本的设备：后端不触发也不改写，
 * 界面上标为“需升级”，也不允许编辑（编辑表单会把它改成某个已知模式，覆盖新版本的规则）。
 */
export const isSupportedRecurringMode = (mode?: string | null) =>
  recurringModeOptions.some(item => item.value === mode);

/** 重复次数上限，与后端 MAX_REPEAT_COUNT 一致。 */
export const MAX_REPEAT_COUNT = 9999;

const datePart = (value?: string | null) => (value ? value.slice(0, 10) : "");

/**
 * 是否已到结束条件（v2.2，与后端 has_ended 一致）：剩余次数用完，或下次触发晚于结束日期当天。
 * 已结束的提醒同时是暂停状态（旧版本也会停止提醒），界面上显示为“已结束”。
 */
export const isRecurringEnded = (task: Pick<RecurringTask, "remainingCount" | "endsOn" | "nextTrigger">) => {
  if (typeof task.remainingCount === "number" && task.remainingCount <= 0) {
    return true;
  }
  const end = datePart(task.endsOn);
  const next = datePart(task.nextTrigger);
  return Boolean(end && next && next > end);
};

/** 结束日期显示为“12月31日”，不是今年的带上年份。 */
const formatEndDate = (value: string, now: Date) => {
  const [year, month, day] = value.split("-").map(Number);
  if (!year || !month || !day) {
    return value;
  }
  return `${year === now.getFullYear() ? "" : `${year}年`}${month}月${day}日`;
};

/** 结束条件的简短说明，如“到 12月31日”“剩 3 次”；没有结束条件时返回空字符串。 */
export const formatRecurringEnd = (
  task: Pick<RecurringTask, "remainingCount" | "endsOn">,
  now = new Date()
) => {
  const parts: string[] = [];
  const end = datePart(task.endsOn);
  if (end) {
    parts.push(`到 ${formatEndDate(end, now)}`);
  }
  if (typeof task.remainingCount === "number") {
    parts.push(`剩 ${Math.max(0, task.remainingCount)} 次`);
  }
  return parts.join("，");
};

export type RecurringStatus = "unsupported" | "ended" | "paused" | "running";

export const recurringStatus = (
  task: Pick<RecurringTask, "repeatMode" | "isPaused" | "remainingCount" | "endsOn" | "nextTrigger">
): RecurringStatus => {
  if (!isSupportedRecurringMode(task.repeatMode)) return "unsupported";
  if (task.isPaused && isRecurringEnded(task)) return "ended";
  return task.isPaused ? "paused" : "running";
};

export const RECURRING_STATUS_LABELS: Record<RecurringStatus, string> = {
  unsupported: "需升级",
  ended: "已结束",
  paused: "已暂停",
  running: "运行中",
};

/** 能否“跳过本次”：运行中、本机认识的模式，且有下次触发时间。 */
export const canSkipRecurring = (task: Pick<RecurringTask, "isPaused" | "repeatMode" | "nextTrigger">) =>
  !task.isPaused && isSupportedRecurringMode(task.repeatMode) && Boolean(task.nextTrigger);

const pad2 = (value: number) => String(value).padStart(2, "0");
const localMinute = (date: Date) =>
  `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}T${pad2(date.getHours())}:${pad2(date.getMinutes())}`;

/** 临时提醒用的简短时间：今天 / 明天 / 月日（不是今年的带上年份）加钟点。 */
export const formatTempTime = (value: string, now = new Date()) => {
  const date = value.slice(0, 10);
  const clock = value.slice(11, 16);
  const today = localMinute(now).slice(0, 10);
  const tomorrowDate = new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1);
  const tomorrow = localMinute(tomorrowDate).slice(0, 10);
  if (date === today) return `今天 ${clock}`;
  if (date === tomorrow) return `明天 ${clock}`;
  const [year, month, day] = date.split("-").map(Number);
  if (!year || !month || !day) return value.replace("T", " ");
  return `${year === now.getFullYear() ? "" : `${year}年`}${month}月${day}日 ${clock}`;
};

/** 能否设置临时提醒（v2.2.4）：本机认识的模式即可，暂停、已结束的也能设置（临时提醒照常提醒）。 */
export const canSetTempReminder = (task: Pick<RecurringTask, "repeatMode">) =>
  isSupportedRecurringMode(task.repeatMode);

/**
 * 临时提醒的说明：`label` 如“临时 今天 08:45”，`replaces` 如“替代 09:00”（与临时提醒同一天时只写钟点）。
 * 没有临时提醒时返回 null。
 */
export const describeTempReminder = (
  task: Pick<RecurringTask, "tempTrigger" | "tempReplaces">,
  now = new Date()
) => {
  if (!task.tempTrigger) return null;
  const label = `临时 ${formatTempTime(task.tempTrigger, now)}`;
  let replaces = "";
  if (task.tempReplaces) {
    const sameDay = task.tempReplaces.slice(0, 10) === task.tempTrigger.slice(0, 10);
    replaces = `替代 ${sameDay ? task.tempReplaces.slice(11, 16) : formatTempTime(task.tempReplaces, now)}`;
  }
  return { label, replaces, text: replaces ? `${label} · ${replaces}` : label };
};

/**
 * 临时提醒对话框的默认时间（datetime-local，YYYY-MM-DDTHH:mm）：已有临时提醒时用它；
 * 否则取下次触发提前 15 分钟（已过时用下次触发本身）；没有将来的下次触发时取 1 小时后（取整到 5 分钟）。
 */
export const defaultTempReminderTime = (
  task: Pick<RecurringTask, "tempTrigger" | "nextTrigger" | "isPaused">,
  now = new Date()
) => {
  if (task.tempTrigger) return task.tempTrigger.slice(0, 16);
  const next = task.nextTrigger && !task.isPaused ? new Date(task.nextTrigger) : null;
  if (next && !Number.isNaN(next.getTime()) && next.getTime() > now.getTime()) {
    const earlier = new Date(next.getTime() - 15 * 60 * 1000);
    return localMinute(earlier.getTime() > now.getTime() ? earlier : next);
  }
  const later = new Date(now.getTime() + 60 * 60 * 1000);
  later.setSeconds(0, 0);
  later.setMinutes(Math.ceil(later.getMinutes() / 5) * 5);
  return localMinute(later);
};

export const formatRecurringMode = (mode?: RecurringMode | string | null) => {
  // 空值按区间间隔（旧数据的默认值）；其他不认识的模式不能冒充区间间隔。
  if (!mode) {
    return "区间间隔";
  }
  const resolved = recurringModeOptions.find(item => item.value === mode);
  return resolved ? resolved.label : "不支持的模式";
};

/** 每隔几周的周几说明：选了每天时为“每天”，否则如“的周一、三”。 */
const everyWeeksDays = (mask: number) =>
  (mask & WEEKDAY_MASK_ALL) === WEEKDAY_MASK_ALL ? "每天" : `的${formatWeekdayMask(mask)}`;

const dash = (value: unknown) => (value === undefined || value === null || value === "" ? "-" : String(value));

/**
 * 规则说明；设置了提前提醒（v3.2.0）时附注“（提前 N 天）”（避开非工作日时为“（提前 N 天，避开非工作日）”，v3.2.22），仅法定工作日（v3.2.3）时追加“ · 仅工作日”，
 * 到点生成便签待办（v3.2.8）时追加“ · 生成待办”，与后端 describe_rule 一致。
 */
export const formatRecurringRule = (task: RecurringTask) => {
  const base = formatBaseRule(task);
  const advance = task.repeatOptions?.advanceDays;
  const avoid = task.repeatOptions?.advanceWorkday === true ? "，避开非工作日" : "";
  const rule = typeof advance === "number" && advance > 0 ? `${base}（提前 ${advance} 天${avoid}）` : base;
  const workday = isWorkdayOnly(task) ? `${rule} · 仅工作日` : rule;
  return isTodoOnTrigger(task) ? `${workday} · 生成待办` : workday;
};

const formatBaseRule = (task: RecurringTask) => {
  const options = task.repeatOptions ?? {};
  switch (task.repeatMode) {
    case "YEARLY":
      return `每年 ${dash(options.month)} 月 ${dash(task.scheduleDay)} 日 ${task.scheduleTime || "-"}`;
    case "LUNAR_YEARLY": {
      const name = `${lunarMonthName(Number(options.month), options.leap === true)}${lunarDayName(Number(task.scheduleDay))}`;
      const suffix = options.includeLeap === true ? "（含闰月）" : "";
      return `每年农历${name}${suffix} ${task.scheduleTime || "-"}`;
    }
    case "EVERY_N_WEEKS":
      return `每 ${dash(options.interval)} 周${everyWeeksDays(
        resolveWeekdayMask(task.scheduleWeekdays, task.scheduleWeekday)
      )} ${task.scheduleTime || "-"}`;
    case "EVERY_N_MONTHS": {
      const every = options.interval === 3 ? "每季度" : `每 ${dash(options.interval)} 个月`;
      return `${every} ${dash(task.scheduleDay)} 日 ${task.scheduleTime || "-"}`;
    }
    case "DAILY":
      return `每天 ${task.scheduleTime || "-"}`;
    case "WEEKLY":
      return `${formatWeekdayMask(resolveWeekdayMask(task.scheduleWeekdays, task.scheduleWeekday))} ${task.scheduleTime || "-"}`;
    case "WORKDAY":
      return `法定工作日 ${task.scheduleTime || "-"}`;
    case "MONTHLY":
      return `每月 ${task.scheduleDay || "-"} 日 ${task.scheduleTime || "-"}`;
    case "MONTHLY_LAST_DAY":
      return `每月最后一天 ${task.scheduleTime || "-"}`;
    case "MONTHLY_LAST_WORKDAY":
      return `每月最后一个工作日 ${task.scheduleTime || "-"}`;
    case "CRON":
      return task.cronExpression || "-";
    case "INTERVAL_RANGE": {
      const start = task.startTime || "00:00";
      const end = task.endTime || "23:59";
      const rest = formatRestPeriods(restPeriodsOf(task.repeatOptions));
      return `每 ${task.intervalMinutes} 分钟（${start} - ${end}${rest ? `，${rest}` : ""}）`;
    }
    default:
      return `不支持的循环模式（${task.repeatMode}），请升级应用`;
  }
};

/** 依赖法定节假日数据的模式（法定工作日、每月最后一个工作日）。 */
export const dependsOnHolidays = (mode?: string | null) => mode === "WORKDAY" || mode === "MONTHLY_LAST_WORKDAY";

/** 循环提醒是否依赖法定节假日数据：工作日类模式，或勾选了“仅法定工作日生效”（v3.2.3）。 */
export const taskDependsOnHolidays = (task: Pick<RecurringTask, "repeatMode" | "repeatOptions">) =>
  dependsOnHolidays(task.repeatMode) || isWorkdayOnly(task);

/** 节假日数据覆盖的年份范围，如“2025–2027 年”；为空时返回“暂无”。 */
export const formatYearRange = (years: number[]) => {
  if (!years.length) {
    return "暂无";
  }
  const sorted = [...years].sort((a, b) => a - b);
  return sorted.length > 1 ? `${sorted[0]}–${sorted[sorted.length - 1]} 年` : `${sorted[0]} 年`;
};

export const formatWorkdayHint = (years: number[]) => {
  // 数据可能来自内置或在线更新，统一说“已有”。
  const coverage = years.length
    ? `已有 ${formatYearRange(years)}安排，其他年份按周一至周五`
    : "暂无节假日数据，按周一至周五";
  return `跳过法定节假日，调休上班日照常提醒（${coverage}）`;
};

export const formatMonthEndWorkdayHint = (years: number[]) => {
  const coverage = years.length ? `已有 ${formatYearRange(years)}安排` : "暂无节假日数据，按周一至周五";
  return `月末遇周末或法定节假日时提前到之前最近的工作日（${coverage}）`;
};

/** 法定工作日提醒提前多少天提示节假日数据缺失。 */
export const HOLIDAY_LOOKAHEAD_DAYS = 30;

/**
 * 从 `from` 起 `lookaheadDays` 天内第一个没有内置节假日数据的年份；都已覆盖时返回 null。
 * `years` 为空视为数据尚未加载，不提示。
 */
export const firstUncoveredHolidayYear = (
  from: Date,
  years: number[],
  lookaheadDays = HOLIDAY_LOOKAHEAD_DAYS
): number | null => {
  if (!years.length || Number.isNaN(from.getTime())) {
    return null;
  }
  const until = new Date(from.getTime());
  until.setDate(until.getDate() + lookaheadDays);
  for (let year = from.getFullYear(); year <= until.getFullYear(); year += 1) {
    if (!years.includes(year)) {
      return year;
    }
  }
  return null;
};

const holidayWarningText = (year: number) => `${year} 年节假日安排尚未内置，暂按周一至周五计算`;

/** 运行中的法定工作日提醒在下次触发后 30 天内遇到未内置的年份时返回提示文案。 */
export const workdayHolidayWarning = (
  task: Pick<RecurringTask, "repeatMode" | "isPaused" | "nextTrigger"> & Partial<Pick<RecurringTask, "repeatOptions">>,
  years: number[],
  now = new Date()
): string | null => {
  if (!taskDependsOnHolidays({ repeatMode: task.repeatMode, repeatOptions: task.repeatOptions }) || task.isPaused) {
    return null;
  }
  const next = task.nextTrigger ? new Date(task.nextTrigger) : now;
  const from = Number.isNaN(next.getTime()) || next < now ? now : next;
  const year = firstUncoveredHolidayYear(from, years);
  return year === null ? null : holidayWarningText(year);
};

/** 新建或编辑法定工作日提醒时，从现在起 30 天内遇到未内置的年份时返回提示文案。 */
export const workdayDraftWarning = (years: number[], now = new Date()): string | null => {
  const year = firstUncoveredHolidayYear(now, years);
  return year === null ? null : holidayWarningText(year);
};

export interface RecurringDraft {
  description: string;
  mode: RecurringMode;
  intervalMinutes: number;
  startTime: string;
  endTime: string;
  scheduleTime: string;
  scheduleWeekdays: number;
  scheduleDay: number;
  cronExpression: string;
  /** 标签（v2.1）。 */
  tags: string[];
  /** 结束日期（v2.2，YYYY-MM-DD），空为不限。 */
  endsOn: string;
  /** 次数（v2.2）：新建时为“共几次”，编辑时为“还剩几次”；null 为不限。 */
  count: number | null;
  /** 每年（公历 / 农历）的月份（v3.2.0）；日沿用 scheduleDay。 */
  scheduleMonth: number;
  /** 农历：目标为闰月。 */
  lunarLeap: boolean;
  /** 农历：闰月也提醒。 */
  lunarIncludeLeap: boolean;
  /** 每隔几周。 */
  weekInterval: number;
  /** 起始周的周一（YYYY-MM-DD）。 */
  weekAnchor: string;
  /** 每隔几个月。 */
  monthInterval: number;
  /** 起始月（YYYY-MM）。 */
  monthAnchor: string;
  /** 提前几天再提醒一次（v3.2.0），0 为不提前。 */
  advanceDays: number;
  /** 提前提醒避开非工作日（v3.2.22）：提前的那天不是法定工作日时继续往前；不提前时保留勾选，提交时不写入。 */
  advanceWorkday: boolean;
  /** 每年类的起始年份（v3.2.0），用于“第 N 周年”；null 为不填。 */
  sinceYear: number | null;
  /** 仅法定工作日生效（v3.2.3）；切到不支持的模式时保留勾选，提交时不写入。 */
  workdayOnly: boolean;
  /** 到点生成便签待办（v3.2.8）；切到不支持的模式时保留勾选，提交时不写入。 */
  todoOnTrigger: boolean;
  /** 区间间隔的休息时段（v3.2.19）；切到其他模式时保留，提交时不写入。 */
  restPeriods: RestPeriod[];
  /** 编辑时原有的附加参数：提交时保留其中本版本不管理的键。 */
  baseOptions: RepeatOptions | null;
}

/** 本地日期 YYYY-MM-DD。 */
const localDate = (date: Date) => `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}`;

/** 某天所在周的周一（YYYY-MM-DD）。 */
export const mondayOf = (date: Date) => {
  const monday = new Date(date.getFullYear(), date.getMonth(), date.getDate());
  monday.setDate(monday.getDate() - ((monday.getDay() + 6) % 7));
  return localDate(monday);
};

/** 某天所在月（YYYY-MM）。 */
export const monthOf = (date: Date) => localDate(date).slice(0, 7);

export interface AnchorOption {
  value: string;
  label: string;
}

/**
 * 起始周的选项：本周起的 8 周（“本周”“下周”“12月21日那周”）；当前值不在其中时放在最前面。
 * 只能从周一算起，所以值都是周一。
 */
export const weekAnchorOptions = (current: string, now = new Date()): AnchorOption[] => {
  const options: AnchorOption[] = [];
  const monday = new Date(`${mondayOf(now)}T00:00:00`);
  for (let index = 0; index < 8; index += 1) {
    const value = localDate(monday);
    const label =
      index === 0 ? "本周" : index === 1 ? "下周" : `${monday.getMonth() + 1}月${monday.getDate()}日那周`;
    options.push({ value, label });
    monday.setDate(monday.getDate() + 7);
  }
  if (current && !options.some(option => option.value === current)) {
    const [, month, day] = current.split("-").map(Number);
    options.unshift({ value: current, label: month && day ? `${month}月${day}日那周` : current });
  }
  return options;
};

/** 起始月的选项：本月起的 12 个月；当前值不在其中时放在最前面。 */
export const monthAnchorOptions = (current: string, now = new Date()): AnchorOption[] => {
  const options: AnchorOption[] = [];
  for (let index = 0; index < 12; index += 1) {
    const date = new Date(now.getFullYear(), now.getMonth() + index, 1);
    const value = monthOf(date);
    const label = index === 0 ? "本月" : `${date.getFullYear() === now.getFullYear() ? "" : `${date.getFullYear()}年`}${date.getMonth() + 1}月`;
    options.push({ value, label });
  }
  if (current && !options.some(option => option.value === current)) {
    const [year, month] = current.split("-").map(Number);
    options.unshift({ value: current, label: year && month ? `${year}年${month}月` : current });
  }
  return options;
};

export const createRecurringDraft = (now = new Date()): RecurringDraft => ({
  description: "",
  mode: "INTERVAL_RANGE",
  intervalMinutes: 60,
  startTime: "08:00",
  endTime: "17:30",
  scheduleTime: "09:00",
  scheduleWeekdays: WEEKDAY_MASK_WORKDAYS,
  scheduleDay: 1,
  cronExpression: "0 9 * * *",
  tags: [],
  endsOn: "",
  count: null,
  scheduleMonth: now.getMonth() + 1,
  lunarLeap: false,
  lunarIncludeLeap: false,
  weekInterval: 2,
  weekAnchor: mondayOf(now),
  monthInterval: 3,
  monthAnchor: monthOf(now),
  advanceDays: 0,
  advanceWorkday: false,
  sinceYear: null,
  workdayOnly: false,
  todoOnTrigger: false,
  restPeriods: [],
  baseOptions: null,
});

const optionNumber = (options: RepeatOptions, key: string): number | null => {
  const value = options[key];
  return typeof value === "number" && Number.isFinite(value) ? value : null;
};

export const draftFromRecurringTask = (task: RecurringTask, now = new Date()): RecurringDraft => {
  const options = task.repeatOptions ?? {};
  const fresh = createRecurringDraft(now);
  const interval = optionNumber(options, "interval");
  const anchor = typeof options.anchor === "string" ? options.anchor : "";
  return {
  description: task.description,
  mode: (task.repeatMode || "INTERVAL_RANGE") as RecurringMode,
  intervalMinutes: task.intervalMinutes,
  startTime: task.startTime ?? "",
  endTime: task.endTime ?? "",
  scheduleTime: task.scheduleTime ?? "09:00",
  scheduleWeekdays:
    resolveWeekdayMask(task.scheduleWeekdays, task.scheduleWeekday) || WEEKDAY_MASK_WORKDAYS,
  scheduleDay: task.scheduleDay ?? 1,
  cronExpression: task.cronExpression ?? "",
  tags: [...(task.tags ?? [])],
  endsOn: datePart(task.endsOn),
  count: typeof task.remainingCount === "number" ? task.remainingCount : null,
  scheduleMonth: optionNumber(options, "month") ?? fresh.scheduleMonth,
  lunarLeap: options.leap === true,
  lunarIncludeLeap: options.includeLeap === true,
  weekInterval: task.repeatMode === "EVERY_N_WEEKS" && interval ? interval : fresh.weekInterval,
  weekAnchor: task.repeatMode === "EVERY_N_WEEKS" && anchor ? anchor : fresh.weekAnchor,
  monthInterval: task.repeatMode === "EVERY_N_MONTHS" && interval ? interval : fresh.monthInterval,
  monthAnchor: task.repeatMode === "EVERY_N_MONTHS" && anchor ? anchor : fresh.monthAnchor,
  advanceDays: optionNumber(options, "advanceDays") ?? 0,
  advanceWorkday: options.advanceWorkday === true,
  sinceYear: optionNumber(options, "sinceYear"),
  workdayOnly: options.workdayOnly === true,
  todoOnTrigger: options.todoOnTrigger === true,
  restPeriods: restPeriodsOf(options),
  baseOptions: task.repeatOptions ? { ...task.repeatOptions } : null,
  };
};

/** 次数输入框清空时 v-model.number 给出空字符串，统一成 null。 */
const normalizeCount = (value: unknown): number | null =>
  typeof value === "number" && Number.isFinite(value) ? value : null;

/** 结束条件的校验；通过时返回 null。 */
const validateRecurringEnd = (draft: RecurringDraft): string | null => {
  if (draft.endsOn && !/^\d{4}-\d{2}-\d{2}$/.test(draft.endsOn)) {
    return "结束日期格式无效";
  }
  const count = normalizeCount(draft.count);
  if (count !== null && (!Number.isInteger(count) || count < 0 || count > MAX_REPEAT_COUNT)) {
    return `次数需为 0 到 ${MAX_REPEAT_COUNT} 之间的整数`;
  }
  return null;
};

/** 返回错误提示；通过校验时返回 null。 */
export const validateRecurringDraft = (draft: RecurringDraft): string | null =>
  validateRecurringRule(draft) ?? validateRecurringEnd(draft) ?? validateAdvance(draft);

const validSinceYear = (value: unknown): value is number => isIntegerIn(value, 1, 9999);

const validateAdvance = (draft: RecurringDraft): string | null => {
  if (
    (draft.mode === "YEARLY" || draft.mode === "LUNAR_YEARLY") &&
    typeof draft.sinceYear === "number" &&
    !validSinceYear(draft.sinceYear)
  ) {
    return "起始年份无效";
  }
  const max = maxAdvanceDays(draft.mode, draft.weekInterval);
  return draft.advanceDays > 0 && max > 0 && draft.advanceDays > max ? `提前天数最多 ${max} 天` : null;
};

/** 草稿是否勾选了“仅法定工作日生效”且本模式支持（v3.2.3）。 */
export const draftWorkdayOnly = (draft: RecurringDraft) => draft.workdayOnly && supportsWorkdayOnly(draft.mode);

/** 草稿是否勾选了“到点生成便签待办”且本模式支持（v3.2.8）。 */
export const draftTodoOnTrigger = (draft: RecurringDraft) => draft.todoOnTrigger && supportsTodoOnTrigger(draft.mode);

/** 草稿设置了休息时段且本模式支持（v3.2.19）。 */
export const draftHasRest = (draft: RecurringDraft) => draft.mode === "INTERVAL_RANGE" && draft.restPeriods.length > 0;

/** 编辑弹窗“更多选项”里当前模式可用的项（不适用的不列出），`active` 为已设置。 */
export const recurringMoreOptions = (draft: RecurringDraft, repeatOptionsSupported: boolean) => {
  const options: { label: string; active: boolean }[] = [];
  if (repeatOptionsSupported && draft.mode === "INTERVAL_RANGE") {
    options.push({ label: "休息时段", active: draftHasRest(draft) });
  }
  if (repeatOptionsSupported && supportsWorkdayOnly(draft.mode)) {
    options.push({ label: "仅法定工作日", active: draftWorkdayOnly(draft) });
  }
  options.push({ label: "结束条件", active: Boolean(draft.endsOn) || normalizeCount(draft.count) !== null });
  if (repeatOptionsSupported && supportsTodoOnTrigger(draft.mode)) {
    options.push({ label: "生成便签待办", active: draftTodoOnTrigger(draft) });
  }
  return options;
};

/** 草稿是否用到附加参数（新模式、设置了提前提醒、仅法定工作日、生成待办或休息时段）。 */
const needsRepeatOptions = (draft: RecurringDraft) =>
  usesRepeatOptions(draft.mode) ||
  effectiveAdvanceDays(draft) > 0 ||
  draftWorkdayOnly(draft) ||
  draftTodoOnTrigger(draft) ||
  draftHasRest(draft);

/** 保存前的校验：在草稿校验之外，云端服务端不支持附加参数时不能保存新模式。 */
export const validateRecurringForSave = (draft: RecurringDraft, repeatOptionsSupported: boolean): string | null =>
  validateRecurringDraft(draft) ??
  (needsRepeatOptions(draft) && !repeatOptionsSupported ? REPEAT_OPTIONS_UNSUPPORTED_HINT : null);

const validateRecurringRule = (draft: RecurringDraft): string | null => {
  switch (draft.mode) {
    case "INTERVAL_RANGE":
      if (!Number.isFinite(draft.intervalMinutes) || draft.intervalMinutes < 1) {
        return "间隔分钟数必须大于 0";
      }
      if (draft.startTime && draft.endTime && draft.startTime > draft.endTime) {
        return "开始时间不能晚于结束时间";
      }
      if (draft.restPeriods.some(item => !item.start || !item.end)) return "请填写休息时段的开始和结束时间";
      if (draft.restPeriods.some(item => item.start === item.end)) return "休息时段的开始和结束不能相同";
      return draft.restPeriods.length > MAX_REST_PERIODS ? `休息时段最多 ${MAX_REST_PERIODS} 段` : null;
    case "DAILY":
      return draft.scheduleTime ? null : "每日模式需要选择触发时间";
    case "WEEKLY":
      if (!draft.scheduleTime) {
        return "每周模式需要选择触发时间";
      }
      if (!(draft.scheduleWeekdays & WEEKDAY_MASK_ALL)) {
        return "每周模式至少需要选择一天";
      }
      return null;
    case "WORKDAY":
      return draft.scheduleTime ? null : "工作日模式需要选择触发时间";
    case "MONTHLY_LAST_DAY":
    case "MONTHLY_LAST_WORKDAY":
      return draft.scheduleTime ? null : "每月最后一天模式需要选择触发时间";
    case "MONTHLY":
      if (!draft.scheduleTime) {
        return "每月模式需要选择触发时间";
      }
      if (draft.scheduleDay < 1 || draft.scheduleDay > 31) {
        return "每月模式中的几号必须在 1 到 31 之间";
      }
      return null;
    case "CRON":
      return draft.cronExpression.trim() ? null : "Cron 表达式不能为空";
    case "YEARLY":
      if (!draft.scheduleTime) return "每年模式需要选择触发时间";
      if (!isIntegerIn(draft.scheduleMonth, 1, 12)) return "请选择月份";
      if (!isIntegerIn(draft.scheduleDay, 1, maxSolarDay(draft.scheduleMonth))) {
        return `${draft.scheduleMonth} 月没有 ${draft.scheduleDay} 日`;
      }
      return null;
    case "LUNAR_YEARLY":
      if (!draft.scheduleTime) return "农历每年模式需要选择触发时间";
      if (!isIntegerIn(draft.scheduleMonth, 1, 12)) return "请选择农历月份";
      if (!isIntegerIn(draft.scheduleDay, 1, 30)) return "农历日期需在初一到三十之间";
      return null;
    case "EVERY_N_WEEKS":
      if (!draft.scheduleTime) return "每隔几周模式需要选择触发时间";
      if (!(draft.scheduleWeekdays & WEEKDAY_MASK_ALL)) return "每隔几周模式至少需要选择一天";
      if (!isIntegerIn(draft.weekInterval, MIN_REPEAT_INTERVAL, MAX_WEEK_INTERVAL)) {
        return `间隔需为 ${MIN_REPEAT_INTERVAL} 到 ${MAX_WEEK_INTERVAL} 周`;
      }
      return /^\d{4}-\d{2}-\d{2}$/.test(draft.weekAnchor) ? null : "请选择起始周";
    case "EVERY_N_MONTHS":
      if (!draft.scheduleTime) return "每隔几个月模式需要选择触发时间";
      if (!isIntegerIn(draft.scheduleDay, 1, 31)) return "几号必须在 1 到 31 之间";
      if (!isIntegerIn(draft.monthInterval, MIN_REPEAT_INTERVAL, MAX_MONTH_INTERVAL)) {
        return `间隔需为 ${MIN_REPEAT_INTERVAL} 到 ${MAX_MONTH_INTERVAL} 个月`;
      }
      return /^\d{4}-\d{2}$/.test(draft.monthAnchor) ? null : "请选择起始月";
    default:
      return "未知的循环模式";
  }
};

const isIntegerIn = (value: unknown, min: number, max: number) =>
  typeof value === "number" && Number.isInteger(value) && value >= min && value <= max;

/** 提交用的附加参数：保留原有参数中本版本不管理的键，再写入当前模式用到的键；为空时为 null。 */
const buildRepeatOptions = (draft: RecurringDraft): RepeatOptions | null => {
  const options: RepeatOptions = {};
  for (const [key, value] of Object.entries(draft.baseOptions ?? {})) {
    if (!RULE_OPTION_KEYS.includes(key)) options[key] = value;
  }
  switch (draft.mode) {
    case "YEARLY":
      options.month = draft.scheduleMonth;
      if (validSinceYear(draft.sinceYear)) options.sinceYear = draft.sinceYear;
      break;
    case "LUNAR_YEARLY":
      options.month = draft.scheduleMonth;
      if (draft.lunarLeap) options.leap = true;
      else if (draft.lunarIncludeLeap) options.includeLeap = true;
      if (validSinceYear(draft.sinceYear)) options.sinceYear = draft.sinceYear;
      break;
    case "EVERY_N_WEEKS":
      options.interval = draft.weekInterval;
      options.anchor = draft.weekAnchor;
      break;
    case "EVERY_N_MONTHS":
      options.interval = draft.monthInterval;
      options.anchor = draft.monthAnchor;
      break;
    default:
      break;
  }
  const advance = effectiveAdvanceDays(draft);
  if (advance) options.advanceDays = advance;
  if (advance && draft.advanceWorkday) options.advanceWorkday = true;
  if (draftWorkdayOnly(draft)) options.workdayOnly = true;
  if (draftTodoOnTrigger(draft)) options.todoOnTrigger = true;
  if (draftHasRest(draft)) options.restPeriods = draft.restPeriods.map(item => ({ ...item }));
  return Object.keys(options).length ? options : null;
};

export const buildRecurringPayload = (draft: RecurringDraft) => {
  const payload = {
    description: draft.description.trim(),
    intervalMinutes: Math.max(1, draft.intervalMinutes || 1),
    startTime: null as string | null,
    endTime: null as string | null,
    repeatMode: draft.mode,
    scheduleTime: null as string | null,
    scheduleWeekday: null as number | null,
    scheduleWeekdays: null as number | null,
    scheduleDay: null as number | null,
    cronExpression: null as string | null,
    tags: normalizeTags(draft.tags ?? []),
    endsOn: draft.endsOn || null,
    remainingCount: normalizeCount(draft.count),
    repeatOptions: buildRepeatOptions(draft),
  };
  switch (draft.mode) {
    case "INTERVAL_RANGE":
      payload.startTime = draft.startTime || null;
      payload.endTime = draft.endTime || null;
      break;
    case "DAILY":
    case "WORKDAY":
    case "MONTHLY_LAST_DAY":
    case "MONTHLY_LAST_WORKDAY":
      payload.scheduleTime = draft.scheduleTime || null;
      break;
    case "WEEKLY":
      payload.scheduleTime = draft.scheduleTime || null;
      payload.scheduleWeekdays = draft.scheduleWeekdays & WEEKDAY_MASK_ALL;
      payload.scheduleWeekday = firstWeekday(payload.scheduleWeekdays);
      break;
    case "MONTHLY":
    case "YEARLY":
    case "LUNAR_YEARLY":
    case "EVERY_N_MONTHS":
      payload.scheduleTime = draft.scheduleTime || null;
      payload.scheduleDay = draft.scheduleDay;
      break;
    case "EVERY_N_WEEKS":
      payload.scheduleTime = draft.scheduleTime || null;
      payload.scheduleWeekdays = draft.scheduleWeekdays & WEEKDAY_MASK_ALL;
      payload.scheduleWeekday = firstWeekday(payload.scheduleWeekdays);
      break;
    case "CRON":
      payload.cronExpression = draft.cronExpression.trim() || null;
      break;
    default:
      break;
  }
  return payload;
};

const WEEKDAY_SHORT = ["日", "一", "二", "三", "四", "五", "六"];

/**
 * 草稿预览的下次触发时间，如“2026-09-25 周五 09:00、2027-09-15 周三 09:00”；
 * 今天、明天用相对说法，同一天的后几次只写时间，如“今天 15:00、16:00、明天 08:00”。
 */
export const formatTriggerPreview = (times: string[], now = new Date()) => {
  const today = localDate(now);
  const tomorrow = localDate(new Date(now.getFullYear(), now.getMonth(), now.getDate() + 1));
  let previous = "";
  return times
    .map(value => {
      const date = value.slice(0, 10);
      const time = value.slice(11, 16);
      if (date === previous) return time;
      previous = date;
      if (date === today) return `今天 ${time}`;
      if (date === tomorrow) return `明天 ${time}`;
      const [year, month, day] = date.split("-").map(Number);
      return `${date} 周${WEEKDAY_SHORT[new Date(year, month - 1, day).getDay()]} ${time}`;
    })
    .join("、");
};

/**
 * 提前提醒（v3.2.0）弹窗中的说明，如“还有 3 天 · 12月8日 周二 20:00”；当天为“今天 20:00”。
 * `advanceOf` 为被提前的那一次的原定时间。
 */
export const formatAdvanceLabel = (advanceOf: string, now = new Date()) => {
  const [year, month, day] = advanceOf.slice(0, 10).split("-").map(Number);
  if (!year || !month || !day) return "";
  const target = new Date(year, month - 1, day);
  const today = new Date(now.getFullYear(), now.getMonth(), now.getDate());
  const days = Math.round((target.getTime() - today.getTime()) / 86_400_000);
  const clock = advanceOf.slice(11, 16);
  if (days <= 0) return `今天 ${clock}`;
  const date = `${year === now.getFullYear() ? "" : `${year}年`}${month}月${day}日 周${WEEKDAY_SHORT[target.getDay()]}`;
  return `还有 ${days} 天 · ${date} ${clock}`;
};

/**
 * 每年类提醒下一次是第几周年（v3.2.0），与后端 `recurrence::anniversary` 一致：公历按年份、
 * 农历按农历年，减去起始年份；没有起始年份或不足一年时为 null。
 */
export const anniversaryOf = (task: Pick<RecurringTask, "repeatMode" | "nextTrigger" | "repeatOptions">) => {
  const since = task.repeatOptions?.sinceYear;
  if (typeof since !== "number" || !task.nextTrigger) return null;
  const year =
    task.repeatMode === "YEARLY"
      ? Number(task.nextTrigger.slice(0, 4))
      : task.repeatMode === "LUNAR_YEARLY"
        ? lunarYearOf(task.nextTrigger)
        : null;
  if (!year) return null;
  const years = year - since;
  return years > 0 ? years : null;
};
