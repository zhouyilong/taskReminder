<template>
  <div class="tab-panel">
    <div class="section-heading">
      <div class="section-title">循环提醒</div>
      <span class="section-meta">共 {{ recurringTasks.length }} 条配置</span>
      <button data-shortcut="new" class="button recurring-new" type="button" :title="shortcutText('新建循环提醒（Ctrl+N）')" @click="openRecurringCreator">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14" /></svg>
        新建提醒
      </button>
    </div>
    <div class="task-toolbar">
      <div class="search-field">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="11" cy="11" r="6.5" />
          <path d="M16 16l4 4" />
        </svg>
        <input data-shortcut="search" class="input" v-model="keyword" placeholder="搜索描述、规则或 #标签" />
        <button v-if="keyword" class="search-clear" type="button" title="清空" @click="keyword = ''">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M7 7l10 10M17 7L7 17" />
          </svg>
        </button>
      </div>
      <select v-if="recurringTagOptions.length" class="select" v-model="tagFilter" title="按标签筛选">
        <option value="">全部标签</option>
        <option v-for="item in recurringTagOptions" :key="item.tag" :value="item.tag">#{{ item.tag }}（{{ item.count }}）</option>
      </select>
      <span v-if="tagFilter || keyword.trim()" class="section-meta">筛选后 {{ visibleRecurring.length }} / {{ recurringTasks.length }} 条</span>
    </div>
    <div class="table-card">
      <div class="table-scroll">
        <table class="table recurring-table">
          <thead>
            <tr>
              <th class="col-desc">描述</th>
              <th class="col-mode">模式</th>
              <th class="col-rule">规则</th>
              <th class="col-datetime col-next-trigger">下次触发</th>
              <th class="col-status">状态</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="task in recurringPage"
              :key="task.id"
              class="table-row"
              @dblclick="openRecurringEditor(task)"
              @contextmenu.prevent.stop="openRecurringMenu($event, task)"
            >
              <td class="col-desc cell-title" :title="task.description">
                <div class="task-title-cell">
                  <span class="task-title-text">{{ task.description }}</span>
                  <span v-if="isTodoOnTrigger(task)" class="chip is-warning" title="到点生成便签待办">待办</span>
                  <TaskBadges :task="task" clickable :active-tag="tagFilter" @select-tag="toggleTagFilter" />
                </div>
              </td>
              <td class="col-mode" :title="formatRecurringMode(task.repeatMode)">
                <span class="chip">{{ formatRecurringMode(task.repeatMode) }}</span>
              </td>
              <td
                class="col-rule cell-muted"
                :title="workdayHolidayWarning(task, holidayYears) || [formatRecurringRule(task), formatRecurringEnd(task)].filter(Boolean).join(' · ')"
              >
                {{ formatRecurringRule(task) }}
                <span v-if="formatRecurringEnd(task)" class="recurring-end-note">· {{ formatRecurringEnd(task) }}</span>
                <span v-if="workdayHolidayWarning(task, holidayYears)" class="chip is-warning">节假日待更新</span>
              </td>
              <td class="col-datetime col-next-trigger cell-time" :title="nextTriggerTitle(task)">
                <span :class="{ 'is-replaced': isReplacedNext(task) }">{{ formatDateTime(task.nextTrigger) }}</span>
                <span v-if="recurringCountdown(task, now) || anniversaryOf(task)" class="recurring-countdown">
                  {{ [recurringCountdown(task, now), anniversaryOf(task) ? `第 ${anniversaryOf(task)} 周年` : ""].filter(Boolean).join(" · ") }}
                </span>
                <span v-if="describeTempReminder(task)" class="temp-reminder-chip">{{ describeTempReminder(task)?.text }}</span>
              </td>
              <td class="col-status" :title="statusTitle(task)">
                <span class="status-pill" :class="`is-${recurringStatus(task)}`">{{ RECURRING_STATUS_LABELS[recurringStatus(task)] }}</span>
              </td>
            </tr>
            <tr v-if="!recurringPage.length" class="table-empty-row">
              <td colspan="5">
                <div v-if="recurringTasks.length" class="table-empty">
                  <span class="table-empty-title">没有符合条件的循环提醒</span>
                  <span class="table-empty-hint">换个关键词或标签试试</span>
                </div>
                <div v-else class="table-empty">
                  <span class="table-empty-title">暂无循环提醒</span>
                  <span class="table-empty-hint">喝水、站会、还款这类重复的事，到点自动提醒</span>
                  <button class="button recurring-empty-new" type="button" @click="openRecurringCreator">新建提醒</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <Pagination :total="visibleRecurring.length" :total-pages="recurringTotalPages" v-model:page-index="recurringPageIndex" v-model:page-size="recurringPageSize" />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { recurringCountdown } from "../countdown";
import { useNow } from "../composables/useNow";
import Pagination from "../components/Pagination.vue";
import TaskBadges from "../components/TaskBadges.vue";
import { collectTags } from "../tasks";
import { formatDateTime } from "../format";
import {
  RECURRING_STATUS_LABELS,
  anniversaryOf,
  describeTempReminder,
  formatRecurringEnd,
  formatRecurringMode,
  formatRecurringRule,
  isTodoOnTrigger,
  recurringStatus,
  workdayHolidayWarning
} from "../recurring";
import type { RecurringTask } from "../types";
import { matchesKeyword, parseQuery } from "../search";
import { useAppData } from "../composables/useAppData";
import { useDialogs } from "../composables/useDialogs";
import { useItemActions } from "../composables/useItemActions";
import { usePagination } from "../composables/usePagination";
import { shortcutText } from "../platform";

const { recurringTasks, holidayYears } = useAppData();
const { openRecurringCreator } = useDialogs();

// 标签（v2.1）筛选。
const tagFilter = ref("");
const recurringTagOptions = computed(() => collectTags(recurringTasks.value));
const keyword = ref("");
const visibleRecurring = computed(() => {
  const tag = tagFilter.value.toLowerCase();
  const query = parseQuery(keyword.value);
  return recurringTasks.value.filter(task => {
    if (tag && !(task.tags ?? []).some(item => item.toLowerCase() === tag)) return false;
    return matchesKeyword(
      {
        text: [
          task.description,
          formatRecurringMode(task.repeatMode),
          formatRecurringRule(task),
          RECURRING_STATUS_LABELS[recurringStatus(task)]
        ],
        tags: task.tags
      },
      query
    );
  });
});
const STATUS_TITLES: Record<string, string> = {
  unsupported: "来自更新版本的循环模式，本机不会提醒；升级应用后恢复",
  ended: "已到结束条件，不再提醒；编辑结束条件后自动恢复",
};
// 临时提醒（v2.2.4）：下次触发正是被替代的那一次时划掉。
const isReplacedNext = (task: RecurringTask) =>
  Boolean(task.tempTrigger && task.tempReplaces && task.tempReplaces === task.nextTrigger);
const nextTriggerTitle = (task: RecurringTask) => {
  const temp = describeTempReminder(task);
  const next = formatDateTime(task.nextTrigger);
  if (!temp) return next;
  return `${isReplacedNext(task) ? `${next}（已由临时提醒替代）` : next}\n${temp.text}（右键可修改或取消）`;
};
const statusTitle = (task: RecurringTask) =>
  STATUS_TITLES[recurringStatus(task)] ?? RECURRING_STATUS_LABELS[recurringStatus(task)];
const paginationKey = computed(() => `${tagFilter.value}\n${keyword.value}`);
const toggleTagFilter = (tag: string) => {
  tagFilter.value = tagFilter.value.toLowerCase() === tag.toLowerCase() ? "" : tag;
};
watch(recurringTagOptions, list => {
  if (tagFilter.value && !list.some(item => item.tag.toLowerCase() === tagFilter.value.toLowerCase())) {
    tagFilter.value = "";
  }
});
const { openRecurringMenu, openRecurringEditor } = useItemActions();
const {
  pageIndex: recurringPageIndex,
  pageSize: recurringPageSize,
  totalPages: recurringTotalPages,
  page: recurringPage
} = usePagination(visibleRecurring, paginationKey);

const now = useNow(60_000);
</script>

<style scoped>
.recurring-new {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-left: auto;
}

.recurring-new svg {
  width: 14px;
  height: 14px;
  fill: none;
  stroke: currentColor;
  stroke-width: 2.2;
  stroke-linecap: round;
}

.recurring-empty-new {
  margin-top: 10px;
}
</style>
