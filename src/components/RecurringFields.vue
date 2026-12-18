<template>
  <template v-if="draft.mode === 'INTERVAL_RANGE'">
    <span class="form-grid-label">间隔</span>
    <div class="form-grid-control">
      <span class="field-unit">每</span>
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
    </div>
    <span class="form-grid-label">时段</span>
    <div class="form-grid-control">
      <DateTimeInput type="time" v-model="draft.startTime" label="开始时间" style="width: 120px" />
      <span class="field-unit">至</span>
      <DateTimeInput type="time" v-model="draft.endTime" label="结束时间" style="width: 120px" />
    </div>
  </template>

  <template v-else-if="draft.mode === 'CRON'">
    <span class="form-grid-label">表达式</span>
    <div class="form-grid-control">
      <input class="input" v-model="draft.cronExpression" placeholder="0 9 * * 1-5" aria-label="Cron 表达式" style="flex: 1" />
      <span class="field-hint is-block">依次为 分 时 日 月 周，例如 0 9 * * 1-5 是周一至周五 9 点</span>
    </div>
  </template>

  <template v-if="draft.mode === 'EVERY_N_WEEKS'">
    <span class="form-grid-label">间隔</span>
    <div class="form-grid-control">
      <span class="field-unit">每</span>
      <input
        class="input"
        type="number"
        :min="MIN_REPEAT_INTERVAL"
        :max="MAX_WEEK_INTERVAL"
        v-model.number="draft.weekInterval"
        aria-label="间隔周数"
        style="width: 70px"
      />
      <span class="field-unit">周，从</span>
      <select class="select" v-model="draft.weekAnchor" aria-label="起始周" style="width: 130px">
        <option v-for="week in weekAnchors" :key="week.value" :value="week.value">{{ week.label }}</option>
      </select>
      <span class="field-unit">开始</span>
    </div>
  </template>
  <template v-if="draft.mode === 'WEEKLY' || draft.mode === 'EVERY_N_WEEKS'">
    <span class="form-grid-label">周几</span>
    <div class="form-grid-control"><WeekdayPicker v-model="draft.scheduleWeekdays" /></div>
  </template>

  <template v-if="draft.mode === 'EVERY_N_MONTHS'">
    <span class="form-grid-label">间隔</span>
    <div class="form-grid-control">
      <span class="field-unit">每</span>
      <select class="select" v-model.number="draft.monthInterval" aria-label="间隔月数" style="width: 140px">
        <option v-for="months in monthIntervals" :key="months.value" :value="months.value">{{ months.label }}</option>
      </select>
      <span class="field-unit">，从</span>
      <select class="select" v-model="draft.monthAnchor" aria-label="起始月" style="width: 120px">
        <option v-for="month in monthAnchors" :key="month.value" :value="month.value">{{ month.label }}</option>
      </select>
      <span class="field-unit">开始</span>
    </div>
  </template>
  <template v-if="draft.mode === 'MONTHLY' || draft.mode === 'EVERY_N_MONTHS'">
    <span class="form-grid-label">日期</span>
    <div class="form-grid-control">
      <input class="input" type="number" min="1" max="31" v-model.number="draft.scheduleDay" aria-label="每月几号" style="width: 80px" />
      <span class="field-unit">号</span>
    </div>
  </template>

  <template v-if="draft.mode === 'YEARLY'">
    <span class="form-grid-label">日期</span>
    <div class="form-grid-control">
      <select class="select" v-model.number="draft.scheduleMonth" aria-label="月份" style="width: 84px">
        <option v-for="month in 12" :key="month" :value="month">{{ month }} 月</option>
      </select>
      <select class="select" v-model.number="draft.scheduleDay" aria-label="日期" style="width: 84px">
        <option v-for="day in maxSolarDay(draft.scheduleMonth)" :key="day" :value="day">{{ day }} 日</option>
      </select>
      <span v-if="draft.scheduleMonth === 2 && draft.scheduleDay === 29" class="field-hint">平年在 2 月 28 日提醒</span>
    </div>
  </template>
  <template v-if="draft.mode === 'LUNAR_YEARLY'">
    <span class="form-grid-label">农历</span>
    <div class="form-grid-control">
      <select class="select" v-model.number="draft.scheduleMonth" aria-label="农历月份" style="width: 84px">
        <option v-for="month in LUNAR_MONTH_OPTIONS" :key="month.value" :value="month.value">{{ month.label }}</option>
      </select>
      <select class="select" v-model.number="draft.scheduleDay" aria-label="农历日期" style="width: 84px">
        <option v-for="day in LUNAR_DAY_OPTIONS" :key="day.value" :value="day.value">{{ day.label }}</option>
      </select>
      <label class="form-grid-check"><input type="checkbox" v-model="draft.lunarLeap" /> 闰月</label>
      <label v-if="!draft.lunarLeap" class="form-grid-check"><input type="checkbox" v-model="draft.lunarIncludeLeap" /> 闰月也提醒</label>
      <span class="field-hint is-block">{{ lunarHint }}</span>
    </div>
  </template>

  <template v-if="usesScheduleTime">
    <span class="form-grid-label">时间</span>
    <div class="form-grid-control">
      <DateTimeInput type="time" v-model="draft.scheduleTime" label="循环提醒时间" style="width: 120px" />
      <span v-if="timeHint" class="field-hint is-block">{{ timeHint }}</span>
      <span v-if="timeHint && workdayWarning" class="field-hint is-warning is-block">{{ workdayWarning }}</span>
    </div>
  </template>

  <template v-if="draft.mode === 'YEARLY' || draft.mode === 'LUNAR_YEARLY'">
    <span class="form-grid-label">起始年份</span>
    <div class="form-grid-control">
      <input class="input" type="number" min="1" max="9999" v-model.number="draft.sinceYear" placeholder="可选" aria-label="起始年份" style="width: 84px" />
      <span class="field-hint">填写后显示第几周年</span>
    </div>
  </template>
  <template v-if="advanceChoices.length">
    <span class="form-grid-label">提前提醒</span>
    <div class="form-grid-control">
      <select class="select" v-model.number="draft.advanceDays" aria-label="提前提醒" style="width: 120px">
        <option :value="0">不提前</option>
        <option v-for="days in advanceChoices" :key="days" :value="days">提前 {{ days }} 天</option>
      </select>
      <label v-if="draft.advanceDays > 0" class="form-grid-check" :title="ADVANCE_WORKDAY_HINT">
        <input type="checkbox" v-model="draft.advanceWorkday" /> 避开非工作日
      </label>
      <span v-if="draft.advanceDays > 0 && draft.advanceWorkday" class="field-hint is-block">{{ ADVANCE_WORKDAY_HINT }}</span>
    </div>
  </template>
</template>

<script setup lang="ts">
// 循环提醒各模式的规则字段：放在 .form-grid 中，每行一个标签加一组控件；直接修改传入的草稿对象。
import { computed, watch } from "vue";
import WeekdayPicker from "./WeekdayPicker.vue";
import DateTimeInput from "./DateTimeInput.vue";
import { LUNAR_DAY_OPTIONS, LUNAR_MONTH_OPTIONS } from "../lunar";
import {
  MAX_MONTH_INTERVAL,
  MAX_WEEK_INTERVAL,
  MIN_REPEAT_INTERVAL,
  ADVANCE_WORKDAY_HINT,
  advanceDayChoices,
  formatMonthEndWorkdayHint,
  formatWorkdayHint,
  maxSolarDay,
  monthAnchorOptions,
  weekAnchorOptions,
  workdayDraftWarning,
  type RecurringDraft
} from "../recurring";
import { useAppData } from "../composables/useAppData";

// repeatOptionsSupported：云端服务端是否支持附加参数（v3.2.0）；不支持时不显示提前提醒。
const props = defineProps<{ draft: RecurringDraft; repeatOptionsSupported: boolean }>();

const { holidayYears } = useAppData();
const usesScheduleTime = computed(() => props.draft.mode !== "INTERVAL_RANGE" && props.draft.mode !== "CRON");
const workdayWarning = computed(() => workdayDraftWarning(holidayYears.value));
// 依赖节假日数据的两种模式：说明怎么算，数据不够时另给提示。
const timeHint = computed(() => {
  if (props.draft.mode === "WORKDAY") return formatWorkdayHint(holidayYears.value);
  if (props.draft.mode === "MONTHLY_LAST_WORKDAY") return formatMonthEndWorkdayHint(holidayYears.value);
  return "";
});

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
</script>
