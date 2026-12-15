// 头像的对象 URL 缓存（v3.2.16）：同一内容（SHA-256）只取一次，内容变了哈希也变，不用失效。
import { api } from "./api";

const urls = new Map<string, Promise<string>>();

export const avatarUrl = (sha256: string): Promise<string> => {
  const cached = urls.get(sha256);
  if (cached) return cached;
  const task = api.chatAvatarBytes(sha256).then(bytes => URL.createObjectURL(new Blob([bytes])));
  urls.set(sha256, task);
  // 取失败（离线等）时不缓存，下次显示再试。
  task.catch(() => {
    if (urls.get(sha256) === task) urls.delete(sha256);
  });
  return task;
};

/** 账号切换时丢弃全部对象 URL。 */
export const clearAvatarUrls = () => {
  urls.forEach(task => task.then(url => URL.revokeObjectURL(url)).catch(() => undefined));
  urls.clear();
};
