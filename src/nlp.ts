// 自然语言输入解析：从“明天下午3点 交周报 #工作 @季度 !高”这类文本中识别提醒时间、
// 循环规则（含结束条件“共 10 次”“到 12月31日”）、标签、项目与优先级，剩余文本作为标题。
// 纯函数，规则 + 正则覆盖常见中文表达。
import { normalizeOffsets } from "./due";
import { lunarDayName, lunarMonthName } from "./lunar";
import {
  MAX_MONTH_INTERVAL,
  MAX_REPEAT_COUNT,
  MAX_WEEK_INTERVAL,
  MIN_REPEAT_INTERVAL,
  createRecurringDraft,
  formatRecurringEnd,
  maxAdvanceDays,
  maxSolarDay,
  type RecurringDraft
} from "./recurring";
import { WEEKDAY_MASK_ALL, WEEKDAY_MASK_WEEKEND, formatWeekdayMask, weekdayBit } from "./weekdays";

export type Priority = 0 | 1 | 2 | 3;

export interface ParsedInput {
  /** 去掉识别出的时间、标签、优先级后的标题。 */
  title: string;
  /** 一次性提醒时间；识别出循环规则时为 null。有截止时间时 = 截止时间 - 提前量。 */
  reminderTime: Date | null;
  /** 截止时间（“周五下午3点前”“截止明天”“提前1小时”）；没有时为 null。 */
  dueTime: Date | null;
  /** “提前 N 分钟 / 小时 / 天”的分钟数（说了多个时取最早的那个）；没有说时为 null。 */
  leadMinutes: number | null;
  /** 多次提醒（v3.2.0，“提前1小时和10分钟提醒”）：两个及以上的提前量，从大到小；否则为 null。 */
  reminderOffsets: number[] | null;
  /** 循环规则（描述取 title）；为 null 表示一次性待办。 */
  recurring: RecurringDraft | null;
  tags: string[];
  /** 项目（v2.2，“@装修”），没有时为空字符串；循环提醒不保存项目。 */
  project: string;
  priority: Priority;
  /** 被识别并从标题中移除的原文片段，按出现顺序。 */
  matches: string[];
}

const CN_DIGITS: Record<string, number> = {
  零: 0,
  〇: 0,
  一: 1,
  二: 2,
  两: 2,
  三: 3,
  四: 4,
  五: 5,
  六: 6,
  七: 7,
  八: 8,
  九: 9,
};

/** 解析阿拉伯数字或 99 以内的中文数字（十五、二十三、两）。 */
export const parseNumber = (raw: string): number | null => {
  const text = raw.trim();
  if (!text) {
    return null;
  }
  if (/^\d+$/.test(text)) {
    return Number(text);
  }
  if (!/^[零〇一二两三四五六七八九十]+$/.test(text)) {
    return null;
  }
  const tenIndex = text.indexOf("十");
  if (tenIndex === -1) {
    return text.length === 1 ? CN_DIGITS[text] : null;
  }
  const tensText = text.slice(0, tenIndex);
  const onesText = text.slice(tenIndex + 1);
  if (tensText.length > 1 || onesText.length > 1) {
    return null;
  }
  const tens = tensText ? CN_DIGITS[tensText] : 1;
  const ones = onesText ? CN_DIGITS[onesText] : 0;
  if (tens === undefined || ones === undefined) {
    return null;
  }
  return tens * 10 + ones;
};

const NUM = "(?:\\d{1,2}|[零〇一二两三四五六七八九十]{1,3})";
const WEEKDAY_CHAR = "[一二三四五六日天七1-7]";
const WEEK_WORD = "(?:周|星期|礼拜)";

/** 星期列表（“一三五”“一和周四”“一到五”）。 */
const WEEKDAY_LIST = `${WEEKDAY_CHAR}(?:(?:[、,，和及至到~\\-]|${WEEK_WORD})+${WEEKDAY_CHAR}|[一二三四五六日天七])*`;

/** 农历月（正月、冬月、腊月或数字）与农历日（初一、十五、廿三、三十或数字）。 */
const LUNAR_MONTH = "(?:正|冬|腊|十[一二]?|[一二三四五六七八九]|\\d{1,2})";
const LUNAR_DAY = "(?:初[一二三四五六七八九十]|廿[一二三四五六七八九]|二十|三十|十[一二三四五六七八九]?|[一二三四五六七八九]|\\d{1,2})";

const parseLunarMonth = (raw: string) =>
  raw === "正" ? 1 : raw === "冬" ? 11 : raw === "腊" ? 12 : parseNumber(raw);

const parseLunarDay = (raw: string) => {
  if (raw.startsWith("初")) return parseNumber(raw.slice(1));
  if (raw.startsWith("廿")) {
    const ones = parseNumber(raw.slice(1));
    return ones === null ? null : 20 + ones;
  }
  return parseNumber(raw);
};

const weekdayFromChar = (value: string): number | null => {
  if (value === "日" || value === "天" || value === "七" || value === "7") {
    return 7;
  }
  const parsed = parseNumber(value);
  return parsed && parsed >= 1 && parsed <= 7 ? parsed : null;
};

type Period = "dawn" | "morning" | "noon" | "afternoon" | "evening" | "night";

const PERIOD_WORDS: Record<string, Period> = {
  凌晨: "dawn",
  早上: "morning",
  早晨: "morning",
  上午: "morning",
  中午: "noon",
  下午: "afternoon",
  傍晚: "evening",
  晚上: "night",
  晚间: "night",
  夜里: "night",
  夜间: "night",
};

/** 只说了时段、没说几点时的默认时间。 */
const PERIOD_DEFAULT_HOUR: Record<Period, number> = {
  dawn: 6,
  morning: 9,
  noon: 12,
  afternoon: 15,
  evening: 18,
  night: 20,
};

const applyPeriod = (hour: number, period: Period | null): number => {
  switch (period) {
    case "afternoon":
    case "evening":
    case "night":
      return hour < 12 ? hour + 12 : hour;
    case "noon":
      return hour <= 2 ? hour + 12 : hour;
    case "dawn":
    case "morning":
      return hour === 12 ? 0 : hour;
    default:
      // 没有时段：1–6 点多半指下午（“3点开会”），7 点及以后按字面。
      return hour >= 1 && hour <= 6 ? hour + 12 : hour;
  }
};

interface Scanner {
  text: string;
  matches: { index: number; end: number; value: string }[];
}

/** 找到第一处匹配后从文本中抹掉（替换为空格，保持其他位置不变）。 */
const take = (scanner: Scanner, pattern: RegExp): RegExpExecArray | null => {
  const match = pattern.exec(scanner.text);
  if (!match) {
    return null;
  }
  const value = match[0];
  scanner.matches.push({ index: match.index, end: match.index + value.length, value: value.trim() });
  scanner.text =
    scanner.text.slice(0, match.index) + " ".repeat(value.length) + scanner.text.slice(match.index + value.length);
  return match;
};

const startOfDay = (date: Date) => new Date(date.getFullYear(), date.getMonth(), date.getDate());

const addDays = (date: Date, days: number) => {
  const next = new Date(date);
  next.setDate(next.getDate() + days);
  return next;
};

/** 周几（1 = 周一 … 7 = 周日）。 */
const isoWeekday = (date: Date) => (date.getDay() === 0 ? 7 : date.getDay());

const pad = (value: number) => String(value).padStart(2, "0");

const parseTags = (scanner: Scanner): string[] => {
  const tags: string[] = [];
  const pattern = /(^|\s)[#＃]([^\s#＃,，]{1,24})/;
  let match = take(scanner, pattern);
  while (match) {
    const tag = match[2];
    if (!tags.some(existing => existing.toLowerCase() === tag.toLowerCase())) {
      tags.push(tag);
    }
    match = take(scanner, pattern);
  }
  return tags;
};

/** 项目：第一个“@项目”，其余的“@”词留在标题中（如邮箱以外的写法）。 */
const parseProject = (scanner: Scanner): string => {
  const match = take(scanner, /(^|\s)[@＠]([^\s@＠#＃]{1,32})/);
  return match ? match[2] : "";
};

/** 循环规则的结束条件（v2.2）：“共 10 次 / 重复 10 次 / 10 次后停止”与“到 12月31日 / 直到 2027-01-31 为止 / 到年底”。 */
const parseRecurringEnd = (scanner: Scanner, draft: RecurringDraft, now: Date) => {
  const COUNT = `(\\d{1,4}|${NUM})`;
  const count =
    take(scanner, new RegExp(`(?:总共|一共|共|重复)\\s*${COUNT}\\s*次`)) ??
    take(scanner, new RegExp(`${COUNT}\\s*次(?:后|以后)?(?:停止|结束)`));
  if (count) {
    const value = parseNumber(count[1]);
    if (value && value > 0) {
      draft.count = Math.min(value, MAX_REPEAT_COUNT);
    }
  }
  const until = take(
    scanner,
    new RegExp(
      `(?:一直到|直到|截至|截止到|到)\\s*(?:(年底|年末|月底|月末)|(?:(\\d{4})\\s*[年\\-/.])?\\s*(\\d{1,2}|${NUM})\\s*[月\\-/.]\\s*(\\d{1,2}|${NUM})\\s*[日号]?)\\s*(?:为止|结束|止)?`
    )
  );
  if (!until) {
    return;
  }
  let end: Date | null = null;
  if (until[1] === "年底" || until[1] === "年末") {
    end = new Date(now.getFullYear(), 11, 31);
  } else if (until[1]) {
    end = new Date(now.getFullYear(), now.getMonth() + 1, 0);
  } else {
    const month = parseNumber(until[3]);
    const day = parseNumber(until[4]);
    if (month && day && month <= 12 && day <= 31) {
      const year = until[2] ? Number(until[2]) : now.getFullYear();
      end = new Date(year, month - 1, day);
      // 没写年份且已过：指明年的这一天。
      if (!until[2] && end < startOfDay(now)) {
        end = new Date(year + 1, month - 1, day);
      }
      if (end.getMonth() !== month - 1) {
        end = null;
      }
    }
  }
  if (end) {
    draft.endsOn = `${end.getFullYear()}-${pad(end.getMonth() + 1)}-${pad(end.getDate())}`;
  }
};

const parsePriority = (scanner: Scanner): Priority => {
  const match = take(scanner, /(^|\s)[!！](高|中|低|[123]|[!！]{1,2})(?=\s|$)/);
  if (!match) {
    return 0;
  }
  switch (match[2]) {
    case "高":
    case "3":
      return 3;
    case "中":
    case "2":
      return 2;
    case "低":
    case "1":
      return 1;
    default:
      // “!!” → 中，“!!!” → 高。
      return match[2].length >= 2 ? 3 : 2;
  }
};

interface ClockTime {
  hour: number;
  minute: number;
}

/** 识别时段与钟点，如“下午3点半”“晚上8:30”“9点”“中午”。 */
const parseClock = (scanner: Scanner): { time: ClockTime | null; period: Period | null } => {
  const periodPattern = Object.keys(PERIOD_WORDS).join("|");
  const colon = take(scanner, new RegExp(`(${periodPattern})?\\s*(\\d{1,2})\\s*[:：]\\s*(\\d{2})(?!\\d)`));
  if (colon) {
    const period = colon[1] ? PERIOD_WORDS[colon[1]] : null;
    const hour = Number(colon[2]);
    const minute = Number(colon[3]);
    if (hour <= 23 && minute <= 59) {
      // 冒号写法按 24 小时制；只有带时段时才换算（“下午3:30”）。
      return { time: { hour: period ? applyPeriod(hour, period) : hour, minute }, period };
    }
  }
  const spoken = take(
    scanner,
    new RegExp(`(${periodPattern})?\\s*(${NUM})\\s*[点时](?:\\s*(半|一刻|三刻|(${NUM})\\s*分?))?`)
  );
  if (spoken) {
    const period = spoken[1] ? PERIOD_WORDS[spoken[1]] : null;
    const hour = parseNumber(spoken[2]);
    let minute = 0;
    if (spoken[3] === "半") {
      minute = 30;
    } else if (spoken[3] === "一刻") {
      minute = 15;
    } else if (spoken[3] === "三刻") {
      minute = 45;
    } else if (spoken[4]) {
      minute = parseNumber(spoken[4]) ?? 0;
    }
    if (hour !== null && hour <= 24 && minute <= 59) {
      return { time: { hour: applyPeriod(hour % 24, period), minute }, period };
    }
  }
  const periodOnly = take(scanner, new RegExp(`(${periodPattern})`));
  if (periodOnly) {
    const period = PERIOD_WORDS[periodOnly[1]];
    return { time: { hour: PERIOD_DEFAULT_HOUR[period], minute: 0 }, period };
  }
  return { time: null, period: null };
};

/** 星期列表转位掩码（支持“一到五”这样的范围）。 */
const maskFromWeekdayText = (text: string) => {
  let mask = 0;
  const body = text.replace(new RegExp(WEEK_WORD, "g"), "");
  const rangePattern = new RegExp(`(${WEEKDAY_CHAR})\\s*[至到~\\-]\\s*(${WEEKDAY_CHAR})`, "g");
  const withoutRanges = body.replace(rangePattern, (_, from: string, to: string) => {
    const start = weekdayFromChar(from);
    const end = weekdayFromChar(to);
    if (start && end) {
      for (let day = start; day <= end; day += 1) {
        mask |= weekdayBit(day);
      }
    }
    return " ";
  });
  for (const char of withoutRanges.match(new RegExp(WEEKDAY_CHAR, "g")) ?? []) {
    const day = weekdayFromChar(char);
    if (day) {
      mask |= weekdayBit(day);
    }
  }
  return mask;
};

/** 先看匹配是否可用，可用时才从文本中抹掉（`take` 一旦匹配就会抹掉）。 */
const takeIf = (scanner: Scanner, pattern: RegExp, accept: (match: RegExpExecArray) => boolean) => {
  const match = pattern.exec(scanner.text);
  return match && accept(match) ? take(scanner, pattern) : null;
};

/**
 * v3.2.0 新规则：农历每年、公历每年、每隔几周、每隔几个月。“每隔 N 周 / 个月”按“跳过 N 个”理解，
 * 即每 N + 1 周 / 个月（“每隔一周”= 每 2 周）；“隔周”= 每 2 周。
 */
const parseExtendedRecurring = (scanner: Scanner, draft: RecurringDraft): RecurringDraft | null => {
  // 农历：带“农历 / 阴历”时都认；不带时只认一眼能看出是农历的写法（正月、冬月、腊月、闰月、初几、廿几），
  // 避免把公历的“6月20日”当成农历。
  const lunarPrefixed = new RegExp(`(?:每年)?\\s*(?:农历|阴历)\\s*(闰)?\\s*(${LUNAR_MONTH})\\s*月\\s*(${LUNAR_DAY})\\s*[日号]?`);
  const lunarPlain = new RegExp(`(?:每年)?\\s*(闰)?\\s*(${LUNAR_MONTH})\\s*月\\s*(${LUNAR_DAY})`);
  const lunarValid = (match: RegExpExecArray) => {
    const month = parseLunarMonth(match[2]);
    const day = parseLunarDay(match[3]);
    return month !== null && month >= 1 && month <= 12 && day !== null && day >= 1 && day <= 30;
  };
  const lunar =
    takeIf(scanner, lunarPrefixed, lunarValid) ??
    takeIf(
      scanner,
      lunarPlain,
      match => lunarValid(match) && Boolean(match[1] || /^[正冬腊]$/.test(match[2]) || /^[初廿]/.test(match[3]))
    );
  if (lunar) {
    draft.mode = "LUNAR_YEARLY";
    draft.scheduleMonth = parseLunarMonth(lunar[2]) as number;
    draft.scheduleDay = parseLunarDay(lunar[3]) as number;
    draft.lunarLeap = Boolean(lunar[1]);
    return draft;
  }

  const yearly = takeIf(
    scanner,
    new RegExp(`每年\\s*(?:的)?\\s*(${NUM})\\s*(?:月|[-/.])\\s*(${NUM})\\s*[日号]?`),
    match => {
      const month = parseNumber(match[1]);
      const day = parseNumber(match[2]);
      return month !== null && month >= 1 && month <= 12 && day !== null && day >= 1 && day <= maxSolarDay(month);
    }
  );
  if (yearly) {
    draft.mode = "YEARLY";
    draft.scheduleMonth = parseNumber(yearly[1]) as number;
    draft.scheduleDay = parseNumber(yearly[2]) as number;
    return draft;
  }

  const weeksPattern = new RegExp(
    `(?:(每隔)\\s*(${NUM})\\s*个?|每\\s*(${NUM})\\s*个?|(隔))\\s*${WEEK_WORD}\\s*(?:的)?\\s*(?:${WEEK_WORD})?\\s*(${WEEKDAY_LIST})`
  );
  const weeksOf = (match: RegExpExecArray) =>
    match[4] ? 2 : match[1] ? (parseNumber(match[2]) ?? 0) + 1 : (parseNumber(match[3]) ?? 0);
  const everyWeeks = takeIf(scanner, weeksPattern, match => {
    const weeks = weeksOf(match);
    return weeks >= MIN_REPEAT_INTERVAL && weeks <= MAX_WEEK_INTERVAL && Boolean(maskFromWeekdayText(match[5]) & WEEKDAY_MASK_ALL);
  });
  if (everyWeeks) {
    draft.mode = "EVERY_N_WEEKS";
    draft.weekInterval = weeksOf(everyWeeks);
    draft.scheduleWeekdays = maskFromWeekdayText(everyWeeks[5]) & WEEKDAY_MASK_ALL;
    return draft;
  }

  const monthsPattern = new RegExp(
    `(?:(每隔)\\s*(${NUM})\\s*个\\s*月|每\\s*(${NUM})\\s*个\\s*月|每个?(季度)|每(半年))\\s*(?:的)?\\s*(${NUM})\\s*[日号]`
  );
  const monthsOf = (match: RegExpExecArray) =>
    match[4] ? 3 : match[5] ? 6 : match[1] ? (parseNumber(match[2]) ?? 0) + 1 : (parseNumber(match[3]) ?? 0);
  const everyMonths = takeIf(scanner, monthsPattern, match => {
    const months = monthsOf(match);
    const day = parseNumber(match[6]);
    return months >= MIN_REPEAT_INTERVAL && months <= MAX_MONTH_INTERVAL && day !== null && day >= 1 && day <= 31;
  });
  if (everyMonths) {
    draft.mode = "EVERY_N_MONTHS";
    draft.monthInterval = monthsOf(everyMonths);
    draft.scheduleDay = parseNumber(everyMonths[6]) as number;
    return draft;
  }
  return null;
};

/** 识别循环规则；返回草稿（时间稍后补上）。 */
const parseRecurring = (scanner: Scanner): RecurringDraft | null => {
  const draft = createRecurringDraft();

  const extended = parseExtendedRecurring(scanner, draft);
  if (extended) {
    return extended;
  }

  const interval = take(scanner, new RegExp(`每(?:隔)?\\s*(${NUM}|半)?\\s*(?:个)?\\s*(分钟|小时|钟头)`));
  if (interval) {
    const amount = interval[1] === "半" ? 0.5 : interval[1] ? parseNumber(interval[1]) : 1;
    if (amount && amount > 0) {
      draft.mode = "INTERVAL_RANGE";
      // 时间窗沿用表单默认值（08:00–17:30），可在编辑中调整。
      draft.intervalMinutes = Math.round(interval[2] === "分钟" ? amount : amount * 60);
      return draft;
    }
  }

  // “每月最后一个工作日”要在“每月最后一天”之前识别。
  if (take(scanner, /每个?月(?:的)?(?:最后一个?|末(?:的)?|底(?:的)?)工作日/)) {
    draft.mode = "MONTHLY_LAST_WORKDAY";
    return draft;
  }

  if (take(scanner, /每个?月(?:的)?(?:最后一[天日]|月?末|月?底)/)) {
    draft.mode = "MONTHLY_LAST_DAY";
    return draft;
  }

  if (take(scanner, /每个?工作日|(?:^|\s)工作日(?:每天)?/)) {
    draft.mode = "WORKDAY";
    return draft;
  }

  if (take(scanner, /每个?周末/)) {
    draft.mode = "WEEKLY";
    draft.scheduleWeekdays = WEEKDAY_MASK_WEEKEND;
    return draft;
  }

  const weekly = take(
    scanner,
    // 后续的数字必须带分隔符（“每周1、3”），避免把“每周五 17:30”里的 1 当成周一。
    new RegExp(
      `每个?${WEEK_WORD}(${WEEKDAY_CHAR}(?:(?:[、,，和及至到~\\-]|${WEEK_WORD})+${WEEKDAY_CHAR}|[一二三四五六日天七])*)`
    )
  );
  if (weekly) {
    const mask = maskFromWeekdayText(weekly[1]);
    if (mask & WEEKDAY_MASK_ALL) {
      draft.mode = "WEEKLY";
      draft.scheduleWeekdays = mask & WEEKDAY_MASK_ALL;
      return draft;
    }
  }

  const monthly = take(scanner, new RegExp(`每个?月\\s*(${NUM})\\s*[日号]`));
  if (monthly) {
    const day = parseNumber(monthly[1]);
    if (day && day >= 1 && day <= 31) {
      draft.mode = "MONTHLY";
      draft.scheduleDay = day;
      return draft;
    }
  }

  if (take(scanner, /每(?:天|日)|天天/)) {
    draft.mode = "DAILY";
    return draft;
  }
  return null;
};

interface DayResult {
  date: Date;
  /** 由“今晚”“明早”等词带出的默认时段。 */
  period: Period | null;
}

const DAY_WORDS: [string, number, Period | null][] = [
  ["大后天", 3, null],
  ["后天", 2, null],
  ["明天", 1, null],
  ["明日", 1, null],
  ["明早", 1, "morning"],
  ["明晨", 1, "morning"],
  ["明晚", 1, "night"],
  ["明夜", 1, "night"],
  ["今天", 0, null],
  ["今日", 0, null],
  ["今早", 0, "morning"],
  ["今晚", 0, "night"],
  ["今夜", 0, "night"],
];

const parseDay = (scanner: Scanner, now: Date): DayResult | null => {
  const today = startOfDay(now);

  const full = take(scanner, /(\d{4})\s*[-/.年]\s*(\d{1,2})\s*[-/.月]\s*(\d{1,2})\s*[日号]?/);
  if (full) {
    const date = new Date(Number(full[1]), Number(full[2]) - 1, Number(full[3]));
    if (date.getMonth() === Number(full[2]) - 1) {
      return { date, period: null };
    }
  }

  const monthDay = take(scanner, new RegExp(`(下个?月|本月|这个?月)?\\s*(${NUM})\\s*月\\s*(${NUM})\\s*[日号]`));
  if (monthDay) {
    const month = parseNumber(monthDay[2]);
    const day = parseNumber(monthDay[3]);
    if (month && day && month <= 12 && day <= 31) {
      let date = new Date(today.getFullYear(), month - 1, day);
      // 今年的日期已过去则指明年。
      if (date < today) {
        date = new Date(today.getFullYear() + 1, month - 1, day);
      }
      if (date.getDate() === day) {
        return { date, period: null };
      }
    }
  }

  // “下个月5号”“本月20号”“15号”（单独的“N号”要求后面紧跟空白、时段或钟点，避免误识别“3号楼”）。
  const dayOfMonth = take(
    scanner,
    new RegExp(
      `(?:(下个?月|本月|这个?月)\\s*|(?<![\\d月]))(${NUM})\\s*[日号](?=\\s|$|[上下中早晚凌傍夜]|\\d|${NUM}\\s*[点时:：])`
    )
  );
  if (dayOfMonth) {
    const day = parseNumber(dayOfMonth[2]);
    if (day && day >= 1 && day <= 31) {
      const monthOffset = dayOfMonth[1]?.startsWith("下") ? 1 : 0;
      let date = new Date(today.getFullYear(), today.getMonth() + monthOffset, day);
      if (!dayOfMonth[1] && date < today) {
        date = new Date(today.getFullYear(), today.getMonth() + 1, day);
      }
      if (date.getDate() === day) {
        return { date, period: null };
      }
    }
  }

  const relative = take(scanner, new RegExp(`(${NUM})\\s*(?:个)?\\s*(天|周|星期|礼拜)(?:以)?后`));
  if (relative) {
    const amount = parseNumber(relative[1]);
    if (amount !== null) {
      return { date: addDays(today, relative[2] === "天" ? amount : amount * 7), period: null };
    }
  }

  const weekday = take(scanner, new RegExp(`(下下|下个?|这个?|本)?\\s*${WEEK_WORD}(${WEEKDAY_CHAR})`));
  if (weekday) {
    const target = weekdayFromChar(weekday[2]);
    if (target) {
      const current = isoWeekday(today);
      const prefix = weekday[1] ?? "";
      let offset: number;
      if (prefix.startsWith("下下")) {
        offset = 14 - current + target;
      } else if (prefix.startsWith("下")) {
        offset = 7 - current + target;
      } else if (prefix) {
        offset = target - current;
      } else {
        // 单说“周五”：本周还没到就是本周，否则下周。
        offset = (target - current + 7) % 7;
      }
      return { date: addDays(today, offset), period: null };
    }
  }

  for (const [word, offset, period] of DAY_WORDS) {
    if (take(scanner, new RegExp(word))) {
      return { date: addDays(today, offset), period };
    }
  }
  return null;
};

const parseRelativeTime = (scanner: Scanner, now: Date): Date | null => {
  const match = take(scanner, new RegExp(`(${NUM}|半)\\s*(?:个)?\\s*(半)?\\s*(分钟|小时|钟头)(?:以)?后`));
  if (!match) {
    return null;
  }
  const base = match[1] === "半" ? 0.5 : parseNumber(match[1]);
  if (base === null) {
    return null;
  }
  const amount = base + (match[2] ? 0.5 : 0);
  const minutes = match[3] === "分钟" ? amount : amount * 60;
  const target = new Date(now.getTime() + Math.round(minutes) * 60 * 1000);
  target.setSeconds(0, 0);
  return target;
};

/** 一个提前量，如“1小时”“半小时”“10分钟”“1天”。 */
const LEAD_ITEM = `(?:${NUM}|半)?\\s*(?:个)?\\s*(?:分钟|小时|钟头|天)`;

/** 解析“1小时和10分钟”中的每个提前量（分钟），按出现顺序。 */
const parseLeadList = (text: string): number[] => {
  const result: number[] = [];
  for (const item of text.matchAll(new RegExp(`(${NUM}|半)?\\s*(?:个)?\\s*(分钟|小时|钟头|天)`, "g"))) {
    const amount = item[1] === "半" ? 0.5 : item[1] ? parseNumber(item[1]) : 1;
    if (amount !== null && amount >= 0) {
      result.push(Math.round(amount * (item[2] === "分钟" ? 1 : item[2] === "天" ? 1440 : 60)));
    }
  }
  return result;
};

const cleanTitle = (text: string) =>
  text
    .replace(/\s+/g, " ")
    .replace(/^[\s,，、。:：;；\-—]+|[\s,，、。:：;；\-—]+$/g, "")
    .replace(/^(?:提醒我|提醒|记得)\s*/, "")
    .trim();

export const parseQuickInput = (input: string, now: Date = new Date()): ParsedInput => {
  const scanner: Scanner = { text: input, matches: [] };
  const tags = parseTags(scanner);
  const project = parseProject(scanner);
  const priority = parsePriority(scanner);

  const recurring = parseRecurring(scanner);
  if (recurring) {
    parseRecurringEnd(scanner, recurring, now);
  }
  let reminderTime: Date | null = null;
  let dueTime: Date | null = null;
  let leadMinutes: number | null = null;
  // 截止时间：显式的“截止 / DDL”，或时间后紧跟“前 / 之前”；“提前 N 分钟”同样表示前面的时间是截止时间。
  const dueKeyword = recurring ? null : take(scanner, /(?:截止(?:时间|日期)?(?:到|于|是)?|[Dd][Dd][Ll])[:：]?/);
  // 一次性待办：“提前1小时”“提前1小时和10分钟提醒”（多个即多次提醒，v3.2.0）。
  const lead = recurring ? null : take(scanner, new RegExp(`提前\\s*(${LEAD_ITEM}(?:\\s*[、,，和及与跟]\\s*${LEAD_ITEM})*)(?:提醒(?:我)?)?`));
  let reminderOffsets: number[] | null = null;
  if (lead) {
    const leads = parseLeadList(lead[1]);
    if (leads.length) {
      leadMinutes = Math.max(...leads);
      const offsets = normalizeOffsets(leads);
      reminderOffsets = offsets.length >= 2 ? offsets : null;
    }
  }
  // 循环提醒：“提前3天”（v3.2.0），本模式不支持或超出上限时不识别、留在标题里。
  if (recurring) {
    const advance = takeIf(scanner, new RegExp(`提前\\s*(${NUM})\\s*天(?:提醒(?:我)?)?`), match => {
      const days = parseNumber(match[1]);
      return days !== null && days >= 1 && days <= maxAdvanceDays(recurring.mode, recurring.weekInterval);
    });
    if (advance) {
      recurring.advanceDays = parseNumber(advance[1]) as number;
    }
  }
  const timeMatchStart = scanner.matches.length;

  if (recurring) {
    const { time } = parseClock(scanner);
    if (time) {
      recurring.scheduleTime = `${pad(time.hour)}:${pad(time.minute)}`;
    }
  } else {
    reminderTime = parseRelativeTime(scanner, now);
    if (!reminderTime) {
      const day = parseDay(scanner, now);
      const { time, period } = parseClock(scanner);
      if (day || time) {
        const base = day ? day.date : startOfDay(now);
        const resolved =
          time ??
          (day?.period ? { hour: PERIOD_DEFAULT_HOUR[day.period], minute: 0 } : { hour: 9, minute: 0 });
        let hour = resolved.hour;
        // “今晚8点”“明早7点”：钟点没有自带时段时用日期词的时段换算。
        if (time && !period && day?.period) {
          hour = applyPeriod(time.hour > 12 ? time.hour - 12 : time.hour, day.period);
        }
        reminderTime = new Date(base.getFullYear(), base.getMonth(), base.getDate(), hour, resolved.minute);
        // 只说了钟点且今天已过：顺延到明天。
        if (!day && reminderTime.getTime() <= now.getTime()) {
          reminderTime = addDays(reminderTime, 1);
        }
      }
    }
    if (reminderTime) {
      const timeEnd = Math.max(...scanner.matches.slice(timeMatchStart).map(item => item.end));
      // 时间后紧跟“前 / 之前”（排除“前台”“前面”等词）。
      const before = /^\s*(?:之前|以前|前)(?![台端面门夕线排])/.exec(scanner.text.slice(timeEnd));
      if (before) {
        scanner.text =
          scanner.text.slice(0, timeEnd) + " ".repeat(before[0].length) + scanner.text.slice(timeEnd + before[0].length);
        scanner.matches.push({ index: timeEnd, end: timeEnd + before[0].length, value: before[0].trim() });
      }
      if (before || dueKeyword || leadMinutes !== null) {
        dueTime = reminderTime;
        reminderTime = new Date(dueTime.getTime() - (leadMinutes ?? 0) * 60_000);
      }
    }
  }

  const title = cleanTitle(scanner.text);
  if (recurring) {
    recurring.description = title;
  }
  return {
    title,
    reminderTime,
    dueTime,
    leadMinutes,
    reminderOffsets: dueTime ? reminderOffsets : null,
    recurring,
    tags,
    project,
    priority,
    matches: scanner.matches.sort((a, b) => a.index - b.index).map(item => item.value),
  };
};

const WEEKDAY_NAMES = ["日", "一", "二", "三", "四", "五", "六"];

/** 识别结果的简短说明，如“明天 15:00”“每周一、三 09:00”。 */
export const describeParsedSchedule = (parsed: ParsedInput, now: Date = new Date()): string => {
  if (parsed.recurring) {
    const draft = parsed.recurring;
    const parts = [describeRecurringRule(draft)];
    if (draft.advanceDays > 0 && parts[0]) {
      parts.push(`提前 ${draft.advanceDays} 天`);
    }
    if (draft.endsOn) {
      parts.push(formatRecurringEnd({ endsOn: draft.endsOn }, now));
    }
    if (draft.count) {
      parts.push(`共 ${draft.count} 次`);
    }
    return parts[0] ? parts.join(" · ") : "";
  }
  if (parsed.dueTime) {
    const due = `截止 ${describeMoment(parsed.dueTime, now)}`;
    if (parsed.reminderOffsets) {
      const leads = parsed.reminderOffsets.map(minutes => (minutes > 0 ? describeLead(minutes) : "准时"));
      return `${due} · 提前 ${leads.join("、")}提醒`;
    }
    const lead = parsed.leadMinutes ?? 0;
    return lead > 0 ? `${due} · 提前 ${describeLead(lead)}提醒` : due;
  }
  const target = parsed.reminderTime;
  return target ? describeMoment(target, now) : "";
};

const describeRecurringRule = (draft: RecurringDraft): string => {
  switch (draft.mode) {
    case "INTERVAL_RANGE":
      return `每 ${draft.intervalMinutes} 分钟（${draft.startTime} - ${draft.endTime}）`;
    case "DAILY":
      return `每天 ${draft.scheduleTime}`;
    case "WORKDAY":
      return `法定工作日 ${draft.scheduleTime}`;
    case "WEEKLY":
      return `${formatWeekdayMask(draft.scheduleWeekdays)} ${draft.scheduleTime}`;
    case "MONTHLY":
      return `每月 ${draft.scheduleDay} 日 ${draft.scheduleTime}`;
    case "MONTHLY_LAST_DAY":
      return `每月最后一天 ${draft.scheduleTime}`;
    case "MONTHLY_LAST_WORKDAY":
      return `每月最后一个工作日 ${draft.scheduleTime}`;
    case "YEARLY":
      return `每年 ${draft.scheduleMonth} 月 ${draft.scheduleDay} 日 ${draft.scheduleTime}`;
    case "LUNAR_YEARLY":
      return `每年农历${lunarMonthName(draft.scheduleMonth, draft.lunarLeap)}${lunarDayName(draft.scheduleDay)} ${draft.scheduleTime}`;
    case "EVERY_N_WEEKS":
      return `每 ${draft.weekInterval} 周的${formatWeekdayMask(draft.scheduleWeekdays)} ${draft.scheduleTime}`;
    case "EVERY_N_MONTHS":
      return `${draft.monthInterval === 3 ? "每季度" : `每 ${draft.monthInterval} 个月`} ${draft.scheduleDay} 日 ${draft.scheduleTime}`;
    default:
      return "";
  }
};

const describeLead = (minutes: number) =>
  minutes % 1440 === 0 ? `${minutes / 1440} 天` : minutes % 60 === 0 ? `${minutes / 60} 小时` : `${minutes} 分钟`;

const describeMoment = (target: Date, now: Date) => {
  const time = `${pad(target.getHours())}:${pad(target.getMinutes())}`;
  const diff = Math.round((startOfDay(target).getTime() - startOfDay(now).getTime()) / 86400000);
  if (diff === 0) {
    return `今天 ${time}`;
  }
  if (diff === 1) {
    return `明天 ${time}`;
  }
  if (diff === 2) {
    return `后天 ${time}`;
  }
  const sameYear = target.getFullYear() === now.getFullYear();
  const date = `${sameYear ? "" : `${target.getFullYear()}年`}${target.getMonth() + 1}月${target.getDate()}日`;
  return `${date} 周${WEEKDAY_NAMES[target.getDay()]} ${time}`;
};

/** 是否识别出了任何结构化信息（用于决定是否展示识别提示）。 */
export const hasParsedMeta = (parsed: ParsedInput) =>
  Boolean(parsed.reminderTime || parsed.recurring || parsed.tags.length || parsed.project || parsed.priority);

export interface RescheduleParse {
  time: Date | null;
  error: string | null;
}

/**
 * 解析“改到什么时候”的输入（提醒弹窗自定义稍后提醒、批量改提醒时间）：
 * 只取一次性时间，循环规则、没有时间或时间已过都给出原因。
 */
export const parseRescheduleTime = (input: string, now: Date = new Date()): RescheduleParse => {
  const text = input.trim();
  if (!text) return { time: null, error: null };
  const parsed = parseQuickInput(text, now);
  if (parsed.recurring) return { time: null, error: "请输入一个具体时间，而不是循环规则" };
  if (!parsed.reminderTime) return { time: null, error: "没有识别出时间，可以试试“明天下午3点”“30分钟后”" };
  if (parsed.reminderTime.getTime() <= now.getTime()) return { time: null, error: "这个时间已经过去了" };
  return { time: parsed.reminderTime, error: null };
};
