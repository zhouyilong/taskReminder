<template>
  <div class="wba">
    <div class="wba-toolbar">
      <div class="segmented" role="radiogroup" aria-label="计算方式">
        <button type="button" role="radio" class="segmented-item" :class="{ active: mode === 'range' }" :aria-checked="mode === 'range'" @click="mode = 'range'">两个日期之间</button>
        <button type="button" role="radio" class="segmented-item" :class="{ active: mode === 'add' }" :aria-checked="mode === 'add'" @click="mode = 'add'">加减工作日</button>
      </div>
    </div>

    <template v-if="mode === 'range'">
      <div class="wba-card wba-range-form">
        <label class="wba-field">
          <span class="wba-label">开始日期 {{ weekdayName(from) }}</span>
          <input v-model="from" type="date" class="input" />
        </label>
        <label class="wba-field">
          <span class="wba-label">结束日期 {{ weekdayName(to) }}</span>
          <input v-model="to" type="date" class="input" />
        </label>
        <label class="wba-check"><input v-model="includeStart" type="checkbox" /> 包含开始那天</label>
      </div>
      <div v-if="summary" class="wba-grid-3">
        <div class="wba-card"><span class="wba-label">自然日</span><span class="wba-big">{{ summary.natural }} 天</span></div>
        <div class="wba-card"><span class="wba-label">工作日</span><span class="wba-big is-primary">{{ summary.workdays }} 天</span>
          <span v-if="summary.makeupWork" class="wba-status">含调休上班 {{ summary.makeupWork }} 天</span></div>
        <div class="wba-card"><span class="wba-label">休息日</span><span class="wba-big">{{ summary.rest }} 天</span>
          <span class="wba-status">周末 {{ summary.weekendRest }} 天、法定节假日 {{ summary.holidayRest }} 天</span></div>
      </div>
    </template>

    <template v-else>
      <div class="wba-card wba-range-form">
        <label class="wba-field">
          <span class="wba-label">从 {{ weekdayName(base) }}</span>
          <input v-model="base" type="date" class="input" />
        </label>
        <label class="wba-field">
          <span class="wba-label">加减工作日（负数为往前）</span>
          <input v-model.number="offset" type="number" class="input" min="-1000" max="1000" step="1" />
        </label>
      </div>
      <div v-if="target" class="wba-card">
        <span class="wba-label">{{ offset >= 0 ? `${offset} 个工作日后` : `${-offset} 个工作日前` }}（不算当天）</span>
        <span class="wba-big is-primary">{{ target }} {{ weekdayName(target) }}</span>
        <span class="wba-status">相隔 {{ Math.abs(diffDays(base, target)) }} 个自然日</span>
      </div>
    </template>

    <p class="wba-status" :class="{ 'is-error': error }">
      {{ error || `使用内置的法定节假日与调休数据（与“仅法定工作日”循环提醒同一份）${yearsHint}；没有数据的年份按周一至周五计算。` }}
    </p>
  </div>
</template>

<script setup lang="ts">
// 工作日计算（v3.2.8）。
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../../../api";
import { errorMessage } from "../../../format";
import { formatYearRange } from "../../../recurring";
import { appStorage, workdayFlags } from "../../sdk";
import {
  addDays,
  addWorkdays,
  diffDays,
  flagWindowFor,
  parseDay,
  summarizeRange,
  weekdayName,
  type RangeSummary,
} from "./logic";

const storage = appStorage("workday-calc");
const today = (() => {
  const now = new Date();
  return `${now.getFullYear()}-${String(now.getMonth() + 1).padStart(2, "0")}-${String(now.getDate()).padStart(2, "0")}`;
})();

const mode = ref<"range" | "add">(storage.get("mode", "range"));
const from = ref(today);
const to = ref(addDays(today, 29));
const includeStart = ref(true);
const base = ref(today);
const offset = ref(10);
const summary = ref<RangeSummary | null>(null);
const target = ref<string | null>(null);
const error = ref("");
const years = ref<number[]>([]);
const yearsHint = computed(() => (years.value.length ? `，已有 ${formatYearRange(years.value)}` : ""));

watch(mode, value => storage.set("mode", value));

let seq = 0;
const recompute = async () => {
  const current = (seq += 1);
  error.value = "";
  try {
    if (mode.value === "range") {
      if (parseDay(from.value) === null || parseDay(to.value) === null) {
        summary.value = null;
        return;
      }
      const start = from.value < to.value ? from.value : to.value;
      const span = Math.abs(diffDays(from.value, to.value)) + 1;
      if (span > 3650) throw new Error("区间最多 10 年");
      const flags = await workdayFlags(start, span);
      if (current === seq) summary.value = summarizeRange(from.value, to.value, flags, start, includeStart.value);
    } else {
      const n = Math.trunc(Number(offset.value) || 0);
      if (parseDay(base.value) === null || Math.abs(n) > 1000) {
        target.value = null;
        if (Math.abs(n) > 1000) throw new Error("最多加减 1000 个工作日");
        return;
      }
      const window = flagWindowFor(base.value, n);
      const flags = await workdayFlags(window.start, window.days);
      if (current === seq) target.value = addWorkdays(base.value, n, flags, window.start);
    }
  } catch (err) {
    if (current === seq) error.value = errorMessage(err);
  }
};

watch([mode, from, to, includeStart, base, offset], () => void recompute());

onMounted(async () => {
  void recompute();
  try {
    years.value = await api.getHolidayYears();
  } catch {
    years.value = [];
  }
});
</script>

<style scoped>
.wba-range-form {
  flex-direction: row;
  flex-wrap: wrap;
  align-items: flex-end;
  gap: 16px;
}

.wba-range-form .input {
  width: 190px;
}
</style>
