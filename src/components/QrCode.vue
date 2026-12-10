<template>
  <svg
    class="qr-code"
    :viewBox="`0 0 ${svg.size} ${svg.size}`"
    shape-rendering="crispEdges"
    role="img"
    :aria-label="label"
  >
    <rect :width="svg.size" :height="svg.size" class="qr-code-bg" />
    <path :d="svg.path" class="qr-code-fg" />
  </svg>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { qrSvg } from "../qrLogin";

const props = withDefaults(defineProps<{ value: string; label?: string }>(), { label: "二维码" });
const svg = computed(() => qrSvg(props.value));
</script>

<style scoped>
.qr-code {
  display: block;
  width: 100%;
  height: 100%;
}

.qr-code-bg {
  fill: var(--qr-bg);
}

.qr-code-fg {
  fill: var(--qr-fg);
}
</style>
