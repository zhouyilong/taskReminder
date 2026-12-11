<template>
  <span class="wb-app-icon" :style="style" aria-hidden="true">
    <svg viewBox="0 0 24 24" :width="glyph" :height="glyph">
      <path :d="path" />
    </svg>
  </span>
</template>

<script setup lang="ts">
// 工作台子应用图标（v3.2.8）：圆角方块 + 应用色板底色 + 内置线性图标。
import { computed } from "vue";
import { iconColor, iconPath } from "../../workbench/icons";

const props = withDefaults(defineProps<{ icon: string; color: string; size?: number }>(), { size: 44 });

const path = computed(() => iconPath(props.icon));
const glyph = computed(() => Math.round(props.size * 0.5));
const style = computed(() => ({
  width: `${props.size}px`,
  height: `${props.size}px`,
  borderRadius: `${Math.round(props.size * 0.28)}px`,
  background: `var(--app-${iconColor(props.color)}-bg)`,
}));
</script>

<style scoped>
.wb-app-icon {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  color: var(--app-icon-fg);
}

.wb-app-icon svg {
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
