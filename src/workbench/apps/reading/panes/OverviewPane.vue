<template>
  <div class="rd-pane">
    <div class="stat-row rd-stats">
      <div class="stat-tile">
        <span class="stat-label">今天</span>
        <span class="stat-value">{{ derived.todayMinutes.value }}<small> 分钟</small></span>
        <span class="rd-faint">{{ derived.streak.value.readToday ? "今天已读 ✓" : "今天还没读" }}</span>
      </div>
      <div class="stat-tile">
        <span class="stat-label">本月</span>
        <span class="stat-value">{{ derived.monthStats.value.days }}<small> 天</small></span>
        <span class="rd-faint">{{ formatMinutes(derived.monthStats.value.minutes) }}</span>
      </div>
      <div class="stat-tile">
        <span class="stat-label">今年读完</span>
        <span class="stat-value">{{ derived.yearFinished.value }}<small> 本</small></span>
        <span class="rd-faint">近 7 天 {{ derived.last7.value }} 分钟</span>
      </div>
    </div>

    <section class="rd-section">
      <div class="rd-section-head">
        <h2>进行中的计划</h2>
        <span class="rd-spacer"></span>
        <button type="button" class="button secondary rd-sm" :disabled="readonly" @click="openPlan()">新建计划</button>
      </div>
      <div v-if="derived.activePlans.value.length" class="rd-plan-list">
        <PlanCard v-for="plan in derived.activePlans.value.slice(0, 3)" :key="plan.id" :plan="plan" detailed />
      </div>
      <div v-else class="rd-empty">
        <p>还没有进行中的计划。</p>
        <p class="rd-faint">从“每天 20 分钟”或“本月书单”开始，坚持一个月就能看到明显的变化。</p>
        <button type="button" class="button" :disabled="readonly" @click="openPlan()">制定读书计划</button>
      </div>
    </section>

    <div class="rd-columns">
      <section class="rd-section">
        <div class="rd-section-head"><h2>阅读月历</h2></div>
        <MonthCalendar :logs="derived.logs.value" />
      </section>
      <section class="rd-section">
        <div class="rd-section-head">
          <h2>在读</h2>
          <span class="rd-spacer"></span>
          <button type="button" class="rd-link" @click="setTab('shelf')">书架</button>
        </div>
        <ul v-if="readingBooks.length" class="rd-reading-list">
          <li v-for="book in readingBooks" :key="book.id">
            <BookCover :book="book" size="sm" />
            <div class="rd-reading-info">
              <strong>{{ book.title }}</strong>
              <span class="rd-faint">{{ pageText(book) }}</span>
            </div>
            <button type="button" class="button ghost rd-sm" :disabled="readonly" @click="openLog({ bookId: book.id })">记录</button>
          </li>
        </ul>
        <p v-else class="rd-faint">没有在读的书。记录阅读时选择一本书，它会自动变成“在读”。</p>
        <div class="rd-section-head rd-mt"><h2>最近动态</h2></div>
        <ul class="rd-activity">
          <li v-for="item in activities" :key="item.id">
            <span class="rd-activity-actor">{{ item.actorName }}</span>
            <span>{{ item.summary }}</span>
            <time class="rd-faint">{{ relative(item.createdAt) }}</time>
          </li>
          <li v-if="!activities.length" class="rd-faint">还没有动态</li>
        </ul>
      </section>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import BookCover from "../components/BookCover.vue";
import MonthCalendar from "../components/MonthCalendar.vue";
import PlanCard from "../components/PlanCard.vue";
import { formatMinutes, lastPage } from "../logic";
import { readonly, snapshot } from "../store";
import type { ReadingBook } from "../types";
import { derived, openLog, openPlan, setTab } from "../view";

const readingBooks = computed(() => derived.books.value.filter(book => book.status === "reading").slice(0, 6));
const activities = computed(() => (snapshot.value?.activities ?? []).slice(0, 8));

const pageText = (book: ReadingBook) => {
  const page = lastPage(book, derived.logs.value);
  if (page && book.totalPages) return `读到第 ${page} / ${book.totalPages} 页`;
  if (page) return `读到第 ${page} 页`;
  return book.author || "在读";
};

const relative = (iso: string) => {
  const diff = Date.now() - new Date(iso).getTime();
  if (diff < 60_000) return "刚刚";
  if (diff < 3_600_000) return `${Math.floor(diff / 60_000)} 分钟前`;
  if (diff < 86_400_000) return `${Math.floor(diff / 3_600_000)} 小时前`;
  const date = new Date(iso);
  return `${date.getMonth() + 1}月${date.getDate()}日`;
};
</script>
