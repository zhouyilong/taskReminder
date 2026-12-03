// 标题栏“当前版本”区域：点击主动检查更新，并在原位显示检查、下载进度与可安装的新版本。
import type { UpdaterSnapshot } from "./types";

/** check 检查更新（有新版本时接着下载），install 打开安装确认，notes 查看更新内容（不支持一键安装的平台）。 */
export type VersionBadgeAction = "check" | "install" | "notes" | null;

/** 点击检查后的短暂反馈：latest 已是最新，failed 检查失败。 */
export type VersionBadgeFeedback = "latest" | "failed" | null;

export interface VersionBadgeView {
  /** 是否显示红点与高亮（有可用或已就绪的新版本）。 */
  highlight: boolean;
  /** 是否以错误配色显示。 */
  danger: boolean;
  /** 是否正在检查、下载、校验或安装（显示转圈，点击无动作）。 */
  busy: boolean;
  /** 下载进度百分比（0-100），不在下载或校验时为 null。 */
  progress: number | null;
  /** 版本号右侧的短标记，空字符串表示不显示。 */
  hint: string;
  action: VersionBadgeAction;
  title: string;
}

export function downloadPercent(status: UpdaterSnapshot): number {
  const total = status.release?.fileSize ?? 0;
  if (!total) return 0;
  return Math.max(0, Math.min(100, Math.floor(status.downloadedBytes * 100 / total)));
}

export function buildVersionBadge(
  status: UpdaterSnapshot | null,
  appVersion: string,
  feedback: VersionBadgeFeedback = null,
  checkRequested = false
): VersionBadgeView {
  const current = appVersion ? `当前版本 v${appVersion}` : "当前版本";
  const base: VersionBadgeView = {
    highlight: false, danger: false, busy: false, progress: null, hint: "", action: "check",
    title: `${current}，点击检查更新`
  };
  const failed = (detail: string | null | undefined): VersionBadgeView => ({
    ...base,
    danger: true,
    hint: "检查失败",
    title: `${current}，检查更新失败${detail ? `：${detail}` : ""}，点击重试`
  });
  const checking: VersionBadgeView = {
    ...base, busy: true, hint: "检查中…", action: null, title: `${current}，正在检查更新…`
  };
  if (checkRequested && (!status || ["idle", "available", "error"].includes(status.phase))) return checking;
  if (!status) {
    return feedback === "failed" ? failed(null) : base;
  }
  const release = status.release;
  const next = release ? `v${release.version}` : "新版本";
  switch (status.phase) {
    case "checking":
      return checking;
    case "available":
      if (!release) return base;
      return status.platformSupported
        ? { ...base, highlight: true, hint: "有新版本", title: `${current}，发现新版本 ${next}，点击下载更新` }
        : {
          ...base, highlight: true, hint: "有新版本", action: "notes",
          title: `${current}，发现新版本 ${next}（当前平台不支持一键安装），点击查看更新内容`
        };
    case "downloading": {
      const percent = downloadPercent(status);
      return {
        ...base, busy: true, progress: percent, hint: `下载中 ${percent}%`, action: null,
        title: `正在下载 ${next}（${percent}%）`
      };
    }
    case "verifying":
      return { ...base, busy: true, progress: 100, hint: "校验中…", action: null, title: `正在校验 ${next} 安装包` };
    case "ready":
      if (!release) return base;
      return {
        ...base, highlight: true, hint: `新版本 ${next}，点击安装`, action: "install",
        title: `${current}，新版本 ${next} 已下载完成，点击安装`
      };
    case "installing":
      return { ...base, highlight: true, busy: true, hint: "正在安装…", action: null, title: `正在准备安装 ${next}` };
    case "error":
      if (release) {
        return {
          ...base, danger: true, hint: "更新失败",
          title: `${current}，更新 ${next} 失败${status.error ? `：${status.error}` : ""}，点击重试`
        };
      }
      // 后台自动检查失败（例如离线）时保持安静，只在用户点击检查后提示。
      return feedback === "failed" ? failed(status.error) : { ...base, title: `${current}，上次检查更新失败，点击重试` };
    default:
      if (feedback === "failed") return failed(status.error);
      if (feedback === "latest") return { ...base, hint: "已是最新", title: `${current}，已是最新版本` };
      return base;
  }
}
