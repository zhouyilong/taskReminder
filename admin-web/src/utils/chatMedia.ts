// 后台在线聊天的图片缓存（v3.2.7）：按 SHA-256 缓存成 data URL（部署的 CSP 只允许 `img-src 'self' data:`），
// 最多保留 60 张，超出时丢掉最早加入的。下载文件不进缓存。
import { chatApi } from "../api/endpoints";
import type { ChatMessage } from "../types";

const MAX_IMAGES = 60;
const images = new Map<string, string>();
const loading = new Map<string, Promise<string>>();

export function blobToDataUrl(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error("读取图片失败"));
    reader.readAsDataURL(blob);
  });
}

async function fetchBlob(message: ChatMessage, thumbnail = false) {
  const response = await chatApi.messageFile(message.conversationId, message.id, thumbnail);
  return response.blob();
}

/** 图片消息的 data URL（同一内容只下载一次）。 */
export function imageDataUrl(message: ChatMessage, thumbnail = false): Promise<string> {
  const previewHash = thumbnail && message.attachment?.thumbnailSha256;
  const key = previewHash || message.attachment?.sha256 || `msg-${message.id}`;
  const cached = images.get(key);
  if (cached) return Promise.resolve(cached);
  const pending = loading.get(key);
  if (pending) return pending;
  const task = fetchBlob(message, Boolean(previewHash))
    .then(blobToDataUrl)
    .then((url) => {
      images.set(key, url);
      while (images.size > MAX_IMAGES) {
        const oldest = images.keys().next().value;
        if (oldest === undefined) break;
        images.delete(oldest);
      }
      return url;
    })
    .finally(() => loading.delete(key));
  loading.set(key, task);
  return task;
}

/** 下载图片或文件到本机。 */
export async function downloadAttachment(message: ChatMessage) {
  const blob = await fetchBlob(message);
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = message.attachment?.name || message.content || "文件";
  link.click();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
