<template>
  <Teleport to="body">
    <div class="image-viewer" role="dialog" aria-modal="true" aria-label="查看图片" @wheel.prevent="wheel">
      <header>
        <span class="viewer-name" :title="name">{{ name }}</span>
        <span v-if="images.length > 1">{{ position + 1 }} / {{ images.length }}</span>
        <button type="button" aria-label="关闭预览" @click="emit('close')">✕</button>
      </header>
      <div ref="stage" class="viewer-stage" @click.self="emit('close')">
        <img v-if="url" :key="url" :src="url" :alt="name" draggable="false"
          :style="imageStyle" @load="measure" @error="failed = true"
          @dblclick="toggleSize" @pointerdown="grab" @pointermove="move" @lostpointercapture="drag = null" />
        <span v-if="failed" role="alert">图片加载失败</span>
        <span v-else-if="!natural.width">正在加载图片…</span>
        <button v-if="position > 0" class="viewer-prev" type="button" aria-label="上一张" @click="step(-1)">‹</button>
        <button v-if="position + 1 < images.length" class="viewer-next" type="button" aria-label="下一张" @click="step(1)">›</button>
      </div>
      <DownloadBar class="viewer-download" />
      <footer>
        <button type="button" aria-label="缩小" @click="zoom(0.8)">−</button>
        <output>{{ Math.round(scale * 100) }}%</output>
        <button type="button" aria-label="放大" @click="zoom(1.25)">＋</button>
        <button type="button" @click="fit">适应窗口</button>
        <button type="button" @click="reset(1)">原始大小</button>
        <button v-if="current?.copy" type="button" :disabled="copying" @click="copy">{{ copyLabel }}</button>
        <button v-if="current?.save" type="button" @click="save">另存为</button>
      </footer>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
// 图片查看器：缩放、拖动、前后切换、复制与另存（v3.2.11 起用于聊天，v3.2.16 起与物品管理共用）。
// 不关心图片从哪里来，地址、复制与另存都由调用方给出。
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { errorMessage } from "../format";
import type { ViewerImage } from "../imageViewer";
import DownloadBar from "./DownloadBar.vue";

const props = defineProps<{ images: ViewerImage[]; initial: string }>();
const emit = defineEmits<{ close: [] }>();
const selected = ref(props.initial);
const position = computed(() => props.images.findIndex(image => image.key === selected.value));
const current = computed<ViewerImage | undefined>(() => props.images[position.value]);
const name = computed(() => current.value?.name ?? "");
const url = ref("");
const failed = ref(false);
const stage = ref<HTMLElement>();
const natural = ref({ width: 0, height: 0 });
const scale = ref(1);
const x = ref(0);
const y = ref(0);
const drag = ref<{ x: number; y: number } | null>(null);
const imageStyle = computed(() => ({
  width: natural.value.width * scale.value + "px",
  height: natural.value.height * scale.value + "px",
  transform: `translate(${x.value}px, ${y.value}px)`,
  cursor: drag.value ? "grabbing" : "grab"
}));

const reset = (value: number) => {
  scale.value = value;
  x.value = y.value = 0;
};
const fitted = () => Math.min(1, (stage.value?.clientWidth ?? 0) / natural.value.width,
  (stage.value?.clientHeight ?? 0) / natural.value.height);
const fit = () => { if (natural.value.width) reset(fitted()); };
const measure = (event: Event) => {
  const image = event.target as HTMLImageElement;
  natural.value = { width: image.naturalWidth, height: image.naturalHeight };
  fit();
};
const clamp = (offset: number, size: number, viewport: number) => {
  const limit = Math.max(0, (size * scale.value - viewport) / 2);
  return Math.max(-limit, Math.min(limit, offset));
};
const pan = (left: number, top: number) => {
  if (!stage.value) return;
  x.value = clamp(left, natural.value.width, stage.value.clientWidth);
  y.value = clamp(top, natural.value.height, stage.value.clientHeight);
};
const zoom = (factor: number, cx = 0, cy = 0) => {
  if (!natural.value.width) return;
  const previous = scale.value;
  scale.value = Math.min(8, Math.max(Math.min(fitted(), 0.1), previous * factor));
  pan(cx + (x.value - cx) * scale.value / previous, cy + (y.value - cy) * scale.value / previous);
};
const wheel = (event: WheelEvent) => {
  const box = stage.value?.getBoundingClientRect();
  if (box && event.deltaY) zoom(event.deltaY < 0 ? 1.15 : 1 / 1.15,
    event.clientX - box.left - box.width / 2, event.clientY - box.top - box.height / 2);
};
const toggleSize = () => scale.value === fitted() ? reset(fitted() < 1 ? 1 : 2) : fit();
const grab = (event: PointerEvent) => {
  (event.target as HTMLElement).setPointerCapture(event.pointerId);
  drag.value = { x: event.clientX - x.value, y: event.clientY - y.value };
};
const move = (event: PointerEvent) => {
  if (drag.value) pan(event.clientX - drag.value.x, event.clientY - drag.value.y);
};
const step = (direction: number) => {
  const image = position.value < 0 ? undefined : props.images[position.value + direction];
  if (image) selected.value = image.key;
};

watch(selected, async () => {
  const image = current.value;
  if (!image) return;
  failed.value = false;
  natural.value = { width: 0, height: 0 };
  url.value = "";
  try {
    const result = await image.load();
    if (selected.value === image.key) url.value = result;
  } catch {
    if (selected.value === image.key) failed.value = true;
  }
}, { immediate: true });
// 正在看的图片没有了（消息被撤回、照片被移除）。
watch(position, index => { if (index < 0) emit("close"); });
const save = async () => {
  try {
    await current.value?.save?.();
  } catch (error) {
    alert(errorMessage(error));
  }
};
// v3.2.14：复制原图到剪贴板。
const copying = ref(false);
const copyLabel = ref("复制图片");
let copyTimer: number | undefined;
const copy = async () => {
  const image = current.value;
  if (!image?.copy || copying.value) return;
  copying.value = true;
  try {
    await image.copy();
    copyLabel.value = "已复制";
  } catch (error) {
    copyLabel.value = "复制失败";
    alert(errorMessage(error));
  } finally {
    copying.value = false;
    window.clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => (copyLabel.value = "复制图片"), 1500);
  }
};
const keydown = (event: KeyboardEvent) => {
  if (event.key === "Tab") {
    const controls = [...document.querySelectorAll<HTMLButtonElement>(".image-viewer button")];
    const index = controls.findIndex(button => button === document.activeElement);
    controls[(index + (event.shiftKey ? -1 : 1) + controls.length) % controls.length]?.focus();
  } else if (event.key === "Escape") emit("close");
  else if (event.key === "ArrowLeft") void step(-1);
  else if (event.key === "ArrowRight") void step(1);
  else if (event.key === "=" || event.key === "+") zoom(1.25);
  else if (event.key === "-") zoom(0.8);
  else if (event.key === "0") fit();
  else return;
  event.preventDefault();
  event.stopImmediatePropagation();
};
const previousFocus = document.activeElement;
onMounted(() => {
  document.querySelector<HTMLButtonElement>(".image-viewer button")?.focus();
  window.addEventListener("keydown", keydown, true);
  window.addEventListener("resize", fit);
});
onBeforeUnmount(() => {
  window.removeEventListener("keydown", keydown, true);
  window.removeEventListener("resize", fit);
  window.clearTimeout(copyTimer);
  if (previousFocus instanceof HTMLElement) previousFocus.focus({ preventScroll: true });
});
</script>

<style scoped>
.image-viewer {
  position: fixed;
  inset: 0;
  z-index: 1200;
  display: grid;
  grid-template-rows: auto minmax(0, 1fr) auto;
  background: var(--bg-content);
  background: color-mix(in srgb, var(--bg-content) 94%, transparent);
  color: var(--text-title);
  user-select: none;
}

header, footer {
  display: flex;
  align-items: center;
  justify-content: center;
  gap: 8px;
  padding: 10px 16px;
  background: var(--bg-surface);
  font-size: var(--font-meta);
}

.viewer-download {
  margin: 0 16px 8px;
}

.viewer-name {
  flex: 1;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.viewer-stage {
  position: relative;
  display: grid;
  place-items: center;
  overflow: hidden;
  cursor: zoom-out;
}

img {
  position: absolute;
  max-width: none;
  max-height: none;
  touch-action: none;
}

output {
  min-width: 54px;
  text-align: center;
  font-variant-numeric: tabular-nums;
}

button {
  min-width: 32px;
  padding: 7px 10px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-elevated);
  color: var(--text-base);
  cursor: pointer;
}

button:hover {
  background: var(--primary-soft);
  color: var(--primary-text);
}

.viewer-prev, .viewer-next {
  position: absolute;
  left: 12px;
  font-size: 24px;
}

.viewer-next {
  left: auto;
  right: 12px;
}
</style>
