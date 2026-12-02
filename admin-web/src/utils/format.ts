// 时间、大小等格式化纯函数。
// - 服务端账号/会话/审计时间为 RFC 3339（UTC），按浏览器本地时区展示；
// - 业务数据时间为不带时区的本地时间字符串（YYYY-MM-DDTHH:MM:SS），原样展示不换算。

const pad = (n: number) => String(n).padStart(2, "0");

/** RFC 3339 → `YYYY-MM-DD HH:mm`（浏览器本地时区）。 */
export function formatDateTime(value: string | null | undefined, withSeconds = false): string {
  if (!value) return "-";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const base = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
  return withSeconds ? `${base}:${pad(date.getSeconds())}` : base;
}

/** 业务时间（YYYY-MM-DDTHH:MM[:SS]）→ `YYYY-MM-DD HH:mm`。 */
export function formatBusinessTime(value: string | null | undefined): string {
  if (!value) return "-";
  const match = /^(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2})/.exec(value.trim());
  return match ? `${match[1]} ${match[2]}` : value;
}

/** 业务时间 → `<input type="datetime-local">` 的值。 */
export function toDatetimeLocal(value: string | null | undefined): string {
  if (!value) return "";
  const match = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2})/.exec(value.trim());
  return match ? match[1] : "";
}

/** `<input type="datetime-local">` 的值 → 业务时间（补齐秒）；空值返回空字符串（表示清除）。 */
export function fromDatetimeLocal(value: string): string {
  const trimmed = value.trim();
  if (!trimmed) return "";
  return /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}$/.test(trimmed) ? `${trimmed}:00` : trimmed;
}

/** 相对时间（“3 分钟前”）；超过 30 天显示日期。 */
export function formatRelative(value: string | null | undefined, now = new Date()): string {
  if (!value) return "从未";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const diff = Math.round((now.getTime() - date.getTime()) / 1000);
  if (diff < 0) return formatDateTime(value);
  if (diff < 60) return "刚刚";
  if (diff < 3600) return `${Math.floor(diff / 60)} 分钟前`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} 小时前`;
  if (diff < 86400 * 30) return `${Math.floor(diff / 86400)} 天前`;
  return formatDateTime(value).slice(0, 10);
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) return "-";
  const units = ["B", "KB", "MB", "GB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit += 1;
  }
  return unit === 0 ? `${value} B` : `${value.toFixed(value >= 100 ? 0 : 1)} ${units[unit]}`;
}

export function formatDuration(totalSeconds: number): string {
  const seconds = Math.max(0, Math.floor(totalSeconds));
  const days = Math.floor(seconds / 86400);
  const hours = Math.floor((seconds % 86400) / 3600);
  const minutes = Math.floor((seconds % 3600) / 60);
  if (days > 0) return `${days} 天 ${hours} 小时`;
  if (hours > 0) return `${hours} 小时 ${minutes} 分钟`;
  return `${minutes} 分钟`;
}

/** 存储格式的标签（逗号分隔）→ 数组。 */
export function splitTags(value: string | null | undefined): string[] {
  return (value || "")
    .split(",")
    .map((tag) => tag.trim())
    .filter(Boolean);
}

/** 输入框中的标签文本（逗号、空格、顿号分隔，可带 #）→ 数组。 */
export function parseTagInput(value: string): string[] {
  return value
    .split(/[,，、\s]+/)
    .map((tag) => tag.trim().replace(/^[#＃]+/, ""))
    .filter(Boolean);
}

/** 业务时间格式的“现在”（浏览器本地时区）。 */
export function businessNow(now = new Date()): string {
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}T${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
}

/** N 个月之前的业务时间（用于“清理半年前的提醒记录”）。 */
export function monthsAgo(months: number, now = new Date()): string {
  const date = new Date(now.getFullYear(), now.getMonth() - months, now.getDate(), 0, 0, 0);
  return businessNow(date);
}
