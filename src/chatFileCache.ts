// 聊天图片的对象 URL 缓存（v3.2.6）：同一内容（SHA-256）只下载、只解码一次。
// 字节由后端从本机缓存或服务端取得并校验哈希；这里只负责在页面里复用。
import { api } from "./api";
import type { ChatAttachment } from "./types";

const MAX_URLS = 120;
const urls = new Map<string, string>();
const inflight = new Map<string, Promise<string>>();

const remember = (key: string, url: string) => {
  urls.set(key, url);
  while (urls.size > MAX_URLS) {
    const [oldest, oldUrl] = urls.entries().next().value as [string, string];
    urls.delete(oldest);
    URL.revokeObjectURL(oldUrl);
  }
};

/** 取得消息里图片的对象 URL（先查内存，再经后端缓存或下载）。 */
export const chatFileUrl = (conversationId: string, messageId: number, attachment: ChatAttachment, thumbnail = false) => {
  const key = thumbnail && attachment.thumbnailSha256 || attachment.sha256;
  const useThumbnail = key !== attachment.sha256;
  const cached = urls.get(key);
  if (cached) {
    // 刷新最近使用顺序。
    urls.delete(key);
    urls.set(key, cached);
    return Promise.resolve(cached);
  }
  const running = inflight.get(key);
  if (running) return running;
  const task: Promise<string> = api
    .chatFileBytes(conversationId, messageId, key, useThumbnail)
    .then(buffer => {
      if (inflight.get(key) !== task) throw new Error("会话已切换");
      const url = URL.createObjectURL(new Blob([buffer], { type: useThumbnail ? "image/jpeg" : attachment.mime || "application/octet-stream" }));
      remember(key, url);
      return url;
    })
    .finally(() => {
      if (inflight.get(key) === task) inflight.delete(key);
    });
  inflight.set(key, task);
  return task;
};

/** 账号切换时丢弃全部对象 URL。 */
export const clearChatFileUrls = () => {
  urls.forEach(url => URL.revokeObjectURL(url));
  urls.clear();
  inflight.clear();
};
