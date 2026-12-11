// 二维码生成（v3.2.8）：容量检查与 SVG → PNG 的尺寸计算。纠错等级 M（与扫码登录一致）。

/** 纠错等级 M、字节模式下 40 版二维码最多 2331 字节。 */
export const QR_MAX_BYTES = 2331;

export const QR_SIZES = [256, 512, 1024] as const;

export const utf8Bytes = (text: string) => new TextEncoder().encode(text).length;

export type QrCheck = { ok: true; bytes: number } | { ok: false; bytes: number; error: string };

export const checkQrText = (text: string): QrCheck => {
  const bytes = utf8Bytes(text);
  if (!text.trim()) return { ok: false, bytes, error: "请输入文本或链接" };
  if (bytes > QR_MAX_BYTES) return { ok: false, bytes, error: `内容过长（${bytes} 字节），二维码最多 ${QR_MAX_BYTES} 字节` };
  return { ok: true, bytes };
};

/** 生成 PNG 用的 SVG 文本（白底黑码，任何主题都一样，便于扫描）。 */
export const qrSvgMarkup = (size: number, path: string, pixels: number) =>
  `<svg xmlns="http://www.w3.org/2000/svg" width="${pixels}" height="${pixels}" viewBox="0 0 ${size} ${size}" shape-rendering="crispEdges"><rect width="${size}" height="${size}" fill="#ffffff"/><path d="${path}" fill="#000000"/></svg>`;
