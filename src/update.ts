// 标题栏“当前版本”区域的新版本轻量提示（替代 v3.0.5 及以前的全局更新横幅）。
import type { UpdaterSnapshot } from "./types";

export type VersionBadgeAction = "install" | "download" | null;

export interface VersionBadgeView {
  /** 是否显示红点与“有新版本”标记。 */
  highlight: boolean;
  /** 版本号右侧的短标记，空字符串表示不显示。 */
  hint: string;
  /** 点击版本区域时触发的动作：install 打开安装确认，download 开始下载，null 无动作。 */
  action: VersionBadgeAction;
  title: string;
}

/** 根据更新状态生成标题栏版本区域的展示：只在有可用或已就绪的新版本时醒目提示。 */
export function buildVersionBadge(status: UpdaterSnapshot | null, appVersion: string): VersionBadgeView {
  const current = appVersion ? `当前版本 v${appVersion}` : "当前版本";
  const release = status?.release;
  if (!status || !release) {
    return { highlight: false, hint: "", action: null, title: current };
  }
  switch (status.phase) {
    case "ready":
      return {
        highlight: true,
        hint: "有新版本",
        action: "install",
        title: `${current}，新版本 v${release.version} 已下载完成，点击立即更新`
      };
    case "available":
      return {
        highlight: true,
        hint: "有新版本",
        action: "download",
        title: `${current}，发现新版本 v${release.version}，点击下载更新`
      };
    case "installing":
      return {
        highlight: true,
        hint: "正在安装…",
        action: null,
        title: `正在准备安装 v${release.version}`
      };
    default:
      return { highlight: false, hint: "", action: null, title: current };
  }
}
