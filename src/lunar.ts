// 农历月日的中文名（v3.2.0），与后端 `task_reminder_core::lunar` 的 month_name / day_name 一致。
// 农历换算只在后端做（预览命令），前端不内置农历表。

export const LUNAR_MONTH_NAMES = [
  "正月",
  "二月",
  "三月",
  "四月",
  "五月",
  "六月",
  "七月",
  "八月",
  "九月",
  "十月",
  "冬月",
  "腊月"
] as const;

const DAY_TENS = ["初", "十", "廿", "三"];
const DAY_UNITS = ["一", "二", "三", "四", "五", "六", "七", "八", "九", "十"];

/** 农历月名，如“正月”“闰六月”；月份无效时返回空字符串。 */
export const lunarMonthName = (month: number, leap = false) => {
  const name = LUNAR_MONTH_NAMES[month - 1];
  if (!name) return "";
  return leap ? `闰${name}` : name;
};

/** 农历日名，如“初一”“初十”“十五”“廿三”“三十”；日期无效时返回空字符串。 */
export const lunarDayName = (day: number) => {
  if (!Number.isInteger(day) || day < 1 || day > 30) return "";
  if (day === 10) return "初十";
  if (day === 20) return "二十";
  if (day === 30) return "三十";
  return `${DAY_TENS[Math.floor(day / 10)]}${DAY_UNITS[(day % 10) - 1]}`;
};

export const LUNAR_MONTH_OPTIONS = LUNAR_MONTH_NAMES.map((label, index) => ({ value: index + 1, label }));
export const LUNAR_DAY_OPTIONS = Array.from({ length: 30 }, (_, index) => ({
  value: index + 1,
  label: lunarDayName(index + 1)
}));

let lunarYearFormat: Intl.DateTimeFormat | null | undefined;

/**
 * 公历日期（YYYY-MM-DD…）所在的农历年（以正月初一所在的公历年计），用于农历周年。
 * 用浏览器内置的中国历法；不支持时返回 null。只在春节前后几天可能与后端差一天，不影响周年数。
 */
export const lunarYearOf = (value: string): number | null => {
  const [year, month, day] = value.slice(0, 10).split("-").map(Number);
  if (!year || !month || !day) return null;
  if (lunarYearFormat === undefined) {
    try {
      lunarYearFormat = new Intl.DateTimeFormat("en-u-ca-chinese", { timeZone: "UTC", year: "numeric" });
    } catch {
      lunarYearFormat = null;
    }
  }
  const related = lunarYearFormat
    ?.formatToParts(new Date(Date.UTC(year, month - 1, day)))
    // relatedYear 是中国历法特有的部分，TypeScript 的类型定义里没有。
    .find(part => (part.type as string) === "relatedYear")?.value;
  return related ? Number(related) : null;
};

let lunarDayFormat: Intl.DateTimeFormat | null | undefined;

export interface LunarParts {
  month: number;
  day: number;
  leap: boolean;
}

/** 公历日期对应的农历月日（浏览器内置的中国历法）；不支持时为 null。 */
export const lunarPartsOf = (date: Date): LunarParts | null => {
  if (lunarDayFormat === undefined) {
    try {
      lunarDayFormat = new Intl.DateTimeFormat("en-u-ca-chinese", { timeZone: "UTC", month: "numeric", day: "numeric" });
    } catch {
      lunarDayFormat = null;
    }
  }
  if (!lunarDayFormat) return null;
  const parts = lunarDayFormat.formatToParts(Date.UTC(date.getFullYear(), date.getMonth(), date.getDate()));
  const month = parts.find(part => part.type === "month")?.value ?? "";
  const day = Number(parts.find(part => part.type === "day")?.value);
  const monthNumber = Number.parseInt(month, 10);
  if (!monthNumber || !day) return null;
  return { month: monthNumber, day, leap: month.endsWith("bis") };
};

/** 农历传统节日（月-日）。除夕另算（腊月最后一天）。 */
const LUNAR_FESTIVALS: Record<string, string> = {
  "1-1": "春节",
  "1-15": "元宵",
  "5-5": "端午",
  "7-7": "七夕",
  "8-15": "中秋",
  "9-9": "重阳",
  "12-8": "腊八",
  "12-23": "小年"
};

export interface LunarDayLabel {
  /** 节日名、月初的月名（如“冬月”“闰六月”），其余为日名（如“十五”）。 */
  text: string;
  festival: boolean;
}

/** 日历格子里的农历小字（v3.2.0）；运行环境不支持中国历法时为 null。 */
export const lunarDayLabel = (date: Date): LunarDayLabel | null => {
  const parts = lunarPartsOf(date);
  if (!parts) return null;
  if (!parts.leap) {
    const festival = LUNAR_FESTIVALS[`${parts.month}-${parts.day}`];
    if (festival) return { text: festival, festival: true };
    if (parts.month === 12) {
      const next = lunarPartsOf(new Date(date.getFullYear(), date.getMonth(), date.getDate() + 1));
      if (next && next.month === 1 && next.day === 1) return { text: "除夕", festival: true };
    }
  }
  if (parts.day === 1) return { text: lunarMonthName(parts.month, parts.leap), festival: false };
  return { text: lunarDayName(parts.day), festival: false };
};
