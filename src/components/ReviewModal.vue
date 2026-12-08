<template>
  <Modal :open="open" :title="title" hide-footer @close="closeReview">
    <div v-if="data" class="review-card">
      <div class="review-range">{{ rangeText }}</div>

      <div class="stat-row review-stats">
        <div class="stat-tile">
          <span class="stat-label">完成</span>
          <span class="stat-value">{{ data.completed.length + data.recurringDone }}</span>
        </div>
        <div class="stat-tile">
          <span class="stat-label">提醒处理率</span>
          <span class="stat-value">{{ data.handledRate === null ? "—" : `${Math.round(data.handledRate * 100)}%` }}</span>
        </div>
        <div class="stat-tile" :class="{ 'is-warning': data.overdue.length > 0 }">
          <span class="stat-label">逾期未完成</span>
          <span class="stat-value">{{ data.overdue.length }}</span>
        </div>
        <div class="stat-tile">
          <span class="stat-label">专注（{{ focusTile.unit }}）</span>
          <span class="stat-value">{{ data.focusSeconds ? focusTile.value : "—" }}</span>
        </div>
      </div>

      <section v-if="data.scope === 'week' && weekColumns.length" class="review-section review-chart">
        <StatsBarChart :columns="weekColumns" :series="COMPLETION_SERIES" unit="项" empty-text="这一周没有完成的事项" />
      </section>

      <section class="review-section">
        <div class="review-section-title">
          完成了什么
          <span v-if="data.recurringDone" class="cell-muted">另有循环提醒完成 {{ data.recurringDone }} 次</span>
        </div>
        <ul v-if="data.completed.length" class="review-list">
          <li v-for="task in data.completed.slice(0, REVIEW_LIST_LIMIT)" :key="task.id">
            <span class="review-check" aria-hidden="true">✓</span>
            <span class="review-item-title" :title="task.description">{{ task.description }}</span>
          </li>
          <li v-if="data.completed.length > REVIEW_LIST_LIMIT" class="review-more">还有 {{ data.completed.length - REVIEW_LIST_LIMIT }} 条</li>
        </ul>
        <div v-else class="review-empty">没有完成的待办</div>
      </section>

      <section v-if="data.overdue.length" class="review-section">
        <div class="review-section-title is-warning">逾期未完成</div>
        <ul class="review-list">
          <li v-for="task in data.overdue.slice(0, REVIEW_LIST_LIMIT)" :key="task.id" class="is-clickable" @click="editTask(task)">
            <span class="review-item-title" :title="task.description">{{ task.description }}</span>
            <span class="status-pill action-overdue">{{ dueCountdown(task, now)?.label ?? "已逾期" }}</span>
          </li>
          <li v-if="data.overdue.length > REVIEW_LIST_LIMIT" class="review-more">还有 {{ data.overdue.length - REVIEW_LIST_LIMIT }} 条</li>
        </ul>
      </section>

      <section class="review-section">
        <div class="review-section-title">{{ data.planLabel }}</div>
        <ul v-if="data.plan.length" class="review-list">
          <li v-for="item in data.plan.slice(0, REVIEW_LIST_LIMIT)" :key="item.key">
            <span class="cell-time review-time">{{ planTime(item.time) }}</span>
            <span class="chip" :class="item.kind === 'task' ? 'is-task' : 'is-recurring'">{{ item.kind === "task" ? "待办" : "循环" }}</span>
            <span class="review-item-title" :title="item.title">{{ item.title }}</span>
          </li>
          <li v-if="data.plan.length > REVIEW_LIST_LIMIT" class="review-more">还有 {{ data.plan.length - REVIEW_LIST_LIMIT }} 条</li>
        </ul>
        <div v-else class="review-empty">还没有安排，可以去四象限里挑几件重要的事</div>
      </section>

      <section v-if="data.topFocus.length || data.topTags.length" class="review-section review-inline">
        <span v-if="data.topFocus.length" class="cell-muted">
          专注最多：{{ data.topFocus.map(item => `${item.title || "未关联任务"}（${formatFocusDuration(item.seconds)}）`).join("、") }}
        </span>
        <span v-if="data.scope === 'week' && data.topTags.length" class="cell-muted">
          提醒最多的标签：{{ data.topTags.map(tag => `#${tag.tag} ${tag.total}`).join("、") }}
        </span>
      </section>

      <div class="review-actions">
        <button class="button secondary" type="button" @click="openSettingsFromReview">回顾设置</button>
        <span class="review-spacer"></span>
        <button class="button secondary" type="button" @click="go('quadrant')">去四象限</button>
        <button class="button secondary" type="button" @click="go('today')">去今天</button>
        <button class="button" type="button" @click="closeReview">知道了</button>
      </div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { computed } from "vue";
import Modal from "./Modal.vue";
import StatsBarChart, { type ChartColumn } from "./StatsBarChart.vue";
import { dueCountdown } from "../countdown";
import { focusTileValue, formatFocusDuration } from "../focus";
import { formatMonthDay } from "../format";
import type { TabKey } from "../navigation";
import { REVIEW_LIST_LIMIT } from "../review";
import type { Task } from "../types";
import { useDialogs } from "../composables/useDialogs";
import { useNavigation } from "../composables/useNavigation";
import { useReview } from "../composables/useReview";
import { useSettings } from "../composables/useSettings";

const COMPLETION_SERIES = [{ key: "completions", label: "完成", color: "var(--chart-completed)" }];
const WEEKDAY_NAMES = ["日", "一", "二", "三", "四", "五", "六"];

const { open, data, title, closeReview } = useReview();
const { navigateTo } = useNavigation();
const { openTaskEditor } = useDialogs();
const { openSettings } = useSettings();
const now = new Date();

const parseDay = (key: string) => new Date(`${key}T00:00:00`);
const focusTile = computed(() => focusTileValue(data.value?.focusSeconds ?? 0));

const rangeText = computed(() => {
  if (!data.value) return "";
  const start = formatMonthDay(parseDay(data.value.start));
  return data.value.scope === "week" ? `${start} — ${formatMonthDay(parseDay(data.value.end))}` : start;
});

const weekColumns = computed<ChartColumn[]>(() =>
  (data.value?.buckets ?? []).map(bucket => {
    const day = parseDay(bucket.date);
    return {
      key: bucket.date,
      label: formatMonthDay(day),
      tick: `周${WEEKDAY_NAMES[day.getDay()]}`,
      showTick: true,
      values: { completions: bucket.completions },
      total: bucket.completions,
    };
  })
);

const planTime = (value: string) => {
  const day = parseDay(value.slice(0, 10));
  const clock = value.slice(11, 16);
  return data.value?.scope === "week" ? `周${WEEKDAY_NAMES[day.getDay()]} ${clock}` : clock;
};

const go = async (tab: TabKey) => {
  navigateTo(tab);
  await closeReview();
};

const editTask = async (task: Task) => {
  await closeReview();
  openTaskEditor(task);
};

const openSettingsFromReview = async () => {
  await closeReview();
  await openSettings();
  document.getElementById("review-settings")?.scrollIntoView({ block: "center" });
};
</script>

<style scoped>
.review-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.review-range {
  margin-top: -6px;
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.review-stats {
  margin-bottom: 0;
}

.review-chart :deep(.daily-chart) {
  height: 130px;
}

.review-stats .stat-tile {
  padding: 10px 14px;
}

.review-stats .stat-value {
  font-size: 22px;
}

.review-section-title {
  display: flex;
  align-items: baseline;
  gap: 10px;
  margin-bottom: 6px;
  color: var(--text-title);
  font-weight: var(--weight-semibold);
}

.review-section-title.is-warning {
  color: var(--warning-text);
}

.review-list {
  margin: 0;
  padding: 0;
  list-style: none;
}

.review-list li {
  display: flex;
  align-items: center;
  gap: 8px;
  min-height: 28px;
  padding: 2px 6px;
  border-radius: var(--radius-xs);
}

.review-list li.is-clickable {
  cursor: pointer;
}

.review-list li.is-clickable:hover {
  background: var(--bg-hover);
}

.review-check {
  color: var(--success-text);
  font-weight: var(--weight-bold);
}

.review-item-title {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-base);
}

.review-time {
  flex: none;
  min-width: 44px;
}

.review-more,
.review-empty {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.review-inline {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.review-actions {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  padding-top: 4px;
}

.review-spacer {
  flex: 1;
}
</style>
