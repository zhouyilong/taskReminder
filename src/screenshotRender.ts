// 把标注画到画布上（v3.2.16）：屏幕上的预览与最终导出共用，保证所见即所得。
import { arrowPolygon, rectBetween, type Bounds, type Rect, type Shape } from "./screenshot";

const FONT = '"Microsoft YaHei UI", "Microsoft YaHei", "PingFang SC", sans-serif';
export const LINE_HEIGHT = 1.3;
export const textFont = (size: number) => `600 ${size}px ${FONT}`;

type Canvas = HTMLCanvasElement;

const createCanvas = ({ width, height }: Bounds): [Canvas, CanvasRenderingContext2D] => {
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("无法创建画布");
  return [canvas, context];
};

/** 整屏的马赛克版本：缩小再放大（不插值）。画马赛克时只露出涂抹过的部分。 */
export const createMosaic = (base: Canvas, block: number): Canvas => {
  const small = { width: Math.max(1, Math.ceil(base.width / block)), height: Math.max(1, Math.ceil(base.height / block)) };
  const [tiny, tinyContext] = createCanvas(small);
  tinyContext.drawImage(base, 0, 0, small.width, small.height);
  const [canvas, context] = createCanvas(base);
  context.imageSmoothingEnabled = false;
  context.drawImage(tiny, 0, 0, small.width * block, small.height * block);
  return canvas;
};

const strokePath = (context: CanvasRenderingContext2D, { points, size, color }: Shape) => {
  context.strokeStyle = color;
  context.lineWidth = size;
  context.lineCap = context.lineJoin = "round";
  context.beginPath();
  context.moveTo(points[0].x, points[0].y);
  // 只有一个点时画出一个圆点。
  if (points.length === 1) context.lineTo(points[0].x + 0.01, points[0].y);
  points.slice(1).forEach(point => context.lineTo(point.x, point.y));
  context.stroke();
};

const drawShape = (context: CanvasRenderingContext2D, shape: Shape, mosaic: () => Canvas) => {
  const { tool, points, size, color } = shape;
  const bounds = context.canvas;
  const first = points[0];
  const last = points[points.length - 1];
  if (!first) return;
  context.strokeStyle = context.fillStyle = color;
  context.lineWidth = size;
  context.lineJoin = "round";
  switch (tool) {
    case "rect": {
      const rect = rectBetween(first, last, bounds);
      context.strokeRect(rect.x, rect.y, rect.width, rect.height);
      break;
    }
    case "ellipse": {
      const rect = rectBetween(first, last, bounds);
      context.beginPath();
      context.ellipse(rect.x + rect.width / 2, rect.y + rect.height / 2, rect.width / 2, rect.height / 2, 0, 0, Math.PI * 2);
      context.stroke();
      break;
    }
    case "arrow": {
      const polygon = arrowPolygon(first, last, size * 1.6);
      if (!polygon.length) break;
      context.beginPath();
      polygon.forEach((point, index) => (index ? context.lineTo(point.x, point.y) : context.moveTo(point.x, point.y)));
      context.closePath();
      context.fill();
      break;
    }
    case "pen":
      strokePath(context, shape);
      break;
    case "mosaic": {
      // 先画出涂抹的轨迹，再用“只保留重叠部分”换成马赛克画面。图层只取轨迹所在的范围，4K 屏上也不卡。
      const margin = Math.ceil(size / 2) + 1;
      const xs = points.map(point => point.x);
      const ys = points.map(point => point.y);
      const left = Math.floor(Math.min(...xs)) - margin;
      const top = Math.floor(Math.min(...ys)) - margin;
      const [layer, layerContext] = createCanvas({
        width: Math.ceil(Math.max(...xs)) + margin - left,
        height: Math.ceil(Math.max(...ys)) + margin - top
      });
      layerContext.translate(-left, -top);
      strokePath(layerContext, { ...shape, color: "#000" });
      layerContext.globalCompositeOperation = "source-in";
      layerContext.drawImage(mosaic(), 0, 0);
      context.drawImage(layer, left, top);
      break;
    }
    case "text":
      context.font = textFont(size);
      context.textBaseline = "top";
      (shape.text ?? "").split("\n").forEach((line, index) => {
        // 行高比字号大，文字在行内垂直居中，与输入框里的位置一致。
        context.fillText(line, first.x, first.y + size * (index * LINE_HEIGHT + (LINE_HEIGHT - 1) / 2));
      });
      break;
  }
};

/** 在 `context` 上画出全部标注，只露出选区内的部分。 */
export const drawShapes = (context: CanvasRenderingContext2D, shapes: readonly Shape[], clip: Rect, mosaic: () => Canvas) => {
  context.clearRect(0, 0, context.canvas.width, context.canvas.height);
  context.save();
  context.beginPath();
  context.rect(clip.x, clip.y, clip.width, clip.height);
  context.clip();
  shapes.forEach(shape => drawShape(context, shape, mosaic));
  context.restore();
};

/** 导出选区：原画面 + 标注，PNG。 */
export const exportSelection = async (base: Canvas, annotations: Canvas, rect: Rect): Promise<Uint8Array> => {
  const [canvas, context] = createCanvas(rect);
  for (const layer of [base, annotations]) {
    context.drawImage(layer, rect.x, rect.y, rect.width, rect.height, 0, 0, rect.width, rect.height);
  }
  const blob = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("生成图片失败");
  return new Uint8Array(await blob.arrayBuffer());
};
