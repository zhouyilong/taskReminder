// 运行模式与云端服务地址的纯函数工具（测试在 cloudMode.spec.ts）。
import type { AppMode, BusinessDataCounts, CloudStatus } from "./types";

/** 待办多次提醒（v3.2.0），与 `task_reminder_core::protocol::SYNC_FEATURE_TASK_REMINDER_OFFSETS` 一致。 */
export const SYNC_FEATURE_TASK_REMINDER_OFFSETS = "task.reminderOffsets";
/** 循环提醒附加参数（v3.2.0），与 `SYNC_FEATURE_RECURRING_REPEAT_OPTIONS` 一致。 */
export const SYNC_FEATURE_RECURRING_REPEAT_OPTIONS = "recurring.repeatOptions";
/** 计时记录同步表（v3.2.2），与 `SYNC_FEATURE_TIME_SESSIONS` 一致。 */
export const SYNC_FEATURE_TIME_SESSIONS = "time.sessions";

/**
 * 能否使用依赖某个同步字段的功能：本地模式总是可以；云端模式要求服务端在健康接口的
 * `syncFeatures` 中声明支持。旧服务端或尚未取到声明（`null`）时按不支持处理，
 * 否则新字段写进本机后无法同步到其他设备。
 */
export function supportsSyncFeature(
  mode: AppMode,
  syncFeatures: readonly string[] | null | undefined,
  feature: string
): boolean {
  if (mode !== "cloud") return true;
  return !!syncFeatures?.includes(feature);
}

/**
 * 点击左上角徽标的动作：`settings` 打开设置（本地模式、需要登录），`sync` 立即与云端同步（已连接），
 * `reconnect` 立即重连（已离线，v3.2.4 起不再一键切回本地，切换在设置中进行），`null` 不响应（合并中、同步中）。
 */
export type ModeBadgeAction = "settings" | "sync" | "reconnect" | null;

export interface ModeBadgeView {
  label: string;
  tone: "local" | "connected" | "syncing" | "offline";
  action: ModeBadgeAction;
  title: string;
  /** 正在同步或后台合并时显示加载动效。 */
  busy: boolean;
}

export interface ModeBadgeOptions {
  /** 前端发起的同步尚未结束（含最短展示时长），即使后端状态已回到 connected 也显示“同步中”。 */
  syncing?: boolean;
  /** 当前时间（Unix 毫秒），用于提示“N 秒后自动重连”。 */
  now?: number;
}

/** 离线时距离下次自动重连的提示文字；没有安排或已到时间时为空。 */
export function formatRetryHint(retryAt: number | null | undefined, now: number): string {
  if (!retryAt) return "";
  const seconds = Math.ceil((retryAt - now) / 1000);
  return seconds > 0 ? `${seconds} 秒后自动重连` : "正在自动重连…";
}

/** 后台合并进度文案：总数未知时只显示“正在合并”。 */
export function formatMergeProgress(merge?: { done: number; total: number } | null): string {
  if (!merge) return "";
  if (!merge.total) return "正在合并…";
  const percent = Math.min(100, Math.floor((merge.done * 100) / merge.total));
  return `正在合并 ${percent}%`;
}

/** 判断一个 IPv4 地址是否属于本机或局域网私有网段。 */
function isPrivateIpv4(host: string): boolean {
  const parts = host.split(".").map(Number);
  if (parts.length !== 4 || parts.some(n => !Number.isInteger(n) || n < 0 || n > 255)) {
    return false;
  }
  const [a, b] = parts;
  if (a === 127 || a === 10) return true;
  if (a === 192 && b === 168) return true;
  if (a === 172 && b >= 16 && b <= 31) return true;
  return false;
}

/**
 * 填写非 `https://` 且非本机/局域网地址时返回 true，用于在界面给出明文传输提示。
 */
export function isInsecureRemoteUrl(rawUrl: string): boolean {
  const trimmed = rawUrl.trim();
  if (!trimmed) return false;
  let parsed: URL;
  try {
    parsed = new URL(trimmed);
  } catch {
    return false;
  }
  if (parsed.protocol !== "http:") {
    return false;
  }
  const host = parsed.hostname.replace(/^\[|\]$/g, "").toLowerCase();
  if (host === "localhost" || host === "::1" || host.endsWith(".local")) {
    return false;
  }
  if (isPrivateIpv4(host)) {
    return false;
  }
  return true;
}

export function totalBusinessCount(counts?: BusinessDataCounts | null): number {
  if (!counts) return 0;
  return (
    (counts.activeTasks || 0) +
    (counts.completedTasks || 0) +
    (counts.recurringTasks || 0) +
    (counts.reminderRecords || 0)
  );
}

export function formatBusinessCountsSummary(counts?: BusinessDataCounts | null): string {
  if (!counts) return "0 条数据";
  const parts: string[] = [];
  if (counts.activeTasks > 0) parts.push(`${counts.activeTasks} 条未完成待办`);
  if (counts.completedTasks > 0) parts.push(`${counts.completedTasks} 条已办`);
  if (counts.recurringTasks > 0) parts.push(`${counts.recurringTasks} 条循环提醒`);
  if (counts.reminderRecords > 0) parts.push(`${counts.reminderRecords} 条提醒记录`);
  return parts.length ? parts.join("、") : "暂无业务数据";
}

/** 标题栏运行模式与全局同步状态徽标（左上角）。 */
export function buildModeBadge(status: CloudStatus | null, options: ModeBadgeOptions = {}): ModeBadgeView {
  if (status?.merge) {
    const { done, total } = status.merge;
    return {
      label: formatMergeProgress(status.merge),
      tone: "syncing",
      action: null,
      busy: true,
      title: total
        ? `正在后台将本地数据合并到云端（${done}/${total}），期间可继续使用`
        : "正在后台将本地数据合并到云端，期间可继续使用"
    };
  }
  if (!status || status.mode === "local") {
    return {
      label: "本地",
      tone: "local",
      action: "settings",
      busy: false,
      title: "当前为本地模式，点击打开设置可切换至云端模式"
    };
  }
  const displayName = (status.nickname || status.username || "未登录").trim();
  if (!status.loggedIn || status.state === "auth_required") {
    return {
      label: "云端 · 请登录",
      tone: "offline",
      action: "settings",
      busy: false,
      title: status.error || "云端登录态已失效，点击重新登录或切换至本地模式"
    };
  }
  if (status.state === "offline") {
    const suffix = status.pendingCount > 0 ? `（${status.pendingCount} 条待同步）` : "";
    const retry = formatRetryHint(status.retryAt, options.now ?? Date.now());
    return {
      label: `云端 · 已离线${suffix}`,
      tone: "offline",
      action: "reconnect",
      busy: false,
      title: [status.error, retry, "点击立即重连"].filter(Boolean).join("\n")
    };
  }
  if (status.state === "syncing" || options.syncing) {
    return {
      label: "同步中…",
      tone: "syncing",
      action: null,
      busy: true,
      title: `正在与云端同步：${displayName}（${status.serverUrl}）`
    };
  }
  return {
    label: `云端 · ${displayName}`,
    tone: "connected",
    action: "sync",
    busy: false,
    title: `云端已连接：${displayName}（${status.serverUrl}），点击立即同步`
  };
}

/** 生成 16 位随机强密码（不含易混淆字符），供管理员建号/重置密码使用。 */
export function generateStrongPassword(length = 16): string {
  const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*";
  const result: string[] = [];
  if (typeof crypto !== "undefined" && crypto.getRandomValues) {
    const buf = new Uint32Array(length);
    crypto.getRandomValues(buf);
    for (let i = 0; i < length; i += 1) {
      result.push(alphabet[buf[i] % alphabet.length]);
    }
  } else {
    for (let i = 0; i < length; i += 1) {
      result.push(alphabet[Math.floor(Math.random() * alphabet.length)]);
    }
  }
  return result.join("");
}
