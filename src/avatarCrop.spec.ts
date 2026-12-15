import { describe, expect, it } from "vitest";
import { clampCrop, coverScale, cropSource, MAX_ZOOM, zoomCrop } from "./avatarCrop";

const wide = { width: 800, height: 400 };
const FRAME = 200;

describe("avatarCrop", () => {
  it("默认取图片中间最大的正方形", () => {
    expect(coverScale(wide, FRAME)).toBe(0.5);
    expect(cropSource(wide, FRAME, { zoom: 1, x: 0, y: 0 })).toEqual({ x: 200, y: 0, size: 400 });
  });

  it("图片始终铺满取景框", () => {
    // 铺满时宽 400、高 200：左右各能移动 100，上下不能动。
    expect(clampCrop(wide, FRAME, { zoom: 0.2, x: 999, y: -50 })).toEqual({ zoom: 1, x: 100, y: 0 });
    const source = cropSource(wide, FRAME, clampCrop(wide, FRAME, { zoom: 1, x: 999, y: 0 }));
    expect(source).toEqual({ x: 0, y: 0, size: 400 });
    expect(clampCrop(wide, FRAME, { zoom: 99, x: 0, y: 0 }).zoom).toBe(MAX_ZOOM);
  });

  it("以鼠标位置为中心缩放时，鼠标下的画面不动", () => {
    const before = { zoom: 1, x: 0, y: 0 };
    const after = zoomCrop(wide, FRAME, before, 2, 40, -30);
    const at = (crop: typeof before) => {
      const scale = coverScale(wide, FRAME) * crop.zoom;
      return [(40 - crop.x) / scale, (-30 - crop.y) / scale];
    };
    expect(at(after)).toEqual(at(before));
  });
});
