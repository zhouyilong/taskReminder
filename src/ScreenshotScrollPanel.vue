<template>
  <main class="scroll-shot" aria-label="滚动截图">
    <div class="scroll-shot-preview">
      <canvas ref="canvas" aria-label="已截取的内容"></canvas>
    </div>
    <p class="scroll-shot-size">{{ progress.rows ? `已截 ${progress.rows} 像素高` : "准备中…" }}</p>
    <p class="scroll-shot-hint" :class="{ 'is-warning': progress.status === 'lost' }" role="status">{{ error || hint }}</p>
    <div class="scroll-shot-actions">
      <button type="button" class="button secondary" :disabled="busy || progress.status === 'full'" @click="toggleAuto">
        {{ progress.auto ? "停止滚动" : "自动滚动" }}
      </button>
      <button type="button" class="button secondary" :disabled="busy" @click="cancel">取消</button>
      <button type="button" class="button" :disabled="busy || !progress.rows" @click="finish">{{ busy ? "生成中…" : "完成" }}</button>
    </div>
  </main>
</template>

<script setup lang="ts">
// 滚动截图的控制面板（v3.2.17）：显示预览与按钮，截取与拼接在后端 screenshot/scroll.rs。
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "./api";
import { errorMessage } from "./format";
import { decodePreview, SCROLL_HINTS, type ScrollProgress } from "./screenshot";

const canvas = ref<HTMLCanvasElement | null>(null);
const progress = ref<ScrollProgress>({ rows: 0, status: "running", auto: false });
const busy = ref(false);
const error = ref("");
const hint = computed(() => (progress.value.auto ? "正在自动滚动，移开鼠标即停止" : SCROLL_HINTS[progress.value.status]));

let loading = false;
let wanted = false;
/** 同一时间只取一张预览，取的过程中又有变化时再取一次。 */
const refresh = async () => {
  if (loading) {
    wanted = true;
    return;
  }
  loading = true;
  try {
    const box = canvas.value!.parentElement!;
    const ratio = window.devicePixelRatio || 1;
    const image = decodePreview(
      await api.screenshotScrollPreview(Math.round(box.clientWidth * ratio), Math.round(box.clientHeight * ratio))
    );
    if (image && canvas.value) {
      canvas.value.width = image.width;
      canvas.value.height = image.height;
      canvas.value.getContext("2d")!.putImageData(image, 0, 0);
    }
  } catch (caught) {
    console.warn("[screenshot] 读取预览失败", caught);
  } finally {
    loading = false;
    if (wanted) {
      wanted = false;
      void refresh();
    }
  }
};

const run = async (task: () => Promise<unknown>) => {
  error.value = "";
  try {
    await task();
  } catch (caught) {
    error.value = errorMessage(caught);
  }
};
const toggleAuto = () => run(() => api.screenshotScrollAuto(!progress.value.auto));
const cancel = () => run(() => api.screenshotCancel());
const finish = async () => {
  busy.value = true;
  await run(() => api.screenshotScrollFinish());
  busy.value = false;
};

let unlisten: UnlistenFn | null = null;
onMounted(async () => {
  await run(async () => {
    // 后端在没有变化时也会定时重发，只在高度变化时重新取预览。
    unlisten = await listen<ScrollProgress>("screenshot-scroll", ({ payload }) => {
      const grown = payload.rows !== progress.value.rows;
      progress.value = payload;
      if (grown) void refresh();
    });
  });
  void refresh();
});
onBeforeUnmount(() => unlisten?.());
</script>

<style scoped>
.scroll-shot {
  position: fixed;
  inset: 0;
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding: 10px;
  box-sizing: border-box;
  border: 1px solid var(--border-strong);
  border-radius: 12px;
  background: var(--bg-elevated);
  color: var(--text-base);
  font-family: var(--font-sans);
  user-select: none;
}

/* 内容不足一屏时靠上，更长时只显示末尾。 */
.scroll-shot-preview {
  flex: 1;
  min-height: 0;
  overflow: hidden;
  border-radius: 8px;
  background: var(--bg-subtle);
}

.scroll-shot-preview canvas {
  display: block;
  width: 100%;
}

.scroll-shot p {
  margin: 0;
  font-size: var(--font-meta);
  line-height: 1.5;
  text-align: center;
}

.scroll-shot-size {
  color: var(--text-title);
  font-variant-numeric: tabular-nums;
}

.scroll-shot-hint {
  min-height: 36px;
  color: var(--text-muted);
}

.scroll-shot-hint.is-warning {
  color: var(--warning-text);
}

.scroll-shot-actions {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 6px;
}

.scroll-shot-actions .button {
  min-width: 0;
  padding: 6px 4px;
  justify-content: center;
}

.scroll-shot-actions .button:first-child {
  grid-column: 1 / -1;
}
</style>

<style>
html.screenshot-mode,
.screenshot-mode body {
  background: transparent;
}
</style>
