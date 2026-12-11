<template>
  <span class="wb-icon" :style="style" aria-hidden="true">
    <svg viewBox="0 0 24 24" :width="glyph" :height="glyph"><path :d="path" /></svg>
  </span>
</template>

<script setup lang="ts">
// 工作台子应用图标（v3.2.8），与桌面端 AppIcon 同一套图标与色板。
import { computed } from "vue";
import { iconColor, iconPath } from "../utils/workbenchIcons";

const props = withDefaults(defineProps<{ icon: string; color: string; size?: number }>(), { size: 32 });
const path = computed(() => iconPath(props.icon));
const glyph = computed(() => Math.round(props.size * 0.5));
const style = computed(() => ({
  width: `${props.size}px`,
  height: `${props.size}px`,
  borderRadius: `${Math.round(props.size * 0.28)}px`,
  background: `var(--app-${iconColor(props.color)}-bg)`
}));
</script>

<style scoped>
.wb-icon {
  display: inline-flex;
  flex: none;
  align-items: center;
  justify-content: center;
  color: var(--app-icon-fg);
}

.wb-icon svg {
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}
</style>
