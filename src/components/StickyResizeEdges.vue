<template>
  <div
    v-for="[name, direction] in EDGES"
    :key="name"
    class="resize-edge"
    :class="`resize-${name}`"
    @mousedown.stop.prevent="startResize(direction)"
  ></div>
</template>

<script setup lang="ts">
// 无边框便签窗口四周看不见的缩放边。
import { getCurrentWindow } from "@tauri-apps/api/window";

// @tauri-apps/api 未导出该类型，这里按 startResizeDragging 的参数定义同名联合类型。
type ResizeDirection = "East" | "North" | "NorthEast" | "NorthWest" | "South" | "SouthEast" | "SouthWest" | "West";

const EDGES: Array<[string, ResizeDirection]> = [
  ["top", "North"],
  ["right", "East"],
  ["bottom", "South"],
  ["left", "West"],
  ["top-left", "NorthWest"],
  ["top-right", "NorthEast"],
  ["bottom-left", "SouthWest"],
  ["bottom-right", "SouthEast"]
];

const startResize = async (direction: ResizeDirection) => {
  try {
    await getCurrentWindow().startResizeDragging(direction);
  } catch (error) {
    console.error("[sticky] 调整大小失败", error);
  }
};
</script>
