/// <reference types="vite/client" />
// 版本更新日志（v3.2.4）：构建时把 docs/release-notes/*.md 打包进前端，离线也能查看全部历史版本。
// 纯函数测试在 changelog.spec.ts。

export interface ChangelogEntry {
  /** 不带 v 前缀的版本号，如 `3.2.4`。 */
  version: string;
  /** 去掉首行一级标题后的 Markdown 正文。 */
  notes: string;
}

/** 升级后“新版本说明未读”的本机记录键。 */
export const LAST_SEEN_VERSION_KEY = "changelogLastSeenVersion";

const VERSION_FILE = /(?:^|\/)v(\d+\.\d+\.\d+)\.md$/;

/** 比较两个 `x.y.z` 版本号，a 较新时返回正数。 */
export function compareVersions(a: string, b: string): number {
  const pa = a.split(".").map(part => Number.parseInt(part, 10) || 0);
  const pb = b.split(".").map(part => Number.parseInt(part, 10) || 0);
  for (let i = 0; i < Math.max(pa.length, pb.length); i += 1) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff) return diff;
  }
  return 0;
}

/** 去掉开头的一级标题（如“# 任务提醒 v3.2.3”），弹窗里已有版本号。 */
export function stripTitle(markdown: string): string {
  return markdown.replace(/^﻿?\s*#\s[^\n]*\n+/, "").trim();
}

/** 由“文件路径 → 原文”整理出按版本从新到旧排列的更新日志。 */
export function buildChangelog(files: Record<string, string>): ChangelogEntry[] {
  const byVersion = new Map<string, string>();
  for (const [path, raw] of Object.entries(files)) {
    const match = VERSION_FILE.exec(path);
    if (!match || typeof raw !== "string") continue;
    byVersion.set(match[1], stripTitle(raw));
  }
  return [...byVersion.entries()]
    .map(([version, notes]) => ({ version, notes }))
    .sort((a, b) => compareVersions(b.version, a.version));
}

/**
 * 标题栏是否提示“新版本说明”：升级后（记录的版本比当前旧）且本版本有说明时提示。
 * 首次安装没有记录，只记下当前版本、不提示。
 */
export function shouldHighlightChangelog(
  lastSeen: string | null,
  current: string,
  entries: readonly ChangelogEntry[]
): boolean {
  if (!current || !lastSeen) return false;
  if (compareVersions(current, lastSeen) <= 0) return false;
  return entries.some(entry => entry.version === current);
}

let cache: ChangelogEntry[] | null = null;

/** 打包进来的全部版本说明。 */
export function loadChangelog(): ChangelogEntry[] {
  if (!cache) {
    const files = import.meta.glob<string>("../docs/release-notes/v*.md", {
      query: "?raw",
      import: "default",
      eager: true
    });
    cache = buildChangelog(files);
  }
  return cache;
}
