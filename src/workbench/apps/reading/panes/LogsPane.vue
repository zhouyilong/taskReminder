<template>
  <div class="rd-pane">
    <div class="rd-section-head">
      <select v-model="bookFilter" class="input rd-filter" aria-label="按书筛选">
        <option value="">全部书</option>
        <option value="free">自由阅读</option>
        <option v-for="title in titles" :key="title" :value="title">{{ title }}</option>
      </select>
      <span class="rd-faint">{{ logs.length }} 条 · {{ formatMinutes(totalMinutes) }}</span>
      <span class="rd-spacer"></span>
      <button type="button" class="button rd-sm" :disabled="readonly" @click="openLog()">记录阅读</button>
    </div>
    <div v-for="group in groups" :key="group.date" class="rd-log-group">
      <div class="rd-log-date">
        <strong>{{ dayLabel(group.date) }}</strong>
        <span class="rd-faint">{{ group.minutes }} 分钟</span>
      </div>
      <ul class="rd-log-list">
        <li v-for="log in group.logs" :key="log.id" class="rd-log" @dblclick="edit(log)">
          <div class="rd-log-main">
            <strong>{{ log.bookTitle ? `《${log.bookTitle}》` : "自由阅读" }}</strong>
            <span>{{ log.minutes }} 分钟</span>
            <span v-if="log.pageTo" class="rd-faint">读到第 {{ log.pageTo }} 页</span>
            <span v-if="log.together" class="chip rd-chip-together">亲子共读</span>
          </div>
          <p v-if="log.note" class="rd-log-note">{{ log.note }}</p>
          <div class="rd-log-foot">
            <span class="rd-faint">{{ log.recordedByName }} 记录</span>
            <span class="rd-spacer"></span>
            <button v-if="canEdit(log)" type="button" class="button ghost rd-sm" @click="edit(log)">修改</button>
          </div>
        </li>
      </ul>
    </div>
    <div v-if="!logs.length" class="rd-empty">
      <p>还没有阅读记录</p>
      <p class="rd-faint">每次读完点“记录阅读”，或用“计时”边读边计时。</p>
    </div>
    <p v-else-if="snapshot?.logsSince" class="rd-faint rd-mt">这里显示 {{ shortDate(snapshot.logsSince) }} 以来的记录，更早的年份可在“统计”里查看。</p>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { addDays, formatMinutes, shortDate } from "../logic";
import { isOwner, myId, readonly, snapshot, today } from "../store";
import type { ReadingLog } from "../types";
import { derived, openLog } from "../view";

const bookFilter = ref("");
const titles = computed(() => [...new Set(derived.logs.value.map(log => log.bookTitle).filter(Boolean))]);
const logs = computed(() =>
  derived.logs.value.filter(log =>
    !bookFilter.value ? true : bookFilter.value === "free" ? !log.bookTitle : log.bookTitle === bookFilter.value
  )
);
const totalMinutes = computed(() => logs.value.reduce((sum, log) => sum + log.minutes, 0));
const groups = computed(() => {
  const map = new Map<string, ReadingLog[]>();
  for (const log of logs.value) map.set(log.readOn, [...(map.get(log.readOn) ?? []), log]);
  return [...map.entries()].map(([date, items]) => ({ date, logs: items, minutes: items.reduce((s, l) => s + l.minutes, 0) }));
});

const dayLabel = (date: string) => {
  const t = today();
  if (date === t) return "今天";
  if (date === addDays(t, -1)) return "昨天";
  return shortDate(date);
};

const canEdit = (log: ReadingLog) => !readonly.value && (log.recordedBy === myId.value || isOwner.value);
const edit = (log: ReadingLog) => {
  if (canEdit(log)) openLog({ log });
};
</script>
