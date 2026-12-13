// 书的封面（v3.2.14）：上传前在前端重新编码压缩（与收纳照片同一套规则），按哈希缓存对象 URL。
import { reading } from "../../sdk";
import { compressPhoto } from "../inventory/photos";
import type { ReadingCover } from "./types";

const bytesOf = async (blob: Blob) => new Uint8Array(await blob.arrayBuffer());

/** 压缩并上传封面（大图与缩略图各一份，服务端已有时秒传）。 */
export const uploadCover = async (source: Blob): Promise<ReadingCover> => {
  const compressed = await compressPhoto(source);
  const [full, thumb] = await Promise.all([
    reading.uploadCover(await bytesOf(compressed.full)),
    reading.uploadCover(await bytesOf(compressed.thumb))
  ]);
  remember(full.sha256, URL.createObjectURL(compressed.full));
  remember(thumb.sha256, URL.createObjectURL(compressed.thumb));
  return { sha256: full.sha256, thumb: thumb.sha256 };
};

const MAX_URLS = 200;
const urls = new Map<string, string>();
const inflight = new Map<string, Promise<string>>();

const remember = (sha256: string, url: string) => {
  const old = urls.get(sha256);
  if (old && old !== url) URL.revokeObjectURL(old);
  urls.delete(sha256);
  urls.set(sha256, url);
  while (urls.size > MAX_URLS) {
    const [oldest, oldUrl] = urls.entries().next().value as [string, string];
    urls.delete(oldest);
    URL.revokeObjectURL(oldUrl);
  }
};

/** 封面的对象 URL：先查内存，再经后端（本机缓存或下载）。 */
export const coverUrl = (readerId: string, sha256: string): Promise<string> => {
  const cached = urls.get(sha256);
  if (cached) return Promise.resolve(cached);
  const running = inflight.get(sha256);
  if (running) return running;
  const task = reading
    .coverBytes(readerId, sha256)
    .then(buffer => {
      const url = URL.createObjectURL(new Blob([buffer]));
      remember(sha256, url);
      return url;
    })
    .finally(() => inflight.delete(sha256));
  inflight.set(sha256, task);
  return task;
};
