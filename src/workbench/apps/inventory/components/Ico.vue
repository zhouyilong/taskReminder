<template>
  <svg class="inv-ico" :style="{ width: `${size}px`, height: `${size}px` }" viewBox="0 0 24 24" aria-hidden="true">
    <path :d="d" />
  </svg>
</template>

<script setup lang="ts">
withDefaults(defineProps<{ d: string; size?: number }>(), { size: 16 });
</script>
