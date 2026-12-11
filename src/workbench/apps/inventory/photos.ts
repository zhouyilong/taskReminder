// 物品照片（v3.2.9）：上传前在前端重新编码压缩（去掉 EXIF），按哈希缓存对象 URL。
import { inventory } from "../../sdk";
import { encodePlan, fitWithin, PHOTO_SPEC } from "./logic";
import type { InventoryPhoto } from "./types";

type Mime = "image/webp" | "image/jpeg";

let preferredMime: Mime | null = null;

const toBlob = (canvas: HTMLCanvasElement, mime: Mime, quality: number) =>
  new Promise<Blob | null>(resolve => canvas.toBlob(resolve, mime, quality));

const draw = (source: ImageBitmap, edge: number) => {
  const size = fitWithin(source.width, source.height, edge);
  const canvas = document.createElement("canvas");
  canvas.width = size.width;
  canvas.height = size.height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("浏览器不支持图片处理");
  context.imageSmoothingQuality = "high";
  // 透明背景（PNG 截图）垫白底，WebP / JPEG 编码后不会变黑。
  context.fillStyle = "#ffffff";
  context.fillRect(0, 0, size.width, size.height);
  context.drawImage(source, 0, 0, size.width, size.height);
  return canvas;
};

/** WebView 支持 WebP 编码时用 WebP，否则回退 JPEG（结果只判断一次）。 */
const encode = async (canvas: HTMLCanvasElement, quality: number) => {
  const mime: Mime = preferredMime ?? "image/webp";
  let blob = await toBlob(canvas, mime, quality);
  if (!preferredMime) {
    preferredMime = blob?.type === "image/webp" ? "image/webp" : "image/jpeg";
    if (preferredMime === "image/jpeg") blob = await toBlob(canvas, "image/jpeg", quality);
  }
  if (!blob) throw new Error("图片编码失败");
  return blob;
};

export interface CompressedPhoto {
  full: Blob;
  thumb: Blob;
  width: number;
  height: number;
}

/** 大图长边 ≤ 1280 px、尽量不超过 200 KB；缩略图长边 240 px。 */
export const compressPhoto = async (source: Blob): Promise<CompressedPhoto> => {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(source, { imageOrientation: "from-image" });
  } catch {
    throw new Error("无法读取这张图片，请换一张试试");
  }
  try {
    let full: Blob | null = null;
    let size = fitWithin(bitmap.width, bitmap.height, PHOTO_SPEC.maxEdge);
    let canvasEdge = 0;
    let canvas: HTMLCanvasElement | null = null;
    for (const step of encodePlan()) {
      if (step.edge !== canvasEdge) {
        canvas = draw(bitmap, step.edge);
        canvasEdge = step.edge;
        size = { width: canvas.width, height: canvas.height };
      }
      full = await encode(canvas!, step.quality);
      if (full.size <= PHOTO_SPEC.targetBytes) break;
    }
    const thumb = await encode(draw(bitmap, PHOTO_SPEC.thumbEdge), PHOTO_SPEC.thumbQuality);
    return { full: full!, thumb, width: size.width, height: size.height };
  } finally {
    bitmap.close();
  }
};

const bytesOf = async (blob: Blob) => new Uint8Array(await blob.arrayBuffer());

/** 压缩并上传，返回照片引用（大图与缩略图各一份，服务端已有时秒传）。 */
export const uploadPhoto = async (source: Blob): Promise<InventoryPhoto> => {
  const compressed = await compressPhoto(source);
  const [full, thumb] = await Promise.all([
    inventory.uploadPhoto(await bytesOf(compressed.full)),
    inventory.uploadPhoto(await bytesOf(compressed.thumb))
  ]);
  remember(full.sha256, URL.createObjectURL(compressed.full));
  remember(thumb.sha256, URL.createObjectURL(compressed.thumb));
  return { sha256: full.sha256, thumb: thumb.sha256, width: compressed.width, height: compressed.height };
};

// ---------- 对象 URL 缓存 ----------

const MAX_URLS = 300;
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

/** 照片的对象 URL：先查内存，再经后端（本机缓存或下载）。 */
export const photoUrl = (spaceId: string, sha256: string): Promise<string> => {
  const cached = urls.get(sha256);
  if (cached) return Promise.resolve(cached);
  const running = inflight.get(sha256);
  if (running) return running;
  const task = inventory
    .photoBytes(spaceId, sha256)
    .then(buffer => {
      const url = URL.createObjectURL(new Blob([buffer]));
      remember(sha256, url);
      return url;
    })
    .finally(() => inflight.delete(sha256));
  inflight.set(sha256, task);
  return task;
};

/** 账号切换时丢弃全部对象 URL。 */
export const clearPhotoUrls = () => {
  urls.forEach(url => URL.revokeObjectURL(url));
  urls.clear();
};
