<template>
  <div class="tab-panel">
    <div class="section-heading">
      <div class="section-title">今天</div>
      <span class="section-meta">{{ formatMonthDay(now) }}</span>
    </div>

    <div class="stat-row" :class="{ 'has-focus': focusTile }">
      <div class="stat-tile">
        <span class="stat-label">今日提醒</span>
        <span class="stat-value">{{ today.summary.total }}</span>
      </div>
      <div class="stat-tile">
        <span class="stat-label">待提醒</span>
        <span class="stat-value">{{ today.summary.upcoming }}</span>
      </div>
      <div class="stat-tile" :class="{ 'is-warning': today.summary.overdue > 0 }">
        <span class="stat-label">逾期未完成</span>
        <span class="stat-value">{{ today.summary.overdue }}</span>
      </div>
      <div class="stat-tile">
        <span class="stat-label">今日完成</span>
        <span class="stat-value">{{ today.summary.completedToday }}</span>
      </div>
      <button v-if="focusTile" type="button" class="stat-tile is-button" title="打开专注" @click="emit('navigate', 'focus')">
        <span class="stat-label">今日专注（{{ focusTile.unit }}）</span>
        <span class="stat-value">{{ focusTile.value }}</span>
      </button>
    </div>

    <AttentionPanel />

    <div class="table-card">
      <div class="table-scroll table-scroll-no-x today-scroll">
        <div v-if="today.overdueTasks.length" class="today-group">
          <div class="today-group-title">更早逾期<span>{{ today.overdueTasks.length }}</span></div>
          <div
            v-for="task in today.overdueTasks"
            :key="task.id"
            class="timeline-item is-overdue"
            @dblclick="openTaskEditor(task)"
            @contextmenu.prevent.stop="openTaskMenu($event, task)"
          >
            <span class="timeline-time is-date">{{ formatShortDate(taskAnchorTime(task)) }}</span>
            <span class="timeline-dot" aria-hidden="true"></span>
            <div class="timeline-body">
              <input type="checkbox" class="check-round" title="标记完成" @change="toggleTask(task)" />
              <span class="timeline-title" :title="task.description">{{ task.description }}</span>
              <ChecklistProgress :content="task.stickyContent" />
              <span class="status-pill action-overdue">{{ dueCountdown(task, now)?.label ?? "未完成" }}</span>
            </div>
          </div>
        </div>

        <div class="today-group">
          <div v-if="today.overdueTasks.length" class="today-group-title">今天<span>{{ today.entries.length }}</span></div>
          <template v-for="(entry, index) in today.entries" :key="entry.key">
            <div v-if="index === markerIndex" class="timeline-now">
              <span class="timeline-time">{{ formatClock(nowString) }}</span>
              <span class="timeline-now-line">现在</span>
            </div>
            <div
              class="timeline-item"
              :class="[`is-${entry.state.toLowerCase()}`, { 'is-past': entry.isPast }]"
              @dblclick="openEntry(entry)"
              @contextmenu.prevent.stop="openEntryMenu($event, entry)"
            >
              <span class="timeline-time">{{ entry.family?.allDay ? "全天" : formatClock(entry.time) }}</span>
              <span class="timeline-dot" aria-hidden="true"></span>
              <div class="timeline-body">
                <input
                  v-if="entry.task"
                  type="checkbox"
                  class="check-round"
                  :title="entry.state === 'done' ? '取消完成' : '标记完成'"
                  :checked="entry.state === 'done'"
                  @change="toggleTask(entry.task)"
                />
                <input
                  v-else-if="entry.family?.entry.kind === 'todo'"
                  type="checkbox"
                  class="check-round"
                  :title="familyOnline ? (entry.state === 'done' ? '取消完成' : '标记完成') : '离线时不能修改家庭内容'"
                  :checked="entry.state === 'done'"
                  :disabled="!familyOnline"
                  @change="toggleFamily(entry.family)"
                />
                <span class="chip" :class="`is-${entry.kind}`">{{ KIND_LABEL[entry.kind] }}</span>
                <span class="timeline-title" :class="{ 'is-done': entry.state === 'done' }" :title="entry.title">
                  {{ entry.kind === "recurring" ? recordDescription(entry.title) : entry.title }}
                </span>
                <span v-if="entry.family" class="timeline-note is-family">{{ familyNote(entry.family) }}</span>
                <ChecklistProgress v-if="entry.task" :content="entry.task.stickyContent" />
                <span v-if="entry.collapsedCount" class="timeline-note">
                  {{ entry.isPast ? `今日已提醒 ${entry.collapsedCount + 1} 次` : `今日还有 ${entry.collapsedCount + 1} 次` }}
                </span>
                <span class="status-pill" :class="stateClass(entry)">{{ stateLabel(entry) }}</span>
              </div>
            </div>
          </template>
          <div v-if="today.entries.length && markerIndex === today.entries.length" class="timeline-now">
            <span class="timeline-time">{{ formatClock(nowString) }}</span>
            <span class="timeline-now-line">现在 · 今天的提醒都已过去</span>
          </div>
          <div v-if="!today.entries.length" class="table-empty">
            <span class="table-empty-title">今天没有安排提醒</span>
            <span class="table-empty-hint">在待办中设置提醒时间，或添加循环提醒</span>
            <div class="today-empty-actions">
              <button class="button secondary" type="button" @click="emit('navigate', 'tasks')">去添加待办</button>
              <button class="button secondary" type="button" @click="emit('navigate', 'recurring')">去添加循环提醒</button>
            </div>
          </div>
        </div>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { taskAnchorTime } from "../due";
import { dueCountdown } from "../countdown";
import { computed, ref, watch } from "vue";
import { api } from "../api";
import AttentionPanel from "../components/AttentionPanel.vue";
import ChecklistProgress from "../components/ChecklistProgress.vue";
import { focusTileValue, summarizeFocus } from "../focus";
import { formatAction, formatClock, formatMonthDay, recordDescription, toLocalDateTimeString, dateKey } from "../format";
import { buildTodayData, nowMarkerIndex, type TimelineEntry } from "../timeline";
import type { TabKey } from "../navigation";
import type { RecurringPreview } from "../types";
import type { FamilyDayItem } from "../family";
import { useAppData } from "../composables/useAppData";
import { useFamily } from "../composables/useFamily";
import { useItemActions } from "../composables/useItemActions";
import { useNow } from "../composables/useNow";

const KIND_LABEL: Record<TimelineEntry["kind"], string> = { task: "待办", recurring: "循环", family: "家庭" };

const emit = defineEmits<{ (e: "navigate", tab: TabKey): void }>();

const { tasks, completedTasks, recurringTasks, reminderRecords, timeSessions, dataVersion } = useAppData();
const {
  toggleTask,
  openTaskMenu,
  openTaskEditor,
  openRecurringMenu,
  openRecurringEditor,
  openRecordDetail,
  openRecordMenu
} = useItemActions();

const now = useNow();
const nowString = computed(() => toLocalDateTimeString(now.value));
const previews = ref<RecurringPreview[]>([]);

const loadPreviews = async () => {
  try {
    previews.value = await api.previewRecurringTriggers(`${dateKey(now.value)}T23:59:59`);
  } catch (error) {
    console.error("[today] 读取循环提醒预估失败", error);
  }
};

// 数据变化或跨天时重新预估；循环提醒触发后 next_trigger 会前移，也会带来 data 刷新。
watch([dataVersion, () => dateKey(now.value)], loadPreviews, { immediate: true });

// 今天与自己有关的家庭内容（v3.2.27）。
const {
  boards,
  online: familyOnline,
  useFamilyDays,
  toggleItem: toggleFamily,
  openItem: openFamilyItem,
  openItemMenu: openFamilyMenu
} = useFamily();
const todayKey = computed(() => dateKey(now.value));
const familyItems = useFamilyDays(todayKey, todayKey, now);
const familyNote = (item: FamilyDayItem) =>
  [item.entry.location, item.who, boards.value.length > 1 ? item.spaceName : ""].filter(Boolean).join(" · ");

const today = computed(() =>
  buildTodayData({
    now: now.value,
    tasks: tasks.value,
    completedTasks: completedTasks.value,
    recurringTasks: recurringTasks.value,
    records: reminderRecords.value,
    previews: previews.value,
    family: familyItems.value.filter(item => item.mine),
  })
);

// 今日专注（v3.2.26）：今天有计时记录（满 1 分钟）时才显示。
const focusTile = computed(() => {
  const seconds = summarizeFocus(timeSessions.value, now.value).todaySeconds;
  return seconds >= 60 ? focusTileValue(seconds) : null;
});

const markerIndex = computed(() => nowMarkerIndex(today.value.entries, now.value));

const formatShortDate = (value?: string | null) => (value ? `${Number(value.slice(5, 7))}/${Number(value.slice(8, 10))}` : "");

const stateLabel = (entry: TimelineEntry) => {
  if (entry.family && entry.state === "upcoming") return entry.family.entry.kind === "todo" ? "待完成" : "日程";
  switch (entry.state) {
    case "past":
      return "已结束";
    case "upcoming":
      return "待提醒";
    case "overdue":
      return "未完成";
    case "done":
      return "已完成";
    default:
      return formatAction(entry.state);
  }
};

const stateClass = (entry: TimelineEntry) => {
  switch (entry.state) {
    case "upcoming":
      return "action-upcoming";
    case "overdue":
      return "action-overdue";
    case "done":
      return "action-completed";
    case "past":
      return "action-dismissed";
    default:
      return `action-${entry.state.toLowerCase()}`;
  }
};

const openEntry = (entry: TimelineEntry) => {
  if (entry.task) {
    openTaskEditor(entry.task);
  } else if (entry.recurring) {
    openRecurringEditor(entry.recurring);
  } else if (entry.record) {
    openRecordDetail(entry.record);
  } else if (entry.family) {
    void openFamilyItem(entry.family);
  }
};

const openEntryMenu = (event: MouseEvent, entry: TimelineEntry) => {
  if (entry.task) {
    openTaskMenu(event, entry.task);
  } else if (entry.recurring) {
    openRecurringMenu(event, entry.recurring);
  } else if (entry.record) {
    openRecordMenu(event, entry.record);
  } else if (entry.family) {
    openFamilyMenu(event, entry.family);
  }
};
</script>
