<template>
  <template v-if="draft.mode === 'INTERVAL_RANGE'">
    <label class="field-label">每隔</label>
    <input
      class="input"
      type="number"
      v-model.number="draft.intervalMinutes"
      min="1"
      placeholder="分钟数"
      aria-label="间隔分钟数"
      style="width: 80px"
    />
    <span class="field-unit">分钟</span>
    <label class="field-label">开始</label>
    <DateTimeInput type="time" v-model="draft.startTime" label="开始时间" style="width: 120px" />
    <label class="field-label">结束</label>
    <DateTimeInput type="time" v-model="draft.endTime" label="结束时间" style="width: 120px" />
    <!-- 休息时段（v3.2.19）：期间不提醒，可加多段。 -->
    <div v-if="repeatOptionsSupported" class="rest-periods">
      <label class="field-label">以下时段不提醒</label>
      <span v-for="(period, index) in draft.restPeriods" :key="index" class="rest-period">
        <DateTimeInput type="time" v-model="period.start" :label="`休息时段 ${index + 1} 开始`" style="width: 120px" />
        <span class="field-hint">至</span>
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
        class="button secondary rest-add"
        @click="draft.restPeriods.push(nextRestPeriod(draft.restPeriods))"
      >
        添加时段
      </button>
      <span class="field-hint">{{ draft.restPeriods.length ? REST_PERIODS_HINT : "例如午休 12:00 至 14:00，可以加多段" }}</span>
    </div>
  </template>
  <template v-else-if="draft.mode === 'DAILY'">
    <label class="field-label">每天</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
  </template>
  <template v-else-if="draft.mode === 'WEEKLY'">
    <label class="field-label">周几</label>
    <WeekdayPicker v-model="draft.scheduleWeekdays" />
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
  </template>
  <template v-else-if="draft.mode === 'WORKDAY'">
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
    <span class="field-hint">{{ workdayHint }}</span>
    <span v-if="workdayWarning" class="field-hint is-warning">{{ workdayWarning }}</span>
  </template>
  <template v-else-if="draft.mode === 'MONTHLY_LAST_DAY' || draft.mode === 'MONTHLY_LAST_WORKDAY'">
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
    <span v-if="draft.mode === 'MONTHLY_LAST_WORKDAY'" class="field-hint">{{ monthEndHint }}</span>
    <span v-if="draft.mode === 'MONTHLY_LAST_WORKDAY' && workdayWarning" class="field-hint is-warning">{{ workdayWarning }}</span>
  </template>
  <template v-else-if="draft.mode === 'MONTHLY'">
    <label class="field-label">每月几号</label>
    <input class="input" type="number" min="1" max="31" v-model.number="draft.scheduleDay" style="width: 120px" />
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
  </template>
  <template v-else-if="draft.mode === 'YEARLY'">
    <label class="field-label">每年</label>
    <select class="select" v-model.number="draft.scheduleMonth" aria-label="月份" style="width: 84px">
      <option v-for="month in 12" :key="month" :value="month">{{ month }} 月</option>
    </select>
    <select class="select" v-model.number="draft.scheduleDay" aria-label="日期" style="width: 84px">
      <option v-for="day in maxSolarDay(draft.scheduleMonth)" :key="day" :value="day">{{ day }} 日</option>
    </select>
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
    <label class="field-label">起始年份</label>
    <input class="input" type="number" min="1" max="9999" v-model.number="draft.sinceYear" placeholder="可选" aria-label="起始年份" style="width: 90px" />
    <span v-if="draft.scheduleMonth === 2 && draft.scheduleDay === 29" class="field-hint">平年在 2 月 28 日提醒</span>
  </template>
  <template v-else-if="draft.mode === 'LUNAR_YEARLY'">
    <label class="field-label">农历</label>
    <select class="select" v-model.number="draft.scheduleMonth" aria-label="农历月份" style="width: 84px">
      <option v-for="month in LUNAR_MONTH_OPTIONS" :key="month.value" :value="month.value">{{ month.label }}</option>
    </select>
    <select class="select" v-model.number="draft.scheduleDay" aria-label="农历日期" style="width: 84px">
      <option v-for="day in LUNAR_DAY_OPTIONS" :key="day.value" :value="day.value">{{ day.label }}</option>
    </select>
    <label class="recurring-check"><input type="checkbox" v-model="draft.lunarLeap" /> 闰月</label>
    <label v-if="!draft.lunarLeap" class="recurring-check"><input type="checkbox" v-model="draft.lunarIncludeLeap" /> 闰月也提醒</label>
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
    <label class="field-label">起始年份</label>
    <input class="input" type="number" min="1" max="9999" v-model.number="draft.sinceYear" placeholder="可选" aria-label="起始年份" style="width: 90px" />
    <span class="field-hint">{{ lunarHint }}</span>
  </template>
  <template v-else-if="draft.mode === 'EVERY_N_WEEKS'">
    <label class="field-label">每</label>
    <input
      class="input"
      type="number"
      :min="MIN_REPEAT_INTERVAL"
      :max="MAX_WEEK_INTERVAL"
      v-model.number="draft.weekInterval"
      aria-label="间隔周数"
      style="width: 70px"
    />
    <span class="field-unit">周</span>
    <WeekdayPicker v-model="draft.scheduleWeekdays" />
    <label class="field-label">从</label>
    <select class="select" v-model="draft.weekAnchor" aria-label="起始周" style="width: 130px">
      <option v-for="week in weekAnchors" :key="week.value" :value="week.value">{{ week.label }}</option>
    </select>
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
  </template>
  <template v-else-if="draft.mode === 'EVERY_N_MONTHS'">
    <label class="field-label">每</label>
    <select class="select" v-model.number="draft.monthInterval" aria-label="间隔月数" style="width: 140px">
      <option v-for="months in monthIntervals" :key="months.value" :value="months.value">{{ months.label }}</option>
    </select>
    <label class="field-label">几号</label>
    <input class="input" type="number" min="1" max="31" v-model.number="draft.scheduleDay" style="width: 80px" />
    <label class="field-label">从</label>
    <select class="select" v-model="draft.monthAnchor" aria-label="起始月" style="width: 120px">
      <option v-for="month in monthAnchors" :key="month.value" :value="month.value">{{ month.label }}</option>
    </select>
    <label class="field-label">时间</label>
    <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 140px" />
  </template>
  <template v-else>
    <label class="field-label">Cron</label>
    <input class="input" v-model="draft.cronExpression" placeholder="分 时 日 月 周，如 0 9 * * 1-5（周一至周五 9 点）" style="flex: 1" />
  </template>
  <template v-if="advanceChoices.length">
    <label class="field-label">提前</label>
    <select class="select" v-model.number="draft.advanceDays" aria-label="提前提醒" style="width: 110px">
      <option :value="0">不提前</option>
      <option v-for="days in advanceChoices" :key="days" :value="days">提前 {{ days }} 天</option>
    </select>
  </template>
  <template v-if="workdayOnlyAvailable">
    <label class="recurring-check" :title="WORKDAY_ONLY_HINT">
      <input type="checkbox" v-model="draft.workdayOnly" /> 仅法定工作日生效
    </label>
    <span v-if="draft.workdayOnly" class="field-hint">{{ workdayOnlyHint }}</span>
    <span v-if="draft.workdayOnly && workdayWarning" class="field-hint is-warning">{{ workdayWarning }}</span>
  </template>
  <span v-if="previewText" class="field-hint recurring-preview">接下来：{{ previewText }}</span>
  <span v-else-if="previewError" class="field-hint is-warning recurring-preview">{{ previewError }}</span>
</template>

<script setup lang="ts">
// 循环提醒各模式的规则字段，新建表单与编辑弹窗共用；直接修改传入的草稿对象。
import { computed, onBeforeUnmount, ref, watch } from "vue";
import WeekdayPicker from "./WeekdayPicker.vue";
import DateTimeInput from "./DateTimeInput.vue";
import { api } from "../api";
import { errorMessage } from "../format";
import { LUNAR_DAY_OPTIONS, LUNAR_MONTH_OPTIONS } from "../lunar";
import {
  MAX_MONTH_INTERVAL,
  MAX_REST_PERIODS,
  MAX_WEEK_INTERVAL,
  REST_PERIODS_HINT,
  MIN_REPEAT_INTERVAL,
  advanceDayChoices,
  draftHasRest,
  draftWorkdayOnly,
  nextRestPeriod,
  buildRecurringPayload,
  formatMonthEndWorkdayHint,
  formatTriggerPreview,
  formatWorkdayHint,
  maxSolarDay,
  monthAnchorOptions,
  usesRepeatOptions,
  supportsWorkdayOnly,
  validateRecurringDraft,
  weekAnchorOptions,
  WORKDAY_ONLY_HINT,
  workdayDraftWarning,
  type RecurringDraft
} from "../recurring";
import { useAppData } from "../composables/useAppData";

// repeatOptionsSupported：云端服务端是否支持附加参数（v3.2.0）；不支持时不显示提前提醒。
const props = withDefaults(defineProps<{ draft: RecurringDraft; repeatOptionsSupported?: boolean }>(), {
  repeatOptionsSupported: true
});

const { holidayYears } = useAppData();
const workdayHint = computed(() => formatWorkdayHint(holidayYears.value));
const workdayWarning = computed(() => workdayDraftWarning(holidayYears.value));
const monthEndHint = computed(() => formatMonthEndWorkdayHint(holidayYears.value));

// 仅法定工作日（v3.2.3）：需要附加参数，云端服务端不支持时不显示。
const workdayOnlyAvailable = computed(
  () => props.repeatOptionsSupported && supportsWorkdayOnly(props.draft.mode)
);
const workdayOnlyHint = computed(() =>
  props.draft.mode === "DAILY" ? `${WORKDAY_ONLY_HINT}（效果与“法定工作日”模式相同）` : WORKDAY_ONLY_HINT
);

const lunarHint = computed(() =>
  props.draft.lunarLeap ? "当年没有这个闰月时在同名月份提醒" : "小月没有三十时在廿九提醒"
);
const weekAnchors = computed(() => weekAnchorOptions(props.draft.weekAnchor));
const advanceChoices = computed(() => (props.repeatOptionsSupported ? advanceDayChoices(props.draft) : []));
const monthAnchors = computed(() => monthAnchorOptions(props.draft.monthAnchor));
const monthIntervals = Array.from({ length: MAX_MONTH_INTERVAL - MIN_REPEAT_INTERVAL + 1 }, (_, index) => {
  const value = index + MIN_REPEAT_INTERVAL;
  const extra = value === 3 ? "（每季度）" : value === 6 ? "（每半年）" : "";
  return { value, label: `${value} 个月${extra}` };
});

// 公历每年：换月份后日期超出当月天数时取当月最后一天。
watch(
  () => props.draft.scheduleMonth,
  month => {
    if (props.draft.mode === "YEARLY" && props.draft.scheduleDay > maxSolarDay(month)) {
      props.draft.scheduleDay = maxSolarDay(month);
    }
  }
);

// 新重复规则：按草稿向后端预估接下来几次（农历等规则在前端不好心算）。
const previewText = ref("");
const previewError = ref("");
let previewTimer: ReturnType<typeof setTimeout> | null = null;
let previewSeq = 0;

const refreshPreview = async () => {
  const seq = ++previewSeq;
  previewText.value = "";
  previewError.value = "";
  if (
    !(usesRepeatOptions(props.draft.mode) || draftWorkdayOnly(props.draft) || draftHasRest(props.draft)) ||
    validateRecurringDraft(props.draft)
  ) {
    return;
  }
  try {
    const times = await api.previewRecurringRule(buildRecurringPayload(props.draft), 3);
    if (seq === previewSeq) previewText.value = formatTriggerPreview(times);
  } catch (error) {
    if (seq === previewSeq) previewError.value = errorMessage(error);
  }
};

watch(
  () => props.draft,
  () => {
    if (previewTimer) clearTimeout(previewTimer);
    previewTimer = setTimeout(() => {
      previewTimer = null;
      void refreshPreview();
    }, 250);
  },
  { deep: true, immediate: true }
);

onBeforeUnmount(() => {
  if (previewTimer) clearTimeout(previewTimer);
  previewSeq += 1;
});
</script>

<style scoped>
.recurring-preview {
  flex-basis: 100%;
}

.rest-periods {
  flex-basis: 100%;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 10px;
}

.rest-period {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.rest-remove {
  width: 24px;
  height: 24px;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: 0;
  border: none;
  border-radius: 6px;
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

/* 与 .field-label / .field-hint 同级的字号，避免复选框文字比周围控件大一号（v3.2.4）。 */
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

.recurring-check input {
  width: 14px;
  height: 14px;
  margin: 0;
}
</style>
