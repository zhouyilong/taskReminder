// 时间戳转换（v3.2.8）：秒 / 毫秒时间戳与本地时间、UTC 互转。

export type TimestampUnit = "s" | "ms";

export type ParsedTimestamp = { ok: true; ms: number; unit: TimestampUnit } | { ok: false; error: string };

/** 解析时间戳：不超过 11 位按秒，12–14 位按毫秒；可带负号。 */
export const parseTimestamp = (text: string): ParsedTimestamp => {
  const value = text.trim().replace(/[,_\s]/g, "");
  if (!value) return { ok: false, error: "请输入时间戳" };
  if (!/^-?\d+$/.test(value)) return { ok: false, error: "时间戳只能包含数字" };
  const digits = value.replace("-", "").length;
  if (digits > 14) return { ok: false, error: "位数过多：支持秒（10 位）或毫秒（13 位）" };
  const number = Number(value);
  const unit: TimestampUnit = digits <= 11 ? "s" : "ms";
  const ms = unit === "s" ? number * 1000 : number;
  if (!Number.isFinite(ms) || Math.abs(ms) > 8.64e15) return { ok: false, error: "超出可表示的时间范围" };
  return { ok: true, ms, unit };
};

const pad = (value: number, width = 2) => String(value).padStart(width, "0");
const WEEKDAYS = ["周日", "周一", "周二", "周三", "周四", "周五", "周六"];

/** 本地时间：2026-12-10 09:00:00 周四。 */
export const formatLocal = (ms: number, withWeekday = true) => {
  const date = new Date(ms);
  const text = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(
    date.getMinutes()
  )}:${pad(date.getSeconds())}`;
  return withWeekday ? `${text} ${WEEKDAYS[date.getDay()]}` : text;
};

/** UTC：2026-12-10T01:00:00Z（有毫秒时带上）。 */
export const formatUtc = (ms: number) => {
  const iso = new Date(ms).toISOString();
  return ms % 1000 === 0 ? iso.replace(".000Z", "Z") : iso;
};

/** 本机时区，如 UTC+8、UTC-3:30。 */
export const formatZone = (ms: number) => {
  const offset = -new Date(ms).getTimezoneOffset();
  const sign = offset >= 0 ? "+" : "-";
  const abs = Math.abs(offset);
  const minutes = abs % 60;
  return `UTC${sign}${Math.floor(abs / 60)}${minutes ? `:${pad(minutes)}` : ""}`;
};

export type ParsedDate = { ok: true; ms: number } | { ok: false; error: string };

/**
 * 解析日期时间：`YYYY-MM-DD[ HH:mm[:ss]]`（分隔符可为 - / .，日期与时间之间可为空格或 T），按本机时区；
 * 带 `Z` 或 `+08:00` 的 ISO 文本按其时区。
 */
export const parseDateTime = (text: string): ParsedDate => {
  const value = text.trim();
  if (!value) return { ok: false, error: "请输入日期时间" };
  if (/(Z|[+-]\d{2}:?\d{2})$/i.test(value) && /^\d{4}-\d{2}-\d{2}T/.test(value)) {
    const ms = Date.parse(value);
    return Number.isNaN(ms) ? { ok: false, error: "无法识别的时间" } : { ok: true, ms };
  }
  const match = /^(\d{4})[-/.](\d{1,2})[-/.](\d{1,2})(?:[ T](\d{1,2}):(\d{2})(?::(\d{2})(?:\.(\d{1,3}))?)?)?$/.exec(value);
  if (!match) return { ok: false, error: "格式如 2026-12-10 09:00:00" };
  const [year, month, day, hour = "0", minute = "0", second = "0", millis = "0"] = match.slice(1);
  const date = new Date(
    Number(year),
    Number(month) - 1,
    Number(day),
    Number(hour),
    Number(minute),
    Number(second),
    Number(millis.padEnd(3, "0"))
  );
  if (date.getMonth() !== Number(month) - 1 || date.getDate() !== Number(day) || Number(hour) > 23) {
    return { ok: false, error: "日期或时间超出范围" };
  }
  return { ok: true, ms: date.getTime() };
};

/** 相对时间：刚刚、5 分钟前、3 天后。 */
export const relativeLabel = (ms: number, now: number) => {
  const diff = ms - now;
  const abs = Math.abs(diff);
  const suffix = diff < 0 ? "前" : "后";
  if (abs < 60_000) return "刚刚";
  const units: [number, string][] = [
    [365 * 86_400_000, "年"],
    [30 * 86_400_000, "个月"],
    [86_400_000, "天"],
    [3_600_000, "小时"],
    [60_000, "分钟"],
  ];
  for (const [size, name] of units) {
    if (abs >= size) return `${Math.floor(abs / size)} ${name}${suffix}`;
  }
  return "刚刚";
};
