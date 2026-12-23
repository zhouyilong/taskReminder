<template>
  <label class="attention-setting">
    <input type="checkbox" :checked="isEnabled(appKey)" @change="setEnabled(appKey, ($event.target as HTMLInputElement).checked)" />
    <span>在“今天”页显示需要关注的内容</span>
  </label>
</template>

<script setup lang="ts">
// “需要关注”的开关（v3.2.26）：有数据来源的应用共用，关闭后不再请求数据，也没有角标。
import { useAttention } from "../../composables/useAttention";

defineProps<{ appKey: string }>();

const { isEnabled, setEnabled } = useAttention();
</script>

<style scoped>
.attention-setting {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  color: var(--text-base);
  font-size: var(--font-meta);
  cursor: pointer;
}
</style>
