// 截图的选区几何与标注（v3.2.16），纯函数。坐标一律是画面的物理像素，以这块屏幕左上角为原点。

export interface Point {
  x: number;
  y: number;
}

export interface Rect extends Point {
  width: number;
  height: number;
}

export interface Bounds {
  width: number;
  height: number;
}

/** 选区的八个调整点：n / s / e / w 及四角。 */
export type Handle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";
export const HANDLES: readonly Handle[] = ["nw", "n", "ne", "e", "se", "s", "sw", "w"];

export type Tool = "rect" | "ellipse" | "arrow" | "pen" | "mosaic" | "text";

/** 一处标注。`rect` / `ellipse` / `arrow` 用起点与终点，`pen` / `mosaic` 用全部点，`text` 用左上角。 */
export interface Shape {
  tool: Tool;
  color: string;
  /** 线宽或字号（物理像素）。 */
  size: number;
  points: Point[];
  text?: string;
}

/** 标注颜色：画在截图上的内容色，与界面主题无关。 */
export const COLORS = ["#f5222d", "#fa8c16", "#fadb14", "#52c41a", "#1677ff", "#ffffff", "#1f1f1f"] as const;
/** 三档粗细（逻辑像素）；马赛克与文字按倍数放大。 */
export const SIZES = [2, 4, 7] as const;
export const MOSAIC_FACTOR = 6;
export const TEXT_SIZES = [16, 22, 32] as const;

/** 按下后移动不到这么远（逻辑像素）算点击：选中鼠标下的窗口。 */
export const CLICK_TOLERANCE = 4;
/** 小于这个边长的选区没有意义。 */
export const MIN_SIZE = 3;

const clamp = (value: number, min: number, max: number) => Math.min(max, Math.max(min, value));

/** 两个对角点之间的矩形（取整，限制在画面内）。 */
export const rectBetween = (a: Point, b: Point, bounds: Bounds): Rect => {
  const left = clamp(Math.round(Math.min(a.x, b.x)), 0, bounds.width);
  const top = clamp(Math.round(Math.min(a.y, b.y)), 0, bounds.height);
  const right = clamp(Math.round(Math.max(a.x, b.x)), 0, bounds.width);
  const bottom = clamp(Math.round(Math.max(a.y, b.y)), 0, bounds.height);
  return { x: left, y: top, width: right - left, height: bottom - top };
};

/** 平移选区，碰到画面边缘停住、大小不变。 */
export const moveRect = (rect: Rect, dx: number, dy: number, bounds: Bounds): Rect => ({
  ...rect,
  x: clamp(Math.round(rect.x + dx), 0, bounds.width - rect.width),
  y: clamp(Math.round(rect.y + dy), 0, bounds.height - rect.height)
});

/** 拖动调整点到某个位置；拖过对边时自动翻转。 */
export const resizeRect = (rect: Rect, handle: Handle, to: Point, bounds: Bounds): Rect => {
  const right = rect.x + rect.width;
  const bottom = rect.y + rect.height;
  const a = { x: handle.includes("w") ? to.x : rect.x, y: handle.includes("n") ? to.y : rect.y };
  const b = { x: handle.includes("e") ? to.x : right, y: handle.includes("s") ? to.y : bottom };
  return rectBetween(a, b, bounds);
};

export const containsPoint = (rect: Rect, point: Point) =>
  point.x >= rect.x && point.y >= rect.y && point.x < rect.x + rect.width && point.y < rect.y + rect.height;

/** 鼠标下最上层的窗口（`windows` 从上到下排列）；没有时是整个屏幕。 */
export const windowAt = (windows: readonly Rect[], point: Point, bounds: Bounds): Rect =>
  windows.find(rect => containsPoint(rect, point)) ?? { x: 0, y: 0, ...bounds };

/**
 * 工具栏左上角的位置（逻辑像素）：优先在选区下方右对齐，放不下时放上方，
 * 上下都放不下（选区接近全屏）时放进选区内底部。
 */
export const toolbarPosition = (rect: Rect, toolbar: Bounds, viewport: Bounds, gap = 8): Point => {
  const x = clamp(rect.x + rect.width - toolbar.width, gap, Math.max(gap, viewport.width - toolbar.width - gap));
  const below = rect.y + rect.height + gap;
  if (below + toolbar.height + gap <= viewport.height) return { x, y: below };
  const above = rect.y - toolbar.height - gap;
  if (above >= gap) return { x, y: above };
  return { x, y: clamp(below - gap * 2 - toolbar.height, gap, Math.max(gap, viewport.height - toolbar.height - gap)) };
};

/** 箭头的轮廓：从细尾到箭头尖的实心多边形，太短时按长度缩小箭头。 */
export const arrowPolygon = (from: Point, to: Point, size: number): Point[] => {
  const dx = to.x - from.x;
  const dy = to.y - from.y;
  const length = Math.hypot(dx, dy);
  if (!length) return [];
  const [ux, uy] = [dx / length, dy / length];
  const head = Math.min(length, size * 5);
  const wing = head * 0.45;
  const neck = head * 0.22;
  const at = (along: number, side: number): Point => ({
    x: to.x - ux * along - uy * side,
    y: to.y - uy * along + ux * side
  });
  return [from, at(head * 0.85, neck), at(head, wing), to, at(head, -wing), at(head * 0.85, -neck)];
};

/** 没有画出东西的标注（原地点一下、空文字）不保留。 */
export const isMeaningful = (shape: Shape) => {
  if (shape.tool === "text") return Boolean(shape.text?.trim());
  // 马赛克点一下也会盖住一块。
  if (shape.tool === "mosaic") return shape.points.length > 0;
  const [first, ...rest] = shape.points;
  return rest.some(point => Math.hypot(point.x - first.x, point.y - first.y) >= 2);
};

const pad = (value: number) => String(value).padStart(2, "0");

/** 截图文件名：`截图-20261215-093005.png`。 */
export const screenshotFileName = (date: Date) =>
  `截图-${date.getFullYear()}${pad(date.getMonth() + 1)}${pad(date.getDate())}-${pad(date.getHours())}${pad(date.getMinutes())}${pad(date.getSeconds())}.png`;

/** 放大镜下方的颜色值。`pixels` 是整屏 RGBA。 */
export const pixelHex = (pixels: Uint8ClampedArray, bounds: Bounds, point: Point) => {
  const x = clamp(Math.floor(point.x), 0, bounds.width - 1);
  const y = clamp(Math.floor(point.y), 0, bounds.height - 1);
  const index = (y * bounds.width + x) * 4;
  return `#${[0, 1, 2].map(offset => pixels[index + offset].toString(16).padStart(2, "0")).join("")}`;
};

// ---------- 滚动截图（v3.2.17），对应 src-tauri/src/screenshot/scroll.rs ----------

/** 选区的宽和高都不小于这么多（物理像素）才能滚动截图。 */
export const MIN_SCROLL_REGION = 80;

export interface ScrollProgress {
  rows: number;
  status: "running" | "lost" | "bottom" | "full";
  auto: boolean;
}

export const SCROLL_HINTS: Record<ScrollProgress["status"], string> = {
  running: "在选区内慢慢向下滚动，或点“自动滚动”",
  lost: "滚动太快，请往回滚一点再继续",
  bottom: "已到底部，点“完成”",
  full: "已到最大长度，点“完成”"
};

/** 预览数据：前 8 字节为小端的宽与高，其后是 RGBA；内容不完整时为空。 */
export const decodePreview = (buffer: ArrayBuffer): ImageData | null => {
  if (buffer.byteLength <= 8) return null;
  const view = new DataView(buffer);
  const [width, height] = [view.getUint32(0, true), view.getUint32(4, true)];
  if (!width || !height || buffer.byteLength !== 8 + width * height * 4) return null;
  return new ImageData(new Uint8ClampedArray(buffer, 8), width, height);
};
