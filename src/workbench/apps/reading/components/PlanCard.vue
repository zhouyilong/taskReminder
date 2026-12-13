<template>
  <article class="rd-plan" :class="`is-${progress.phase}`" @contextmenu.prevent="menu">
    <header class="rd-plan-head">
      <div class="rd-plan-title">
        <strong>{{ plan.title }}</strong>
        <span class="rd-faint">{{ shortDate(plan.startDate) }} – {{ shortDate(plan.endDate) }} · {{ PERIOD_LABELS[plan.period] }}</span>
      </div>
      <span class="status-pill" :class="`rd-pace is-${paceTone(progress)}`">{{ paceText(progress) }}</span>
    </header>

    <div class="rd-plan-metrics">
      <div v-if="progress.booksTotal" class="rd-metric">
        <span class="rd-metric-label">书目</span>
        <span class="rd-metric-value">{{ progress.booksDone }} / {{ progress.booksTotal }} 本</span>
        <span class="rd-bar"><i :style="{ width: `${percent(progress.booksDone, progress.booksTotal)}%` }"></i></span>
      </div>
      <div v-if="progress.targetDays !== null" class="rd-metric">
        <span class="rd-metric-label">天数</span>
        <span class="rd-metric-value">{{ progress.readDays }} / {{ progress.targetDays }} 天</span>
        <span class="rd-bar"><i :style="{ width: `${percent(progress.readDays, progress.targetDays)}%` }"></i></span>
      </div>
      <div v-if="progress.targetMinutes !== null" class="rd-metric">
        <span class="rd-metric-label">时长</span>
        <span class="rd-metric-value">{{ progress.minutes }} / {{ progress.targetMinutes }} 分钟</span>
        <span class="rd-bar"><i :style="{ width: `${percent(progress.minutes, progress.targetMinutes)}%` }"></i></span>
      </div>
      <div v-if="!progress.booksTotal && progress.targetDays === null && progress.targetMinutes === null" class="rd-metric">
        <span class="rd-metric-label">已读</span>
        <span class="rd-metric-value">{{ progress.readDays }} 天 · {{ progress.minutes }} 分钟</span>
      </div>
    </div>

    <ul v-if="detailed && plan.books.length" class="rd-plan-books">
      <li v-for="item in planBooks" :key="item.book.id" :class="{ 'is-done': item.book.status === 'finished' }">
        <BookCover :book="item.book" size="sm" />
        <span class="rd-plan-book-title">{{ item.book.title }}</span>
        <span v-if="item.book.status === 'finished'" class="rd-done"><Ico :d="ICONS.check" :size="13" />读完</span>
        <span v-else-if="item.due" class="rd-faint" :class="{ 'is-overdue': item.due < todayDate }">{{ shortDate(item.due) }}前</span>
        <button
          v-if="item.book.status !== 'finished' && progress.phase !== 'ended' && !readonly"
          type="button"
          class="button ghost rd-sm"
          @click="openLog({ bookId: item.book.id })"
        >
          记录
        </button>
      </li>
    </ul>

    <footer class="rd-plan-foot">
      <span class="rd-faint">
        <template v-if="progress.phase === 'active'">还剩 {{ progress.remainingDays }} 天</template>
        <template v-if="plan.dailyMinutes"> · 每天 {{ plan.dailyMinutes }} 分钟</template>
        <template v-if="plan.weeklyDays"> · 每周至少 {{ plan.weeklyDays }} 天</template>
        · {{ plan.createdByName }} 制定
      </span>
      <span class="rd-spacer"></span>
      <template v-if="!readonly">
        <button v-if="progress.phase === 'ended'" type="button" class="button secondary rd-sm" @click="openPlan(plan, true)">开始下一期</button>
        <button v-else type="button" class="button ghost rd-sm" @click="ui.reminder = { open: true, plan }">
          <Ico :d="ICONS.bell" :size="13" />每日提醒
        </button>
        <button type="button" class="button ghost rd-sm" @click="openPlan(plan)">编辑</button>
      </template>
    </footer>
    <p v-if="plan.note && detailed" class="rd-plan-note">{{ plan.note }}</p>
  </article>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { useContextMenu } from "../../../sdk";
import { ICONS } from "../icons";
import { paceText, paceTone, percent, PERIOD_LABELS, shortDate } from "../logic";
import { readonly, today, write } from "../store";
import type { ReadingPlan } from "../types";
import { askConfirm, derived, openLog, openPlan, progressOf, run, ui } from "../view";
import BookCover from "./BookCover.vue";
import Ico from "./Ico.vue";

const props = withDefaults(defineProps<{ plan: ReadingPlan; detailed?: boolean }>(), { detailed: false });
const todayDate = today();
const progress = computed(() => progressOf(props.plan));
const planBooks = computed(() =>
  props.plan.books
    .map(item => ({ book: derived.bookById.value.get(item.bookId), due: item.due ?? null }))
    .filter((item): item is { book: NonNullable<typeof item.book>; due: string | null } => !!item.book)
);

const { showContextMenu } = useContextMenu();
const menu = (event: MouseEvent) => {
  if (readonly.value) return;
  showContextMenu(event, [
    { label: "编辑计划", action: () => openPlan(props.plan) },
    { label: "按这个计划开始下一期", action: () => openPlan(props.plan, true) },
    {
      label: "删除计划",
      danger: true,
      action: async () => {
        if (await askConfirm("删除计划", `删除计划「${props.plan.title}」？阅读记录不受影响。`)) {
          await run(() => write("DELETE", `plans/${props.plan.id}`), "已删除计划");
        }
      }
    }
  ]);
};
</script>
