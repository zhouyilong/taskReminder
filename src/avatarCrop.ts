// 头像裁剪的几何计算（v3.2.16）。取景框是边长为 `frame` 的正方形，图片以取景框中心为原点平移、缩放，
// 始终铺满取景框。

/** 输出头像的边长。 */
export const AVATAR_SIZE = 256;
/** 相对“刚好铺满”的最大放大倍数。 */
export const MAX_ZOOM = 4;

export interface CropState {
  /** 相对“刚好铺满”的倍数，1 到 {@link MAX_ZOOM}。 */
  zoom: number;
  /** 图片中心相对取景框中心的偏移。 */
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

/** 图片刚好铺满取景框的缩放比例。 */
export const coverScale = (image: Size, frame: number) => frame / Math.min(image.width, image.height);

/** 限制倍数与偏移，让图片始终铺满取景框。 */
export const clampCrop = (image: Size, frame: number, crop: CropState): CropState => {
  const zoom = Math.min(MAX_ZOOM, Math.max(1, crop.zoom));
  const scale = coverScale(image, frame) * zoom;
  const limit = (size: number) => Math.max(0, (size * scale - frame) / 2);
  const clamp = (value: number, max: number) => (max ? Math.min(max, Math.max(-max, value)) : 0);
  return { zoom, x: clamp(crop.x, limit(image.width)), y: clamp(crop.y, limit(image.height)) };
};

/** 以取景框中的某一点为中心缩放（`cx` / `cy` 相对取景框中心），那一点下的画面保持不动。 */
export const zoomCrop = (image: Size, frame: number, crop: CropState, zoom: number, cx = 0, cy = 0): CropState => {
  const next = Math.min(MAX_ZOOM, Math.max(1, zoom));
  const ratio = next / crop.zoom;
  return clampCrop(image, frame, { zoom: next, x: cx + (crop.x - cx) * ratio, y: cy + (crop.y - cy) * ratio });
};

/** 取景框对应原图中的正方形区域。 */
export const cropSource = (image: Size, frame: number, crop: CropState) => {
  const scale = coverScale(image, frame) * crop.zoom;
  const size = frame / scale;
  return {
    x: image.width / 2 - crop.x / scale - size / 2,
    y: image.height / 2 - crop.y / scale - size / 2,
    size
  };
};
