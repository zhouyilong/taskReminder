// 快速添加的识别（v3.2.27）：在通用的自然语言识别（`src/nlp.ts`）之上，加上时间段、日期段、全天与家人名称。纯函数。
import { lunarPartsOf } from "../../../lunar";
import { parseQuickInput } from "../../../nlp";
import type { RecurringDraft } from "../../../recurring";
import { WEEKDAY_MASK_WORKDAYS, weekdayBit } from "../../../weekdays";
import { addDays, defaultReminders, hm, isActive, normalizeReminders, toDate, weekdayOf, ymd } from "./logic";
import type { EntryKind, FamilyPerson, FamilyRule } from "./types";

export interface QuickEntry {
  title: string;
  kind: EntryKind;
  startDate: string | null;
  startTime: string | null;
  endDate: string | null;
  endTime: string | null;
  rule: FamilyRule | null;
  /** 文字里出现的家人（ID，按出现顺序）。 */
  people: string[];
  reminders: number[];
  /** 识别到但家庭日历不支持的内容。 */
  warning: string;
}

const NUM = "(?:\\d{1,2}|[零一二两三四五六七八九十]{1,3})";
const PERIOD = "(?:凌晨|早上|早晨|上午|中午|下午|傍晚|晚上|晚间|夜里|夜间)";
const TO = "\\s*(?:到|至|-|–|—|~|～)\\s*";
const CLOCK = `(?:\\d{1,2}\\s*[:：]\\s*\\d{2}|${NUM}\\s*[点时](?:\\s*(?:半|一刻|三刻|${NUM}\\s*分?))?)`;
const CLOCK_RANGE = new RegExp(`(${PERIOD})?\\s*(${CLOCK}|\\d{1,2})${TO}(${PERIOD})?\\s*(${CLOCK})`);
const DATE_RANGE = new RegExp(`(${NUM})\\s*月\\s*(${NUM})\\s*[日号]?${TO}(?:(${NUM})\\s*月\\s*)?(${NUM})\\s*[日号]`);
const WEEK_RANGE = new RegExp(`((?:下下|下|这|本)?(?:周|星期|礼拜)[一二三四五六日天])${TO}((?:下下|下|这|本)?(?:周|星期|礼拜)[一二三四五六日天])`);
const ALL_DAY = /(?:全天|一整天|整天)/;
/** 识别出的片段里，表示钟点与提醒的部分；去掉后还有剩余就是说了日期。 */
const NOT_DATE = new RegExp(`${PERIOD}?\\s*${CLOCK}|${PERIOD}|提前.*|截止(?:时间|日期)?(?:到|于|是)?|[Dd][Dd][Ll]|之前|以前|前|[:：\\s]`, "g");
const HAS_CLOCK = new RegExp(`${CLOCK}|${PERIOD}|[今明后][早晚]|[早晚]|分钟|小时|钟头`);

/** 通用识别里的标签、项目、优先级在家庭日历里没有，先换成私用区字符，原样留在标题里。 */
const MARKS = "#＃@＠!！";
const protect = (text: string) => text.replace(/[#＃@＠!！]/g, mark => String.fromCharCode(0xe000 + MARKS.indexOf(mark)));
const unprotect = (text: string) => text.replace(/[\ue000-\ue005]/g, mark => MARKS[mark.charCodeAt(0) - 0xe000]);

/** 单独识别一段文字里的时间（日期、钟点）。 */
const timeOf = (text: string, now: Date) => parseQuickInput(text, now).reminderTime;

/** “每月 31 日”等：从 `from` 起第一个有这一天的日子。 */
const nextDate = (from: string, match: (key: string) => boolean, limit = 800) => {
  for (let index = 0, key = from; index < limit; index += 1, key = addDays(key, 1)) if (match(key)) return key;
  return from;
};

interface Repeat {
  rule: FamilyRule | null;
  startDate: string;
  warning: string;
}

/** 循环提醒的草稿换成家庭日历的重复规则与第一次的日期。 */
const repeatOf = (draft: RecurringDraft, from: string): Repeat => {
  const rule = (freq: FamilyRule["freq"], extra: Partial<FamilyRule> = {}): FamilyRule => ({
    freq,
    interval: 1,
    weekdays: [],
    until: draft.endsOn || null,
    ...extra
  });
  const warning = draft.count ? "家庭日历不支持“共几次”，可在编辑框里设置结束日期" : "";
  const weekly = (mask: number, interval = 1): Repeat => {
    const weekdays = [1, 2, 3, 4, 5, 6, 7].filter(day => mask & weekdayBit(day));
    return {
      rule: rule("weekly", { interval, weekdays }),
      startDate: nextDate(from, key => weekdays.includes(weekdayOf(key))),
      warning
    };
  };
  const monthly = (day: number, interval = 1): Repeat => ({
    rule: rule("monthly", { interval }),
    startDate: nextDate(from, key => toDate(key).getDate() === day),
    warning
  });
  switch (draft.mode) {
    case "DAILY":
      return { rule: rule("daily"), startDate: from, warning };
    case "WORKDAY":
      return { ...weekly(WEEKDAY_MASK_WORKDAYS), warning: warning || "按周一至周五重复，不避开法定节假日" };
    case "WEEKLY":
      return weekly(draft.scheduleWeekdays);
    case "EVERY_N_WEEKS":
      return weekly(draft.scheduleWeekdays, draft.weekInterval);
    case "MONTHLY":
      return monthly(draft.scheduleDay);
    case "MONTHLY_LAST_DAY":
      return monthly(31);
    case "EVERY_N_MONTHS":
      return monthly(draft.scheduleDay, draft.monthInterval);
    case "YEARLY":
      return {
        rule: rule("yearly"),
        startDate: nextDate(
          from,
          key => toDate(key).getMonth() + 1 === draft.scheduleMonth && toDate(key).getDate() === draft.scheduleDay,
          1500
        ),
        warning
      };
    case "LUNAR_YEARLY":
      return {
        rule: rule("lunarYearly"),
        startDate: nextDate(from, key => {
          const lunar = lunarPartsOf(toDate(key));
          return Boolean(lunar && !lunar.leap && lunar.month === draft.scheduleMonth && lunar.day === draft.scheduleDay);
        }),
        warning
      };
    default:
      return { rule: null, startDate: from, warning: "家庭日历不支持这种重复方式，已按不重复处理" };
  }
};

/** 取出“@妈妈”：从文字里去掉。长名称优先，避免“大宝”先匹配到“大”。 */
const takeMentions = (text: string, people: FamilyPerson[]) => {
  const ids: string[] = [];
  let rest = text;
  for (const person of people) {
    for (const mark of ["@", "＠"]) {
      if (!rest.includes(`${mark}${person.name}`)) continue;
      rest = rest.split(`${mark}${person.name}`).join(" ");
      if (!ids.includes(person.id)) ids.push(person.id);
    }
  }
  return { rest, ids };
};

/** 标题里直接写的家人名称，按出现顺序；名称留在标题里。一个字的名称容易误认（“周”与“周报”），须写成“@周”。 */
const namesIn = (title: string, people: FamilyPerson[]) => {
  const found: Array<{ id: string; at: number }> = [];
  let probe = title;
  for (const person of people) {
    const at = [...person.name].length > 1 ? probe.indexOf(person.name) : -1;
    if (at < 0) continue;
    found.push({ id: person.id, at });
    probe = probe.split(person.name).join("\u0000".repeat(person.name.length));
  }
  return found.sort((a, b) => a.at - b.at).map(item => item.id);
};

/**
 * 识别一行输入。`defaultDate` 为没有说日期时用的那天（在日历上选中的日子），为空时待办没有日期。
 * 说了时间段、日期段或全天的归为日程，其余为待办；`kind` 为手动指定的类型。
 */
export const parseFamilyInput = (
  input: string,
  options: { people: FamilyPerson[]; now: Date; defaultDate?: string | null; kind?: EntryKind | null }
): QuickEntry => {
  const { now } = options;
  const today = ymd(now);
  const people = options.people.filter(isActive).sort((a, b) => b.name.length - a.name.length);
  const { rest, ids } = takeMentions(input.trim(), people);
  let text = protect(rest);
  let endTime: string | null = null;
  let endDate: string | null = null;
  let warning = "";

  const allDayWord = ALL_DAY.test(text);
  if (allDayWord) text = text.replace(ALL_DAY, " ");

  // 时间段：结束时间没有说上午下午时跟着开始时间，仍不晚于开始时再按下午算。
  const clocks = CLOCK_RANGE.exec(text);
  if (clocks) {
    const [whole, period = "", rawStart, endPeriod, rawEnd] = clocks;
    const start = /^\d+$/.test(rawStart) ? `${rawStart}点` : rawStart;
    const from = timeOf(`明天${period}${start}`, now);
    const candidates = endPeriod ? [endPeriod] : [period, "下午"];
    const to = candidates.map(part => timeOf(`明天${part}${rawEnd}`, now)).find(value => from && value && value > from);
    if (from && to) {
      endTime = hm(to);
      text = text.replace(whole, `${period}${start} `);
    }
  }

  // 日期段：“10月1日到3日”“周五到周日”（“每周一到周五”是重复，不在这里处理）。
  const dates = DATE_RANGE.exec(text);
  const weeks = dates ? null : WEEK_RANGE.exec(text);
  const range = dates
    ? { whole: dates[0], from: `${dates[1]}月${dates[2]}日`, to: `${dates[3] ?? dates[1]}月${dates[4]}日` }
    : weeks && !/[每逐]\s*(?:个)?\s*$/.test(text.slice(0, weeks.index))
      ? { whole: weeks[0], from: weeks[1], to: weeks[2] }
      : null;
  if (range) {
    const from = timeOf(range.from, now);
    const to = timeOf(range.to, now);
    if (from && to && ymd(to) > ymd(from)) {
      endDate = ymd(to);
      text = text.replace(range.whole, `${range.from} `);
    }
  }

  const parsed = parseQuickInput(text, now);
  const said = parsed.matches.join(" ");
  const saidClock = HAS_CLOCK.test(said);
  const at = parsed.dueTime ?? parsed.reminderTime;
  let startDate: string | null = null;
  let startTime: string | null = null;
  let rule: FamilyRule | null = null;
  let extraReminders: number[] = [];

  if (parsed.recurring) {
    startTime = saidClock ? parsed.recurring.scheduleTime : null;
    // 今天的这个时间已经过了，就从之后的第一次开始。
    const from = options.defaultDate && options.defaultDate > today ? options.defaultDate : today;
    const repeat = repeatOf(parsed.recurring, startTime && from === today && startTime <= hm(now) ? addDays(today, 1) : from);
    ({ rule, startDate, warning } = repeat);
    if (parsed.recurring.advanceDays) extraReminders = [parsed.recurring.advanceDays * 1440 - (startTime ? 0 : 540)];
  } else if (at) {
    startTime = saidClock ? hm(at) : null;
    startDate = ymd(at);
    const relative = /后|分钟|小时|钟头/.test(said);
    const saidDate = Boolean(said.replace(NOT_DATE, "").trim());
    if (!saidDate && !relative && options.defaultDate) startDate = options.defaultDate;
  } else {
    startDate = options.defaultDate ?? null;
  }
  if (!startTime) endTime = null;
  // 跨天而只说了开始时间：按全天处理。
  if (endDate && startTime && !endTime) startTime = null;
  if (endDate && startDate && endDate <= startDate) endDate = null;

  const kind = options.kind ?? (endTime || endDate || allDayWord ? "event" : "todo");
  if (kind === "event" && !startDate) startDate = today;
  if (kind === "todo") {
    endTime = null;
    endDate = null;
  }
  const leads = parsed.reminderOffsets ?? (parsed.leadMinutes === null ? [] : [parsed.leadMinutes]);
  const spoken = leads.map(minutes => (startTime ? minutes : minutes - 540));
  const base = spoken.length ? spoken : defaultReminders(kind, Boolean(startDate), !startTime);
  const title = unprotect(parsed.title).trim();
  return {
    title,
    kind,
    startDate,
    startTime,
    endDate,
    endTime,
    rule,
    people: [...new Set([...ids, ...namesIn(title, people)])],
    reminders: startDate ? normalizeReminders([...extraReminders, ...base]) : [],
    warning
  };
};
