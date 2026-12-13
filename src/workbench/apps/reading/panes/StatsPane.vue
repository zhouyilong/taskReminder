<template>
  <div class="rd-pane">
    <div class="rd-section-head">
      <h2>年度统计</h2>
      <span class="rd-spacer"></span>
      <select v-model.number="year" class="input rd-filter" aria-label="年份">
        <option v-for="item in years" :key="item" :value="item">{{ item }} 年</option>
      </select>
    </div>
    <p v-if="error" class="wba-status is-error">{{ error }}</p>
    <div class="stat-row rd-stats">
      <div class="stat-tile">
        <span class="stat-label">阅读天数</span>
        <span class="stat-value">{{ stats.days }}<small> 天</small></span>
      </div>
      <div class="stat-tile">
        <span class="stat-label">阅读时长</span>
        <span class="stat-value">{{ Math.round(stats.minutes / 6) / 10 }}<small> 小时</small></span>
      </div>
      <div class="stat-tile">
        <span class="stat-label">读完</span>
        <span class="stat-value">{{ stats.finished.length }}<small> 本</small></span>
      </div>
    </div>

    <section class="rd-section">
      <div class="rd-section-head"><h2>每月阅读分钟</h2></div>
      <div class="rd-bars" role="img" :aria-label="`${year} 年每月阅读分钟`">
        <div v-for="item in stats.months" :key="item.month" class="rd-bar-col" :title="`${item.month} 月：${item.minutes} 分钟，${item.days} 天`">
          <span class="rd-bar-value">{{ item.minutes || "" }}</span>
          <span class="rd-bar-fill" :style="{ height: `${barHeight(item.minutes)}%` }"></span>
          <span class="rd-bar-label">{{ item.month }}月</span>
        </div>
      </div>
    </section>

    <section class="rd-section">
      <div class="rd-section-head"><h2>读完的书墙</h2></div>
      <div v-if="stats.finished.length" class="rd-wall">
        <button v-for="book in stats.finished" :key="book.id" type="button" class="rd-wall-item" :disabled="readonly" @click="openBook(book)">
          <BookCover :book="book" />
          <span class="rd-faint">{{ book.finishedOn ? shortDate(book.finishedOn) : "" }}</span>
        </button>
      </div>
      <p v-else class="rd-faint">{{ year }} 年还没有读完的书。记录阅读时勾选“读完了这本书”，它就会出现在这里。</p>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import BookCover from "../components/BookCover.vue";
import { shortDate, yearStats } from "../logic";
import { errorText, loadYear, readonly, snapshot, state, today } from "../store";
import { derived, openBook } from "../view";

const thisYear = Number(today().slice(0, 4));
const year = ref(thisYear);
const error = ref("");

const years = computed(() => {
  const created = snapshot.value?.reader.createdAt ? new Date(snapshot.value.reader.createdAt).getFullYear() : thisYear;
  const earliestBook = derived.books.value.reduce(
    (min, book) => Math.min(min, book.finishedOn ? Number(book.finishedOn.slice(0, 4)) : min),
    created
  );
  const list: number[] = [];
  for (let y = thisYear; y >= Math.min(created, earliestBook, thisYear); y -= 1) list.push(y);
  return list;
});

watch(
  [year, () => snapshot.value?.reader.version],
  async () => {
    error.value = "";
    try {
      await loadYear(year.value);
    } catch (err) {
      error.value = errorText(err);
    }
  },
  { immediate: true }
);

const stats = computed(() => yearStats(state.yearLogs[year.value] ?? [], derived.books.value, year.value));
const maxMinutes = computed(() => Math.max(60, ...stats.value.months.map(item => item.minutes)));
const barHeight = (minutes: number) => (minutes ? Math.max(3, Math.round((minutes / maxMinutes.value) * 100)) : 0);
</script>
