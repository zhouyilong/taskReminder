<template>
  <template v-if="restAvailable">
    <span class="form-grid-label">休息时段</span>
    <div class="form-grid-control">
      <span v-for="(period, index) in draft.restPeriods" :key="index" class="rest-period">
        <DateTimeInput type="time" v-model="period.start" :label="`休息时段 ${index + 1} 开始`" style="width: 120px" />
        <span class="field-unit">至</span>
        <DateTimeInput type="time" v-model="period.end" :label="`休息时段 ${index + 1} 结束`" style="width: 120px" />
        <button
          type="button"
          class="rest-remove"
          title="移除这个时段"
          :aria-label="`移除休息时段 ${index + 1}`"
          @click="draft.restPeriods.splice(index, 1)"
        >
          <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M7 7l10 10M17 7L7 17" /></svg>
        </button>
      </span>
      <button
        v-if="draft.restPeriods.length < MAX_REST_PERIODS"
        type="button"
        class="button secondary"
        @click="draft.restPeriods.push(nextRestPeriod(draft.restPeriods))"
      >
        添加时段
      </button>
      <span class="field-hint" :class="{ 'is-block': draft.restPeriods.length }">
        {{ draft.restPeriods.length ? REST_PERIODS_HINT : "这段时间内不提醒，例如午休" }}
      </span>
    </div>
  </template>
  <template v-if="workdayOnlyAvailable">
    <span class="form-grid-label">生效日</span>
    <div class="form-grid-control">
      <label class="form-grid-check" :title="WORKDAY_ONLY_HINT">
        <input type="checkbox" v-model="draft.workdayOnly" /> 仅法定工作日生效
      </label>
      <span v-if="draft.workdayOnly" class="field-hint is-block">{{ workdayOnlyHint }}</span>
      <span v-if="draft.workdayOnly && workdayWarning" class="field-hint is-warning is-block">{{ workdayWarning }}</span>
    </div>
  </template>
  <span class="form-grid-label">结束条件</span>
  <div class="form-grid-control">
    <input
      class="input"
      type="date"
      v-model="draft.endsOn"
      aria-label="结束日期"
      title="到这一天（含当天）为止，留空不限"
      style="width: 150px"
    />
    <button v-if="draft.endsOn" class="button secondary" type="button" @click="draft.endsOn = ''">不限日期</button>
    <span class="field-unit">{{ editing ? "还剩" : "共" }}</span>
    <input
      class="input"
      type="number"
      min="0"
      :max="MAX_REPEAT_COUNT"
      step="1"
      v-model.number="draft.count"
      placeholder="不限"
      aria-label="提醒次数"
      title="提醒这么多次后自动结束，留空不限"
      style="width: 80px"
    />
    <span class="field-unit">次</span>
    <span v-if="endHint" class="field-hint is-block">{{ endHint }}</span>
  </div>
  <template v-if="todoAvailable">
    <span class="form-grid-label">到点动作</span>
    <div class="form-grid-control">
      <label class="form-grid-check" :title="TODO_ON_TRIGGER_HINT">
        <input type="checkbox" v-model="draft.todoOnTrigger" /> 生成便签待办
      </label>
      <span v-if="draft.todoOnTrigger" class="field-hint is-block">{{ TODO_ON_TRIGGER_HINT }}</span>
    </div>
  </template>
</template>

<script setup lang="ts">
// 循环提醒弹窗“更多选项”里的低频项：休息时段、仅法定工作日、结束条件、生成便签待办。
// 放在 .form-grid 中，直接修改传入的草稿；当前模式不适用的项不显示（与 recurringMoreOptions 一致）。
import { computed } from "vue";
import DateTimeInput from "./DateTimeInput.vue";
import {
  MAX_REPEAT_COUNT,
  MAX_REST_PERIODS,
  REST_PERIODS_HINT,
  TODO_ON_TRIGGER_HINT,
  WORKDAY_ONLY_HINT,
  nextRestPeriod,
  supportsTodoOnTrigger,
  supportsWorkdayOnly,
  workdayDraftWarning,
  type RecurringDraft
} from "../recurring";
import { useAppData } from "../composables/useAppData";

// repeatOptionsSupported：云端服务端是否支持附加参数（v3.2.0），除结束条件外都依赖它。
const props = defineProps<{ draft: RecurringDraft; repeatOptionsSupported: boolean; editing: boolean }>();

const { holidayYears } = useAppData();

const restAvailable = computed(() => props.repeatOptionsSupported && props.draft.mode === "INTERVAL_RANGE");
const workdayOnlyAvailable = computed(() => props.repeatOptionsSupported && supportsWorkdayOnly(props.draft.mode));
const todoAvailable = computed(() => props.repeatOptionsSupported && supportsTodoOnTrigger(props.draft.mode));

const workdayWarning = computed(() => workdayDraftWarning(holidayYears.value));
const workdayOnlyHint = computed(() =>
  props.draft.mode === "DAILY" ? `${WORKDAY_ONLY_HINT}（效果与“法定工作日”模式相同）` : WORKDAY_ONLY_HINT
);

const endHint = computed(() => {
  if (props.editing && props.draft.count === 0) return "次数已用完，改为大于 0 后自动恢复";
  return props.draft.endsOn && typeof props.draft.count === "number" ? "先到的条件生效" : "";
});
</script>

<style scoped>
.rest-period {
  display: flex;
  flex-basis: 100%;
  align-items: center;
  gap: 8px;
}

.rest-remove {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-faint);
  cursor: pointer;
}

.rest-remove:hover {
  background: var(--danger-soft);
  color: var(--danger-text);
}

.rest-remove svg {
  width: 13px;
  height: 13px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
}
</style>
