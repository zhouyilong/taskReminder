// 工作日计算（v3.2.8）：两个日期之间的自然日 / 工作日，某天加减 N 个工作日。
// 工作日标记由后端按法定节假日数据给出（每天一个字符：1 工作日、0 休息日）。

const DAY_MS = 86_400_000;

/** YYYY-MM-DD → UTC 零点毫秒；格式不对时为 null。 */
export const parseDay = (value: string): number | null => {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value.trim());
  if (!match) return null;
  const [year, month, day] = match.slice(1).map(Number);
  const time = Date.UTC(year, month - 1, day);
  const date = new Date(time);
  return date.getUTCMonth() === month - 1 && date.getUTCDate() === day ? time : null;
};

export const formatDay = (time: number) => new Date(time).toISOString().slice(0, 10);

export const addDays = (value: string, days: number) => {
  const time = parseDay(value);
  return time === null ? value : formatDay(time + days * DAY_MS);
};

/** b - a 相差几天。 */
export const diffDays = (a: string, b: string) => {
  const ta = parseDay(a);
  const tb = parseDay(b);
  return ta === null || tb === null ? 0 : Math.round((tb - ta) / DAY_MS);
};

const WEEKDAY_NAMES = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];

export const weekdayName = (value: string) => {
  const time = parseDay(value);
  return time === null ? "" : WEEKDAY_NAMES[new Date(time).getUTCDay()];
};

const isWeekend = (time: number) => {
  const day = new Date(time).getUTCDay();
  return day === 0 || day === 6;
};

export interface RangeSummary {
  /** 自然日。 */
  natural: number;
  workdays: number;
  rest: number;
  /** 休息日中落在周末的。 */
  weekendRest: number;
  /** 休息日中落在周一至周五的（法定节假日）。 */
  holidayRest: number;
  /** 周末调休上班的天数。 */
  makeupWork: number;
}

/**
 * 统计 [from, to] 区间：`flags` 从 `flagsStart` 起每天一个字符。`includeStart` 为假时不算开始那天
 * （“从今天起过 N 天”的算法）。from 晚于 to 时两者互换。
 */
export const summarizeRange = (
  from: string,
  to: string,
  flags: string,
  flagsStart: string,
  includeStart = true
): RangeSummary | null => {
  let start = parseDay(from);
  let end = parseDay(to);
  const base = parseDay(flagsStart);
  if (start === null || end === null || base === null) return null;
  if (start > end) [start, end] = [end, start];
  if (!includeStart) start += DAY_MS;
  const summary: RangeSummary = { natural: 0, workdays: 0, rest: 0, weekendRest: 0, holidayRest: 0, makeupWork: 0 };
  for (let time = start; time <= end; time += DAY_MS) {
    const flag = flags[Math.round((time - base) / DAY_MS)];
    if (flag === undefined) return null;
    summary.natural += 1;
    if (flag === "1") {
      summary.workdays += 1;
      if (isWeekend(time)) summary.makeupWork += 1;
    } else {
      summary.rest += 1;
      if (isWeekend(time)) summary.weekendRest += 1;
      else summary.holidayRest += 1;
    }
  }
  return summary;
};

/**
 * 从 `from` 起加（n > 0）或减（n < 0）n 个工作日，不算 `from` 当天；n 为 0 时返回 `from`。
 * 标记不够覆盖时返回 null。
 */
export const addWorkdays = (from: string, n: number, flags: string, flagsStart: string): string | null => {
  const start = parseDay(from);
  const base = parseDay(flagsStart);
  if (start === null || base === null || !Number.isInteger(n)) return null;
  if (n === 0) return from;
  const step = n > 0 ? 1 : -1;
  let remaining = Math.abs(n);
  let index = Math.round((start - base) / DAY_MS);
  while (remaining > 0) {
    index += step;
    const flag = flags[index];
    if (flag === undefined || index < 0) return null;
    if (flag === "1") remaining -= 1;
  }
  return formatDay(base + index * DAY_MS);
};

/** 加减 n 个工作日需要的标记范围：往前 / 往后多留一些天数（每个工作日按 3 天估，至少 30 天）。 */
export const flagWindowFor = (from: string, n: number) => {
  const span = Math.max(30, Math.abs(n) * 3 + 30);
  return n >= 0 ? { start: from, days: span + 1 } : { start: addDays(from, -span), days: span + 1 };
};
