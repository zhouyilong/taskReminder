// 聊天图片与文件的纯函数（v3.2.7，测试见 chatFiles.spec.ts）：“聊天文件”页的占用构成，
// 以及“在线聊天”页发送图片 / 文件前的类型判断、大小校验与 SHA-256。
import type { AdminChatFileStats } from "../types";
import { formatBytes } from "./format";

/** 占比（0–100，保留一位小数）；总量为 0 时为 0。 */
export function percentOf(part: number, total: number): number {
  if (!total || total <= 0 || !part || part <= 0) return 0;
  return Math.min(100, Math.round((part / total) * 1000) / 10);
}

export interface StorageSegment {
  key: "image" | "file";
  label: string;
  count: number;
  bytes: number;
  percent: number;
}

/** 存储构成：图片与其他文件各占多少；旧服务端没有 `imageBytes` 时按 0 计。 */
export function storageSegments(stats: AdminChatFileStats | null): StorageSegment[] {
  if (!stats) return [];
  const imageBytes = Math.min(stats.imageBytes ?? 0, stats.totalBytes);
  const fileBytes = Math.max(0, stats.totalBytes - imageBytes);
  return [
    { key: "image", label: "图片", count: stats.imageCount, bytes: imageBytes, percent: percentOf(imageBytes, stats.totalBytes) },
    {
      key: "file",
      label: "其他文件",
      count: Math.max(0, stats.totalCount - stats.imageCount),
      bytes: fileBytes,
      percent: percentOf(fileBytes, stats.totalBytes)
    }
  ];
}

/** 服务端会当作图片的类型（与服务端按文件头判定的范围一致；SVG 一律按文件）。 */
const IMAGE_MIMES = new Set(["image/png", "image/jpeg", "image/gif", "image/webp", "image/bmp"]);

/** 按浏览器给出的类型预判发成图片还是文件（服务端会再按文件头确认）。 */
export function guessKind(file: { type: string }): "image" | "file" {
  return IMAGE_MIMES.has(file.type.toLowerCase()) ? "image" : "file";
}

export interface FileLimits {
  imageMaxBytes: number;
  fileMaxBytes: number;
}

/** 超出上限时返回提示，否则 null。没有上限信息（旧服务端）时不在本地拦截。 */
export function sizeError(file: { name: string; size: number; type: string }, limits: FileLimits | null): string | null {
  if (file.size <= 0) return `“${file.name}”是空文件`;
  if (!limits) return null;
  const image = guessKind(file) === "image";
  const max = image ? limits.imageMaxBytes : limits.fileMaxBytes;
  if (file.size <= max) return null;
  return `“${file.name}”超过${image ? "图片" : "文件"}大小上限 ${formatBytes(max)}`;
}

/** 粘贴的截图没有文件名时补一个。 */
export function pastedName(type: string, now = new Date()): string {
  const ext = type.split("/")[1]?.replace("jpeg", "jpg") || "png";
  const pad = (n: number) => String(n).padStart(2, "0");
  return `截图-${now.getFullYear()}${pad(now.getMonth() + 1)}${pad(now.getDate())}-${pad(now.getHours())}${pad(now.getMinutes())}${pad(now.getSeconds())}.${ext}`;
}

/**
 * 计算 SHA-256（十六进制）。浏览器只在安全上下文（HTTPS / localhost）提供 `crypto.subtle`，
 * 拿不到时返回 null：跳过秒传，直接上传，由服务端计算哈希。
 */
export async function sha256Hex(blob: Blob): Promise<string | null> {
  const subtle = globalThis.crypto?.subtle;
  if (!subtle) return null;
  const digest = await subtle.digest("SHA-256", await blob.arrayBuffer());
  return Array.from(new Uint8Array(digest), (b) => b.toString(16).padStart(2, "0")).join("");
}
