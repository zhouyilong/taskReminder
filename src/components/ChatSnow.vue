<template>
  <canvas v-if="running" ref="canvas" class="chat-snow" aria-hidden="true"></canvas>
</template>

<script setup lang="ts">
// 下雪特效（v3.2.17）：盖在消息区上方、不挡鼠标，几秒后自动停。规则与粒子计算在 chatEffects.ts。
import { nextTick, onBeforeUnmount, ref } from "vue";
import { createFlake, flakeCount, SNOW_DURATION_MS, SNOW_FADE_MS, snowOpacity, stepFlake, type Flake, type SnowLevel } from "../chatEffects";

const canvas = ref<HTMLCanvasElement | null>(null);
const running = ref(false);

let level: SnowLevel = 0;
let flakes: Flake[] = [];
let started = 0;
let duration = 0;
let last = 0;
let frame = 0;
let width = 0;
let height = 0;

const fit = (element: HTMLCanvasElement) => {
  const ratio = window.devicePixelRatio || 1;
  width = element.clientWidth;
  height = element.clientHeight;
  const [w, h] = [Math.round(width * ratio), Math.round(height * ratio)];
  if (element.width !== w || element.height !== h) {
    element.width = w;
    element.height = h;
  }
  return ratio;
};

const draw = (time: number) => {
  const element = canvas.value;
  const context = element?.getContext("2d");
  const elapsed = time - started;
  if (!element || !context || elapsed >= duration) {
    stop();
    return;
  }
  const ratio = fit(element);
  const seconds = Math.min(0.1, (time - last) / 1000);
  last = time;
  const count = flakeCount(level, width, height);
  while (flakes.length < count) flakes.push(createFlake(level, width, (Math.random() - 1) * height));
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  context.clearRect(0, 0, width, height);
  context.fillStyle = getComputedStyle(element).color;
  const opacity = snowOpacity(elapsed, duration);
  for (const flake of flakes) {
    stepFlake(flake, seconds, width, height);
    context.globalAlpha = flake.alpha * opacity;
    context.beginPath();
    context.arc(flake.x + Math.sin(flake.phase) * flake.sway, flake.y, flake.radius, 0, Math.PI * 2);
    context.fill();
  }
  frame = requestAnimationFrame(draw);
};

const stop = () => {
  cancelAnimationFrame(frame);
  running.value = false;
  flakes = [];
  level = 0;
};

/** 下一阵雪；还在下时按更大的一档续上。系统要求减少动态效果时不播放。 */
const play = async (next: SnowLevel) => {
  if (!next || window.matchMedia?.("(prefers-reduced-motion: reduce)").matches) return;
  const now = performance.now();
  if (running.value) {
    level = Math.max(level, next) as SnowLevel;
    // 已经淡入完成：只延后结束时间，不重新淡入。
    started = Math.min(started, now - SNOW_FADE_MS);
    duration = now - started + SNOW_DURATION_MS[level];
    return;
  }
  level = next;
  running.value = true;
  await nextTick();
  started = last = performance.now();
  duration = SNOW_DURATION_MS[level];
  frame = requestAnimationFrame(draw);
};

defineExpose({ play, stop, running });
onBeforeUnmount(stop);
</script>

<style scoped>
.chat-snow {
  position: absolute;
  inset: 0;
  z-index: 3;
  width: 100%;
  height: 100%;
  color: var(--snow);
  pointer-events: none;
}
</style>
