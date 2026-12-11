<template>
  <label class="field-label">到点动作</label>
  <label class="recurring-check" :class="{ 'is-disabled': !available }" :title="available ? TODO_ON_TRIGGER_HINT : unavailableHint">
    <input type="checkbox" v-model="draft.todoOnTrigger" :disabled="!available" /> 生成便签待办
  </label>
  <span v-if="!available" class="field-hint">{{ unavailableHint }}</span>
  <span v-else-if="draft.todoOnTrigger" class="field-hint">{{ TODO_ON_TRIGGER_HINT }}</span>
</template>

<script setup lang="ts">
// 循环提醒“到点生成便签待办”（v3.2.8），新建表单与编辑弹窗共用；直接修改传入的草稿对象。
import { computed } from "vue";
import { TODO_ON_TRIGGER_HINT, supportsTodoOnTrigger, type RecurringDraft } from "../recurring";

// repeatOptionsSupported：云端服务端是否支持附加参数（v3.2.0）。
const props = withDefaults(defineProps<{ draft: RecurringDraft; repeatOptionsSupported?: boolean }>(), {
  repeatOptionsSupported: true
});

const available = computed(() => props.repeatOptionsSupported && supportsTodoOnTrigger(props.draft.mode));
const unavailableHint = computed(() =>
  props.repeatOptionsSupported ? "区间间隔模式一天提醒多次，不支持生成待办" : "当前云端服务版本过低，不支持生成待办"
);
</script>

<style scoped>
/* 与 RecurringFields 的复选框同一字号。 */
.recurring-check {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  color: var(--text-muted);
  font-size: var(--font-meta);
  font-weight: 600;
  line-height: 1.2;
  white-space: nowrap;
  cursor: pointer;
}

.recurring-check.is-disabled {
  cursor: not-allowed;
  opacity: 0.6;
}

.recurring-check input {
  width: 14px;
  height: 14px;
  margin: 0;
}
</style>
