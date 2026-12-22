<template>
  <div
    ref="root"
    class="shot"
    :style="{ cursor }"
    @pointerdown="down"
    @pointermove="move"
    @pointerup="up"
    @pointerleave="pointer = null"
    @dblclick="onDoubleClick"
    @contextmenu.prevent="back"
  >
    <canvas v-show="!scrolling" ref="baseCanvas" class="shot-layer"></canvas>
    <canvas v-show="!scrolling" ref="annotationCanvas" class="shot-layer"></canvas>
    <canvas v-show="!scrolling" ref="liveCanvas" class="shot-layer"></canvas>

    <!-- 选区外变暗：用一圈很大的阴影盖住其余部分；还没有选区时高亮鼠标下的窗口。 -->
    <div v-if="frame" class="shot-frame" :class="{ 'is-hint': phase === 'pick', 'is-scrolling': scrolling }" :style="frameStyle">
      <span v-if="!scrolling" class="shot-size" :class="{ 'is-inside': frameCss.y < 28 }">{{ frame.width }} × {{ frame.height }}</span>
      <template v-if="phase === 'selected' && !tool && !scrolling">
        <span v-for="handle in HANDLES" :key="handle" class="shot-handle" :class="`is-${handle}`" :data-handle="handle"></span>
      </template>
    </div>
    <div v-else class="shot-mask"></div>

    <textarea
      v-if="textEdit"
      ref="textInput"
      v-model="textEdit.value"
      class="shot-text"
      :style="textStyle"
      spellcheck="false"
      aria-label="文字内容"
      @pointerdown.stop
      @dblclick.stop
      @contextmenu.stop.prevent
    ></textarea>

    <div v-if="magnifierVisible && pointer && !scrolling" class="shot-magnifier" :style="magnifierStyle" aria-hidden="true">
      <canvas ref="magnifier" :width="MAGNIFIER.width" :height="MAGNIFIER.height"></canvas>
      <span>{{ Math.round(pointer.x) }}, {{ Math.round(pointer.y) }}</span>
      <span><i :style="{ background: pointerColor }"></i>{{ pointerColor }}</span>
    </div>

    <div
      v-if="phase === 'selected' && mode === 'idle' && !scrolling"
      ref="toolbar"
      class="shot-toolbar"
      role="toolbar"
      aria-label="截图工具"
      :style="toolbarStyle"
      @pointerdown.stop
      @pointermove.stop
      @pointerup.stop
      @dblclick.stop
      @contextmenu.stop.prevent
    >
      <div class="shot-tools">
        <button
          v-for="item in TOOLS"
          :key="item.key"
          type="button"
          class="shot-btn"
          :class="{ 'is-active': tool === item.key }"
          :title="item.label"
          :aria-label="item.label"
          :aria-pressed="tool === item.key"
          @click="selectTool(item.key)"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="item.icon" /></svg>
        </button>
        <i class="shot-sep"></i>
        <button type="button" class="shot-btn" title="撤销（Ctrl+Z）" aria-label="撤销" :disabled="!shapes.length" @click="undo">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 14L4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3" /></svg>
        </button>
        <button
          type="button"
          class="shot-btn"
          :title="scrollable ? '滚动截图：边滚动边拼成长图' : '滚动截图：选区太小'"
          aria-label="滚动截图"
          :disabled="busy || !scrollable"
          @click="startScroll"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 3.5h12v11H6zM12 7v12.5M8.5 16.5L12 20l3.5-3.5" /></svg>
        </button>
        <button type="button" class="shot-btn" title="另存为（Ctrl+S）" aria-label="另存为" :disabled="busy" @click="save">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4v11M7 11l5 5 5-5M5 20h14" /></svg>
        </button>
        <button type="button" class="shot-btn is-cancel" title="取消（Esc）" aria-label="取消" @click="cancel">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M6 6l12 12M18 6L6 18" /></svg>
        </button>
        <button type="button" class="shot-btn is-done" :title="doneTitle" aria-label="完成" :disabled="busy" @click="finish">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.5 4.5L19 7.5" /></svg>
          完成
        </button>
      </div>
      <div v-if="tool" class="shot-options">
        <button
          v-for="(size, index) in SIZES"
          :key="size"
          type="button"
          class="shot-btn"
          :class="{ 'is-active': level === index }"
          :aria-label="SIZE_LABELS[index]"
          :title="SIZE_LABELS[index]"
          @click="level = index"
        >
          <i class="shot-dot" :style="{ width: `${size + 4}px`, height: `${size + 4}px` }"></i>
        </button>
        <template v-if="tool !== 'mosaic'">
          <i class="shot-sep"></i>
          <button
            v-for="value in COLORS"
            :key="value"
            type="button"
            class="shot-color"
            :class="{ 'is-active': color === value }"
            :style="{ background: value }"
            :aria-label="`颜色 ${value}`"
            @click="color = value"
          ></button>
        </template>
      </div>
      <p v-if="error" class="shot-error" role="alert">{{ error }}</p>
    </div>
  </div>
</template>

<script setup lang="ts">
// 截图窗口（v3.2.16）：每块屏幕一个，显示截下的静止画面，在上面框选与标注。
// 坐标一律用画面的物理像素，显示时按 `ratio` 换成页面像素。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { errorMessage } from "./format";
import {
  CLICK_TOLERANCE,
  COLORS,
  containsPoint,
  HANDLES,
  isMeaningful,
  MIN_SCROLL_REGION,
  MIN_SIZE,
  MOSAIC_FACTOR,
  moveRect,
  pixelHex,
  rectBetween,
  resizeRect,
  SIZES,
  TEXT_SIZES,
  toolbarPosition,
  windowAt,
  type Handle,
  type Point,
  type Rect,
  type Shape,
  type Tool
} from "./screenshot";
import { createMosaic, drawShapes, exportSelection, LINE_HEIGHT, textFont } from "./screenshotRender";

interface ShotInfo {
  index: number;
  width: number;
  height: number;
  windows: Rect[];
  insert: boolean;
}

const TOOLS: { key: Tool; label: string; icon: string }[] = [
  { key: "rect", label: "矩形", icon: "M4 6h16v12H4z" },
  { key: "ellipse", label: "椭圆", icon: "M12 6c5 0 9 2.7 9 6s-4 6-9 6-9-2.7-9-6 4-6 9-6z" },
  { key: "arrow", label: "箭头", icon: "M5 19L19 5M10 5h9v9" },
  { key: "pen", label: "画笔", icon: "M4 20l1-4L16.5 4.5l3 3L8 19zM14 7l3 3" },
  { key: "mosaic", label: "马赛克", icon: "M4 4h5.3v5.3H4zM14.7 4H20v5.3h-5.3zM9.3 9.3h5.4v5.4H9.3zM4 14.7h5.3V20H4zM14.7 14.7H20V20h-5.3z" },
  { key: "text", label: "文字", icon: "M5 7V5h14v2M12 5v14M9 19h6" }
];
const SIZE_LABELS = ["细", "中", "粗"];
/** 放大镜：每个像素放大 6 倍。 */
const MAGNIFIER = { width: 126, height: 90, zoom: 6 };

const info = (window as unknown as { __SCREENSHOT__: ShotInfo }).__SCREENSHOT__;
const bounds = { width: info.width, height: info.height };
const doneTitle = info.insert ? "复制并放进聊天输入框（Enter）" : "复制到剪贴板（Enter）";

const root = ref<HTMLElement | null>(null);
const baseCanvas = ref<HTMLCanvasElement | null>(null);
const annotationCanvas = ref<HTMLCanvasElement | null>(null);
const liveCanvas = ref<HTMLCanvasElement | null>(null);
const magnifier = ref<HTMLCanvasElement | null>(null);
const toolbar = ref<HTMLElement | null>(null);
const textInput = ref<HTMLTextAreaElement | null>(null);
const pixels = shallowRef<Uint8ClampedArray | null>(null);

const viewport = ref({ width: window.innerWidth || 1, height: window.innerHeight || 1 });
/** 画面像素 ÷ 页面像素，即屏幕缩放比例。 */
const ratio = computed(() => bounds.width / viewport.value.width);
const toImage = (event: MouseEvent): Point => ({ x: event.clientX * ratio.value, y: event.clientY * ratio.value });
const toCss = (value: number) => value / ratio.value;
const cssRect = (rect: Rect): Rect => ({
  x: toCss(rect.x),
  y: toCss(rect.y),
  width: toCss(rect.width),
  height: toCss(rect.height)
});

/** 还没有选区 / 正在拖出选区 / 已有选区。 */
const phase = ref<"pick" | "selecting" | "selected">("pick");
/** 已有选区时鼠标正在做什么。 */
const mode = ref<"idle" | "move" | "resize" | "draw" | "text">("idle");
const selection = ref<Rect | null>(null);
const pointer = ref<Point | null>(null);
const tool = ref<Tool | null>(null);
const color = ref<string>(COLORS[0]);
const level = ref(1);
const shapes = shallowRef<Shape[]>([]);
const live = shallowRef<Shape | null>(null);
const textEdit = ref<{ point: Point; value: string } | null>(null);
const busy = ref(false);
const error = ref("");

let start: Point = { x: 0, y: 0 };
let origin: Rect | null = null;
let activeHandle: Handle | null = null;

const hovered = computed(() => (pointer.value ? windowAt(info.windows, pointer.value, bounds) : null));
const frame = computed(() => (phase.value === "pick" ? hovered.value : selection.value));
const frameCss = computed(() => cssRect(frame.value ?? { x: 0, y: 0, width: 0, height: 0 }));
const frameStyle = computed(() => ({
  left: `${frameCss.value.x}px`,
  top: `${frameCss.value.y}px`,
  width: `${frameCss.value.width}px`,
  height: `${frameCss.value.height}px`
}));

const cursor = computed(() => {
  if (phase.value !== "selected" || mode.value === "draw") return "crosshair";
  if (!pointer.value || !selection.value || !containsPoint(selection.value, pointer.value)) {
    return shapes.value.length ? "default" : "crosshair";
  }
  if (!tool.value) return "move";
  return tool.value === "text" ? "text" : "crosshair";
});

// ---------- 画面与标注 ----------

let mosaicCanvas: HTMLCanvasElement | null = null;
const mosaic = () => {
  mosaicCanvas ??= createMosaic(baseCanvas.value!, Math.max(4, Math.round(10 * ratio.value)));
  return mosaicCanvas;
};

const redraw = (canvas: HTMLCanvasElement | null, list: readonly Shape[]) => {
  const context = canvas?.getContext("2d");
  if (!context) return;
  drawShapes(context, list, selection.value ?? { x: 0, y: 0, width: 0, height: 0 }, mosaic);
};
// 已完成的标注与正在画的分开两层，拖动时只重画后者。
watch([shapes, selection], () => redraw(annotationCanvas.value, shapes.value));
watch(live, value => redraw(liveCanvas.value, value ? [value] : []));

const shapeSize = (value: Tool) => {
  if (value === "text") return Math.round(TEXT_SIZES[level.value] * ratio.value);
  return Math.round(SIZES[level.value] * (value === "mosaic" ? MOSAIC_FACTOR : 1) * ratio.value);
};

const addShape = (shape: Shape) => {
  if (isMeaningful(shape)) shapes.value = [...shapes.value, shape];
};
const undo = () => {
  shapes.value = shapes.value.slice(0, -1);
};
const selectTool = (value: Tool) => {
  commitText();
  tool.value = tool.value === value ? null : value;
};

// ---------- 文字 ----------

const textStyle = computed(() => {
  const edit = textEdit.value;
  if (!edit) return {};
  const size = shapeSize("text");
  const context = liveCanvas.value?.getContext("2d");
  const lines = edit.value.split("\n");
  if (context) context.font = textFont(size);
  const width = Math.max(...lines.map(line => context?.measureText(line).width ?? 0));
  return {
    left: `${toCss(edit.point.x)}px`,
    top: `${toCss(edit.point.y)}px`,
    width: `${toCss(width + size * 1.5)}px`,
    height: `${toCss(lines.length * size * LINE_HEIGHT)}px`,
    font: textFont(toCss(size)),
    lineHeight: String(LINE_HEIGHT),
    color: color.value
  };
});

const commitText = () => {
  const edit = textEdit.value;
  if (!edit) return;
  textEdit.value = null;
  addShape({ tool: "text", color: color.value, size: shapeSize("text"), points: [edit.point], text: edit.value });
};

// ---------- 鼠标 ----------

const reset = () => {
  phase.value = "pick";
  mode.value = "idle";
  selection.value = null;
  tool.value = null;
  live.value = null;
  textEdit.value = null;
  shapes.value = [];
  error.value = "";
};

const down = (event: PointerEvent) => {
  if (event.button !== 0 || busy.value) return;
  const point = toImage(event);
  pointer.value = point;
  if (textEdit.value) {
    // 点别处先结束这段文字，再点一次才写下一段。
    commitText();
    return;
  }
  start = point;
  root.value?.setPointerCapture(event.pointerId);
  const handle = (event.target as HTMLElement).dataset.handle as Handle | undefined;
  const rect = selection.value;
  if (phase.value === "selected" && rect) {
    if (handle) {
      mode.value = "resize";
      activeHandle = handle;
      origin = rect;
      return;
    }
    if (containsPoint(rect, point)) {
      if (tool.value === "text") mode.value = "text";
      else if (tool.value) {
        mode.value = "draw";
        live.value = { tool: tool.value, color: color.value, size: shapeSize(tool.value), points: [point] };
      } else {
        mode.value = "move";
        origin = rect;
      }
      return;
    }
    // 已经有标注时，点选区外不重来，避免误点丢掉标注。
    if (shapes.value.length) return;
  }
  reset();
  phase.value = "selecting";
  selection.value = null;
  // 其他屏幕上的选区作废：一次只截一块。
  void emit("screenshot-active", info.index);
};

const move = (event: PointerEvent) => {
  const point = toImage(event);
  pointer.value = point;
  if (phase.value === "selecting") {
    const far = Math.hypot(point.x - start.x, point.y - start.y) >= CLICK_TOLERANCE * ratio.value;
    if (far || selection.value) selection.value = rectBetween(start, point, bounds);
    return;
  }
  if (mode.value === "move" && origin) selection.value = moveRect(origin, point.x - start.x, point.y - start.y, bounds);
  else if (mode.value === "resize" && origin && activeHandle) selection.value = resizeRect(origin, activeHandle, point, bounds);
  else if (mode.value === "draw" && live.value) {
    const { tool: kind, points } = live.value;
    const freehand = kind === "pen" || kind === "mosaic";
    live.value = { ...live.value, points: freehand ? [...points, point] : [points[0], point] };
  }
};

const up = (event: PointerEvent) => {
  if (event.button !== 0) return;
  const point = toImage(event);
  if (phase.value === "selecting") {
    const rect = selection.value ?? windowAt(info.windows, point, bounds);
    if (rect.width < MIN_SIZE || rect.height < MIN_SIZE) {
      reset();
      return;
    }
    selection.value = rect;
    phase.value = "selected";
  } else if (mode.value === "draw" && live.value) {
    addShape(live.value);
    live.value = null;
  } else if (mode.value === "text") {
    textEdit.value = { point, value: "" };
    void nextTick(() => textInput.value?.focus());
  } else if (mode.value === "resize" && selection.value && (selection.value.width < MIN_SIZE || selection.value.height < MIN_SIZE)) {
    selection.value = origin;
  }
  mode.value = "idle";
};

const onDoubleClick = (event: MouseEvent) => {
  const rect = selection.value;
  if (phase.value === "selected" && tool.value !== "text" && rect && containsPoint(rect, toImage(event))) void finish();
};

/** 右键：先放弃选区，没有选区时结束截图。 */
const back = () => {
  if (phase.value === "pick") cancel();
  else reset();
};

// ---------- 放大镜与工具栏 ----------

const magnifierVisible = computed(() => phase.value !== "selected" || mode.value === "resize");
const pointerColor = computed(() =>
  pixels.value && pointer.value ? pixelHex(pixels.value, bounds, pointer.value) : ""
);
const magnifierStyle = computed(() => {
  if (!pointer.value) return {};
  const [width, height, gap] = [MAGNIFIER.width + 2, MAGNIFIER.height + 44, 18];
  const x = toCss(pointer.value.x);
  const y = toCss(pointer.value.y);
  return {
    left: `${x + gap + width > viewport.value.width ? x - gap - width : x + gap}px`,
    top: `${y + gap + height > viewport.value.height ? y - gap - height : y + gap}px`
  };
});
watch(
  [pointer, magnifierVisible],
  () => {
    const context = magnifier.value?.getContext("2d");
    if (!context || !pointer.value || !baseCanvas.value) return;
    const { width, height, zoom } = MAGNIFIER;
    const [columns, rows] = [width / zoom, height / zoom];
    const left = Math.floor(pointer.value.x) - Math.floor(columns / 2);
    const top = Math.floor(pointer.value.y) - Math.floor(rows / 2);
    context.imageSmoothingEnabled = false;
    context.fillStyle = "#000";
    context.fillRect(0, 0, width, height);
    context.drawImage(baseCanvas.value, left, top, columns, rows, 0, 0, width, height);
    context.strokeStyle = COLORS[4];
    context.strokeRect(Math.floor(columns / 2) * zoom + 0.5, Math.floor(rows / 2) * zoom + 0.5, zoom - 1, zoom - 1);
  },
  { flush: "post" }
);

const toolbarSize = ref({ width: 420, height: 40 });
const toolbarStyle = computed(() => {
  const rect = selection.value;
  if (!rect) return {};
  const { x, y } = toolbarPosition(cssRect(rect), toolbarSize.value, viewport.value);
  return { left: `${x}px`, top: `${y}px` };
});
watch(
  [toolbar, tool, error],
  () => {
    const element = toolbar.value;
    if (element) toolbarSize.value = { width: element.offsetWidth, height: element.offsetHeight };
  },
  { flush: "post" }
);

// ---------- 完成、保存与取消 ----------

const run = async (task: (png: Uint8Array) => Promise<unknown>) => {
  if (phase.value !== "selected" || !selection.value || busy.value) return;
  commitText();
  // 文字刚写进标注，等画布重画完再导出。
  await nextTick();
  busy.value = true;
  error.value = "";
  try {
    await task(await exportSelection(baseCanvas.value!, annotationCanvas.value!, selection.value));
  } catch (caught) {
    error.value = errorMessage(caught);
  } finally {
    busy.value = false;
  }
};
const finish = () => run(png => api.screenshotFinish(png));
const save = () => run(png => api.screenshotSave(png));

// ---------- 滚动截图（v3.2.17）：本窗口只留遮罩与边框，按钮在另开的面板里 ----------

const scrolling = ref(false);
const scrollable = computed(
  () => selection.value !== null && selection.value.width >= MIN_SCROLL_REGION && selection.value.height >= MIN_SCROLL_REGION
);
const startScroll = async () => {
  if (!selection.value || busy.value) return;
  busy.value = true;
  error.value = "";
  scrolling.value = true;
  // 等静止画面真正从屏幕上消失，后端才能截到下面的窗口。
  await nextTick();
  await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  try {
    await api.screenshotScrollStart(selection.value);
  } catch (caught) {
    scrolling.value = false;
    error.value = errorMessage(caught);
  } finally {
    busy.value = false;
  }
};

const cancel = () => {
  api.screenshotCancel().catch(caught => console.warn("[screenshot] 取消失败", caught));
};

const NUDGE: Record<string, [number, number]> = {
  ArrowLeft: [-1, 0],
  ArrowRight: [1, 0],
  ArrowUp: [0, -1],
  ArrowDown: [0, 1]
};
const onKeydown = (event: KeyboardEvent) => {
  if (event.isComposing) return;
  if (scrolling.value) {
    if (event.key === "Escape") cancel();
    return;
  }
  if (textEdit.value) {
    // 写文字时按键归输入框；Esc 只放弃这段文字。
    if (event.key === "Escape") textEdit.value = null;
    else if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) commitText();
    else return;
    event.preventDefault();
    return;
  }
  const command = event.ctrlKey || event.metaKey;
  const key = event.key.toLowerCase();
  if (event.key === "Escape") cancel();
  else if (event.key === "Enter" || (command && key === "c")) void finish();
  else if (command && key === "s") void save();
  else if (command && key === "z") undo();
  else if (NUDGE[event.key] && phase.value === "selected" && selection.value) {
    selection.value = moveRect(selection.value, ...NUDGE[event.key], bounds);
  } else return;
  event.preventDefault();
};

const onResize = () => {
  viewport.value = { width: window.innerWidth || 1, height: window.innerHeight || 1 };
};

// ---------- 诊断：正式版看不到控制台，关键步骤写进 logs/screenshot.log ----------

const log = (message: string) => {
  api.screenshotLog(message).catch(caught => console.warn("[screenshot] 写日志失败", caught));
};
/** 窗口显示后有没有真的刷新过画面：没有时窗口是透明的，却仍盖着桌面。 */
const reportPainted = async () => {
  const painted = await Promise.race([
    new Promise<boolean>(resolve => requestAnimationFrame(() => requestAnimationFrame(() => resolve(true)))),
    new Promise<boolean>(resolve => setTimeout(() => resolve(false), 2000))
  ]);
  log(
    `${painted ? "已刷新画面" : "2 秒内没有刷新画面"}，页面 ${window.innerWidth}x${window.innerHeight}，` +
      `像素比 ${window.devicePixelRatio}，${document.visibilityState}`
  );
};

let unlisten: UnlistenFn | null = null;
onMounted(async () => {
  window.addEventListener("keydown", onKeydown);
  window.addEventListener("resize", onResize);
  for (const canvas of [baseCanvas.value!, annotationCanvas.value!, liveCanvas.value!]) {
    canvas.width = bounds.width;
    canvas.height = bounds.height;
  }
  const began = performance.now();
  const elapsed = () => Math.round(performance.now() - began);
  try {
    const data = new Uint8ClampedArray(await api.screenshotFrame());
    const loaded = elapsed();
    baseCanvas.value!.getContext("2d")!.putImageData(new ImageData(data, bounds.width, bounds.height), 0, 0);
    pixels.value = data;
    log(`画面 ${bounds.width}x${bounds.height} 取回 ${loaded} ms，画好 ${elapsed()} ms`);
    await api.screenshotReady();
  } catch (caught) {
    console.error("[screenshot] 读取画面失败", caught);
    api.screenshotFailed(`读取画面失败：${errorMessage(caught)}`).catch(cancel);
    return;
  }
  void reportPainted();
  try {
    unlisten = await listen<number>("screenshot-active", event => {
      if (event.payload !== info.index) reset();
    });
  } catch (caught) {
    console.warn("[screenshot] 监听其他屏幕失败", caught);
  }
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", onKeydown);
  window.removeEventListener("resize", onResize);
  unlisten?.();
});
</script>

<style>
html.screenshot-mode,
html.screenshot-mode body,
html.screenshot-mode #screenshot {
  width: 100%;
  height: 100%;
  margin: 0;
  overflow: hidden;
  background: transparent;
}
</style>

<style scoped>
.shot {
  position: fixed;
  inset: 0;
  overflow: hidden;
  user-select: none;
  touch-action: none;
  font-family: var(--font-sans);
}

.shot-layer {
  position: absolute;
  inset: 0;
  width: 100vw;
  height: 100vh;
  pointer-events: none;
}

.shot-mask {
  position: absolute;
  inset: 0;
  background: var(--shot-mask);
  pointer-events: none;
}

.shot-frame {
  position: absolute;
  box-sizing: border-box;
  outline: 1.5px solid var(--primary);
  box-shadow: 0 0 0 200vmax var(--shot-mask);
  pointer-events: none;
}

.shot-frame.is-hint {
  outline-width: 3px;
  outline-offset: -3px;
}

/* 边框离选区一个像素，不会被截进去。 */
.shot-frame.is-scrolling {
  outline-offset: 1px;
}

.shot-size {
  position: absolute;
  left: 0;
  bottom: calc(100% + 6px);
  padding: 2px 7px;
  border-radius: 5px;
  background: var(--bg-elevated);
  color: var(--text-title);
  font-size: var(--font-caption);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}

.shot-size.is-inside {
  bottom: auto;
  top: 6px;
  left: 6px;
}

.shot-handle {
  position: absolute;
  width: 8px;
  height: 8px;
  box-sizing: border-box;
  border: 1.5px solid var(--primary);
  border-radius: 50%;
  background: var(--app-icon-fg);
  pointer-events: auto;
}

/* 实际可点范围比看到的圆点大一圈。 */
.shot-handle::after {
  content: "";
  position: absolute;
  inset: -6px;
}

.shot-handle.is-nw, .shot-handle.is-n, .shot-handle.is-ne { top: -5px; }
.shot-handle.is-sw, .shot-handle.is-s, .shot-handle.is-se { bottom: -5px; }
.shot-handle.is-nw, .shot-handle.is-w, .shot-handle.is-sw { left: -5px; }
.shot-handle.is-ne, .shot-handle.is-e, .shot-handle.is-se { right: -5px; }
.shot-handle.is-n, .shot-handle.is-s { left: calc(50% - 4px); cursor: ns-resize; }
.shot-handle.is-e, .shot-handle.is-w { top: calc(50% - 4px); cursor: ew-resize; }
.shot-handle.is-nw, .shot-handle.is-se { cursor: nwse-resize; }
.shot-handle.is-ne, .shot-handle.is-sw { cursor: nesw-resize; }

.shot-text {
  position: absolute;
  box-sizing: content-box;
  min-width: 0;
  min-height: 0;
  margin: 0;
  padding: 0;
  overflow: hidden;
  border: none;
  outline: 1px dashed var(--primary);
  outline-offset: 3px;
  background: transparent;
  white-space: pre;
  resize: none;
}

.shot-magnifier {
  position: absolute;
  display: flex;
  flex-direction: column;
  gap: 2px;
  padding-bottom: 5px;
  overflow: hidden;
  border: 1px solid var(--border-strong);
  border-radius: 8px;
  background: var(--bg-elevated);
  color: var(--text-base);
  font-size: var(--font-caption);
  font-variant-numeric: tabular-nums;
  pointer-events: none;
}

.shot-magnifier span {
  display: flex;
  align-items: center;
  gap: 5px;
  padding: 0 7px;
}

.shot-magnifier i {
  width: 10px;
  height: 10px;
  border: 1px solid var(--border-strong);
  border-radius: 2px;
}

.shot-toolbar {
  position: absolute;
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 5px;
  cursor: default;
}

.shot-tools,
.shot-options {
  display: flex;
  align-items: center;
  gap: 2px;
  padding: 4px;
  border: 1px solid var(--border-strong);
  border-radius: 10px;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-float);
}

.shot-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  min-width: 30px;
  height: 30px;
  padding: 0 6px;
  border: none;
  border-radius: 7px;
  background: transparent;
  color: var(--text-base);
  font: inherit;
  font-size: var(--font-meta);
  cursor: pointer;
}

.shot-btn svg {
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.7;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.shot-btn:hover:not(:disabled) {
  background: var(--bg-hover);
}

.shot-btn:disabled {
  opacity: 0.4;
  cursor: default;
}

.shot-btn.is-active {
  background: var(--primary-soft);
  color: var(--primary-text);
}

.shot-btn.is-cancel {
  color: var(--danger-text);
}

.shot-btn.is-done {
  padding: 0 10px;
  background: var(--primary);
  color: var(--text-on-primary);
}

.shot-btn.is-done:hover:not(:disabled) {
  background: var(--primary);
  filter: brightness(1.07);
}

.shot-sep {
  width: 1px;
  height: 18px;
  margin: 0 4px;
  background: var(--border-strong);
}

.shot-dot {
  border-radius: 50%;
  background: currentColor;
}

.shot-color {
  width: 20px;
  height: 20px;
  margin: 0 3px;
  padding: 0;
  border: 1px solid var(--border-strong);
  border-radius: 50%;
  cursor: pointer;
}

.shot-color.is-active {
  outline: 2px solid var(--primary);
  outline-offset: 2px;
}

.shot-error {
  margin: 0;
  padding: 5px 10px;
  border-radius: 7px;
  background: var(--bg-elevated);
  color: var(--danger-text);
  font-size: var(--font-meta);
}
</style>
