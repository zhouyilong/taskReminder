<template>
  <div class="rd-calendar">
    <div class="rd-calendar-head">
      <button type="button" class="button ghost rd-icon-btn" aria-label="上个月" @click="shift(-1)">‹</button>
      <span class="rd-calendar-title">{{ year }} 年 {{ month }} 月</span>
      <button type="button" class="button ghost rd-icon-btn" aria-label="下个月" :disabled="isCurrent" @click="shift(1)">›</button>
    </div>
    <div class="rd-calendar-grid" role="grid" :aria-label="`${year} 年 ${month} 月阅读月历`">
      <span v-for="name in WEEK" :key="name" class="rd-calendar-week">{{ name }}</span>
      <template v-for="(week, index) in weeks" :key="index">
        <button
          v-for="cell in week"
          :key="cell.date"
          type="button"
          class="rd-day"
          :class="[`lv-${cell.level}`, { 'is-out': !cell.inMonth, 'is-today': cell.date === todayDate, 'is-selected': cell.date === selected }]"
          :title="cell.minutes ? `${cell.date} · ${cell.minutes} 分钟` : cell.date"
          @click="selected = selected === cell.date ? '' : cell.date"
        >
          {{ cell.day }}
        </button>
      </template>
    </div>
    <div class="rd-calendar-legend">
      <span>少</span>
      <i v-for="lv in 5" :key="lv" class="rd-day-dot" :class="`lv-${lv - 1}`"></i>
      <span>多</span>
    </div>
    <ul v-if="selected" class="rd-day-logs">
      <li v-if="!dayLogs.length" class="rd-faint">{{ shortDate(selected) }}没有阅读记录</li>
      <li v-for="log in dayLogs" :key="log.id">
        <strong>{{ log.bookTitle ? `《${log.bookTitle}》` : "自由阅读" }}</strong>
        <span>{{ log.minutes }} 分钟</span>
        <span class="rd-faint">{{ log.recordedByName }} 记录</span>
      </li>
    </ul>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { monthGrid, shortDate } from "../logic";
import { today } from "../store";
import type { ReadingLog } from "../types";

const props = defineProps<{ logs: ReadingLog[] }>();
const WEEK = ["一", "二", "三", "四", "五", "六", "日"];
const todayDate = today();
const year = ref(Number(todayDate.slice(0, 4)));
const month = ref(Number(todayDate.slice(5, 7)));
const selected = ref("");
const isCurrent = computed(() => year.value === Number(todayDate.slice(0, 4)) && month.value === Number(todayDate.slice(5, 7)));
const weeks = computed(() => monthGrid(year.value, month.value, props.logs));
const dayLogs = computed(() => props.logs.filter(log => log.readOn === selected.value));

const shift = (delta: number) => {
  const next = new Date(year.value, month.value - 1 + delta, 1);
  year.value = next.getFullYear();
  month.value = next.getMonth() + 1;
  selected.value = "";
};
</script>
