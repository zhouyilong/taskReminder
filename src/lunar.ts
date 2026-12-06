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
