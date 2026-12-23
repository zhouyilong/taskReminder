// 保存文件时的下载进度（v3.2.26）：纯函数，状态在 `composables/useDownloads.ts`。
import { formatFileSize } from "./chat";

export interface DownloadEntry {
  id: string;
  sha256: string;
  name: string;
  /** 附件自带的大小，不依赖响应头。 */
  total: number;
  /** 已收字节；还没开始下载（正在选保存位置，或直接取自本机缓存）时为 null。 */
  received: number | null;
  /** 已经点了取消，正在等后端停下。 */
  cancelling: boolean;
}

export type DownloadPhase = "waiting" | "downloading" | "writing" | "cancelling";

export const downloadPercent = (entry: Pick<DownloadEntry, "received" | "total">) => {
  if (entry.received === null || entry.total <= 0) return 0;
  return Math.min(100, Math.floor((entry.received * 100) / entry.total));
};

export const downloadPhase = (entry: DownloadEntry): DownloadPhase => {
  if (entry.cancelling) return "cancelling";
  if (entry.received === null) return "waiting";
  return entry.total > 0 && entry.received >= entry.total ? "writing" : "downloading";
};

/** “12.4 MB / 48 MB · 26%”；收完后为“正在写入…”。 */
export const downloadText = (entry: DownloadEntry) => {
  switch (downloadPhase(entry)) {
    case "cancelling":
      return "正在取消…";
    case "writing":
      return "正在写入…";
    case "waiting":
      return "";
    default:
      return `${formatFileSize(entry.received ?? 0)} / ${formatFileSize(entry.total)} · ${downloadPercent(entry)}%`;
  }
};

/** 真正在下载的（不含还在选保存位置的）。 */
export const activeDownloads = (entries: readonly DownloadEntry[]) => entries.filter(entry => entry.received !== null);

/** 进度条显示最近开始的一个。 */
export const latestDownload = (entries: readonly DownloadEntry[]) => {
  const active = activeDownloads(entries);
  return active[active.length - 1] ?? null;
};

/** 同一内容已在处理（按哈希判断）。 */
export const findDownload = (entries: readonly DownloadEntry[], sha256: string) =>
  entries.find(entry => entry.sha256 === sha256) ?? null;
