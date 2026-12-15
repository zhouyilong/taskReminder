import { describe, expect, it } from "vitest";
import {
  arrowPolygon,
  isMeaningful,
  moveRect,
  pixelHex,
  rectBetween,
  resizeRect,
  screenshotFileName,
  toolbarPosition,
  windowAt,
  type Shape
} from "./screenshot";

const bounds = { width: 1000, height: 600 };

describe("选区", () => {
  it("从任意方向拖出，限制在画面内", () => {
    expect(rectBetween({ x: 300, y: 200 }, { x: 100.4, y: -50 }, bounds)).toEqual({ x: 100, y: 0, width: 200, height: 200 });
    expect(rectBetween({ x: 900, y: 500 }, { x: 5000, y: 5000 }, bounds)).toEqual({ x: 900, y: 500, width: 100, height: 100 });
  });

  it("移动碰到边缘停住，大小不变", () => {
    const rect = { x: 100, y: 100, width: 200, height: 100 };
    expect(moveRect(rect, -500, 10, bounds)).toEqual({ x: 0, y: 110, width: 200, height: 100 });
    expect(moveRect(rect, 5000, 5000, bounds)).toEqual({ x: 800, y: 500, width: 200, height: 100 });
  });

  it("边上的调整点只改一个方向，拖过对边时翻转", () => {
    const rect = { x: 100, y: 100, width: 200, height: 100 };
    expect(resizeRect(rect, "e", { x: 400, y: 999 }, bounds)).toEqual({ x: 100, y: 100, width: 300, height: 100 });
    expect(resizeRect(rect, "nw", { x: 50, y: 60 }, bounds)).toEqual({ x: 50, y: 60, width: 250, height: 140 });
    expect(resizeRect(rect, "w", { x: 350, y: 0 }, bounds)).toEqual({ x: 300, y: 100, width: 50, height: 100 });
  });

  it("点选最上层的窗口，空白处是整个屏幕", () => {
    const top = { x: 100, y: 100, width: 200, height: 200 };
    const below = { x: 50, y: 50, width: 500, height: 400 };
    expect(windowAt([top, below], { x: 150, y: 150 }, bounds)).toBe(top);
    expect(windowAt([top, below], { x: 60, y: 60 }, bounds)).toBe(below);
    expect(windowAt([top, below], { x: 900, y: 10 }, bounds)).toEqual({ x: 0, y: 0, ...bounds });
  });
});

describe("工具栏位置", () => {
  const toolbar = { width: 300, height: 40 };
  it("下方 → 上方 → 选区内", () => {
    expect(toolbarPosition({ x: 400, y: 100, width: 400, height: 200 }, toolbar, bounds)).toEqual({ x: 500, y: 308 });
    expect(toolbarPosition({ x: 400, y: 300, width: 400, height: 290 }, toolbar, bounds)).toEqual({ x: 500, y: 252 });
    const inside = toolbarPosition({ x: 0, y: 0, ...bounds }, toolbar, bounds);
    expect(inside.x).toBe(692);
    expect(inside.y).toBeGreaterThan(500);
    expect(inside.y + toolbar.height).toBeLessThanOrEqual(bounds.height);
  });
  it("靠左的窄选区不会让工具栏跑出屏幕", () => {
    expect(toolbarPosition({ x: 5, y: 100, width: 50, height: 50 }, toolbar, bounds).x).toBe(8);
  });
});

describe("标注", () => {
  it("箭头尖在终点，起点是细尾", () => {
    const polygon = arrowPolygon({ x: 0, y: 0 }, { x: 100, y: 0 }, 4);
    expect(polygon[0]).toEqual({ x: 0, y: 0 });
    expect(polygon[3]).toEqual({ x: 100, y: 0 });
    expect(polygon[2].x).toBeCloseTo(80);
    expect(polygon[2].y).toBeCloseTo(9);
    expect(arrowPolygon({ x: 1, y: 1 }, { x: 1, y: 1 }, 4)).toEqual([]);
  });

  it("原地点一下和空文字不算标注，马赛克算", () => {
    const shape = (tool: Shape["tool"], points: Shape["points"], text?: string): Shape => ({ tool, points, text, color: "#fff", size: 2 });
    const origin = { x: 1, y: 1 };
    expect(isMeaningful(shape("rect", [origin]))).toBe(false);
    expect(isMeaningful(shape("rect", [origin, { x: 1, y: 2 }]))).toBe(false);
    expect(isMeaningful(shape("arrow", [origin, { x: 20, y: 1 }]))).toBe(true);
    expect(isMeaningful(shape("mosaic", [origin]))).toBe(true);
    expect(isMeaningful(shape("text", [origin], "  "))).toBe(false);
    expect(isMeaningful(shape("text", [origin], "看这里"))).toBe(true);
  });

  it("文件名与取色", () => {
    expect(screenshotFileName(new Date(2026, 11, 5, 9, 3, 7))).toBe("截图-20261205-090307.png");
    const pixels = new Uint8ClampedArray([0, 0, 0, 255, 255, 16, 1, 255]);
    expect(pixelHex(pixels, { width: 2, height: 1 }, { x: 1.9, y: 0 })).toBe("#ff1001");
    expect(pixelHex(pixels, { width: 2, height: 1 }, { x: 99, y: 99 })).toBe("#ff1001");
  });
});
