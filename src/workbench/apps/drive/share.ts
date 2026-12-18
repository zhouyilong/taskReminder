// 微盘分享（v3.2.23）的纯函数：提取码、有效期、链接与复制文案、从文字里识别分享链接。
// 提取码规则与服务端 `task_reminder_core::drive_share::normalize_password` 一致。
import type { ChatAttachment } from "../../../types";
import type { DriveShare, SharedNode } from "./types";

/** 分享码长度（字母与数字）。 */
export const CODE_LENGTH = 10;
/** 系统随机提取码用的字符：去掉容易看错的 0 o 1 l i。 */
export const PASSWORD_ALPHABET = "abcdefghjkmnpqrstuvwxyz23456789";

export const EXPIRY_OPTIONS: { days: number | null; label: string }[] = [
  { days: 1, label: "1 天" },
  { days: 7, label: "7 天" },
  { days: 30, label: "30 天" },
  { days: null, label: "永久" }
];
export const DEFAULT_EXPIRY_DAYS = 7;

export const randomPassword = (random: () => number = Math.random) =>
  Array.from({ length: 4 }, () => PASSWORD_ALPHABET[Math.floor(random() * PASSWORD_ALPHABET.length)]).join("");

/** 提取码：小写、4–8 位字母或数字；空为不设。合法时返回空字符串。 */
export const normalizePassword = (raw: string) => raw.trim().toLowerCase();
export const passwordError = (raw: string) =>
  /^[a-z0-9]{4,8}$/.test(normalizePassword(raw)) ? "" : "提取码须为 4–8 位字母或数字";

/** 分享链接：服务端配置了对外地址时用它，否则用连接的服务器地址。 */
export const shareLink = (share: Pick<DriveShare, "code" | "url" | "password">, serverUrl: string, withPassword = false) => {
  const base = share.url || `${serverUrl.replace(/\/+$/, "")}/s/${share.code}`;
  return withPassword && share.password ? `${base}?pwd=${share.password}` : base;
};

/** 复制或发送到聊天的文字。 */
export const shareText = (share: Pick<DriveShare, "code" | "url" | "password" | "title">, serverUrl: string, withPassword = false) => {
  const lines = [`「${share.title}」来自任务提醒微盘的分享`, `链接：${shareLink(share, serverUrl, withPassword)}`];
  if (share.password) lines.push(`提取码：${share.password}`);
  return lines.join("\n");
};

/** 从粘贴的文字（链接、带提取码的整段分享文案）里识别分享码与提取码。 */
export const parseShareText = (text: string): { code: string; password: string } | null => {
  const link = /\/s\/([A-Za-z0-9]{10})(?![A-Za-z0-9])(?:\?[^\s]*?\bpwd=([A-Za-z0-9]{4,8}))?/.exec(text);
  const bare = link ? null : /^\s*([A-Za-z0-9]{10})\s*$/.exec(text);
  const code = link?.[1] ?? bare?.[1];
  if (!code) return null;
  const labelled = /提取码\s*[:：]?\s*([A-Za-z0-9]{4,8})(?![A-Za-z0-9])/.exec(text);
  return { code, password: normalizePassword(link?.[2] ?? labelled?.[1] ?? "") };
};

/** 聊天里的链接是否像分享链接（`…/s/<分享码>`）：是时先在应用内打开，打不开再交给浏览器。 */
export const shareLinkCode = (url: string) => {
  try {
    const parsed = new URL(url);
    if (!/^https?:$/.test(parsed.protocol)) return null;
    const match = /\/s\/([A-Za-z0-9]{10})\/?$/.exec(parsed.pathname);
    if (!match) return null;
    const pwd = parsed.searchParams.get("pwd") ?? "";
    return { code: match[1], password: /^[A-Za-z0-9]{4,8}$/.test(pwd) ? pwd.toLowerCase() : "" };
  } catch {
    return null;
  }
};

const DAY = 86_400_000;

/** 有效期文案：永久有效 / N 天后过期 / N 小时后过期 / 已过期（不足整数的向上取整）。 */
export const expiryText = (expiresAt: string | null | undefined, now = Date.now()) => {
  if (!expiresAt) return "永久有效";
  const left = new Date(expiresAt).getTime() - now;
  if (left <= 0) return "已过期";
  // 向上取整：刚建的 7 天分享显示“7 天后过期”。
  if (left > DAY) return `${Math.ceil(left / DAY)} 天后过期`;
  return `${Math.ceil(left / 3_600_000)} 小时后过期`;
};

export const STATUS_LABELS: Record<DriveShare["status"], string> = {
  active: "有效",
  expired: "已过期",
  invalid: "已失效"
};

/** 已失效的原因。 */
export const invalidReason = (share: Pick<DriveShare, "status" | "liveCount" | "spaceName">) => {
  if (share.status !== "invalid") return "";
  return share.liveCount === 0 ? "分享的文件已被删除" : "你已不能访问这个微盘";
};

/** 分享里的文件当作附件，供缩略图、预览、另存与复制图片使用。 */
export const sharedAttachment = (node: SharedNode): ChatAttachment => ({
  id: node.id,
  name: node.name,
  size: node.size,
  mime: node.mime,
  sha256: node.sha256,
  thumbnailSha256: node.thumbnailSha256 ?? null,
  available: Boolean(node.sha256)
});

/** 文件夹里有几项（直接下级）。 */
export const childCounts = (nodes: readonly SharedNode[]) => {
  const counts = new Map<string, number>();
  for (const node of nodes) if (node.parentId) counts.set(node.parentId, (counts.get(node.parentId) ?? 0) + 1);
  return counts;
};
