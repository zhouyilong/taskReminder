<template>
  <svg class="drv-ico" viewBox="0 0 24 24" :width="size" :height="size" aria-hidden="true"><path :d="d" /></svg>
</template>

<script setup lang="ts">
withDefaults(defineProps<{ d: string; size?: number }>(), { size: 16 });
</script>
