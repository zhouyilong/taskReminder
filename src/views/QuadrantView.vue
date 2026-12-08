<template>
  <div class="tab-panel quadrant-panel">
    <div class="section-heading">
      <div class="section-title">四象限</div>
      <span class="section-meta">按优先级（中、高为重要）与加急划分 · 拖动卡片即可调整</span>
    </div>

    <div class="task-toolbar">
      <div class="search-field">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="11" cy="11" r="6.5" />
          <path d="M16 16l4 4" />
        </svg>
        <input class="input" v-model="filter.query" placeholder="搜索标题、描述、#标签或 @项目" />
      </div>
      <select v-if="allProjects.length || filter.project !== null" class="select" v-model="filter.project" title="按项目筛选">
        <option :value="null">全部项目</option>
        <option v-for="item in allProjects" :key="item.project" :value="item.project">{{ item.project }}（{{ item.count }}）</option>
        <option value="">未分组</option>
      </select>
      <select class="select" v-model="filter.tag" title="按标签筛选">
        <option value="">全部标签</option>
        <option v-for="item in allTags" :key="item.tag" :value="item.tag">#{{ item.tag }}（{{ item.count }}）</option>
      </select>
    </div>

    <div class="quadrant-grid" :class="{ 'is-dragging': !!drag?.active }">
      <section
        v-for="quadrant in QUADRANTS"
        :key="quadrant.key"
        class="quadrant-card"
        :class="[`is-${quadrant.key}`, { 'is-drop-target': drag?.active && drag.over === quadrant.key && drag.from !== quadrant.key }]"
        :data-quadrant="quadrant.key"
      >
        <header class="quadrant-header">
          <span class="quadrant-dot" aria-hidden="true"></span>
          <span class="quadrant-title">{{ quadrant.title }}</span>
          <span class="quadrant-hint">{{ quadrant.hint }}</span>
          <span class="quadrant-count">{{ groups[quadrant.key].length }}</span>
        </header>
        <div class="quadrant-list">
          <div
            v-for="task in groups[quadrant.key]"
            :key="task.id"
            class="quadrant-item"
            :class="{ 'is-drag-source': drag?.active && drag.task.id === task.id }"
            @mousedown="startDrag($event, task)"
            @dblclick="openTaskEditor(task)"
            @contextmenu.prevent.stop="openTaskMenu($event, task)"
          >
            <input
              type="checkbox"
              class="check-round"
              title="标记完成"
              @mousedown.stop
              @change="toggleTask(task)"
            />
            <div class="quadrant-item-body">
              <span class="quadrant-item-title" :title="task.description">{{ task.description }}</span>
              <span class="quadrant-item-meta">
                <span v-if="taskAnchorTime(task)" class="time-chip" :class="timeClass(task)" :title="formatDateTime(taskAnchorTime(task))">
                  {{ dueCountdown(task, now)?.label ?? shortTime(taskAnchorTime(task)!) }}
                </span>
                <span v-if="focusLabel(task)" class="quadrant-focus" title="累计专注">{{ focusLabel(task) }}</span>
                <TaskBadges :task="{ ...task, urgent: false, priority: 0 }" />
              </span>
            </div>
          </div>
          <div v-if="!groups[quadrant.key].length" class="quadrant-empty">
            {{ isFiltering ? "没有符合筛选的待办" : "暂无待办" }}
          </div>
        </div>
        <form class="quadrant-add" @submit.prevent="addTask(quadrant.key)">
          <input
            class="input"
            v-model="drafts[quadrant.key]"
            :placeholder="`添加到“${quadrant.title}”`"
            :disabled="savingKey === quadrant.key"
          />
        </form>
      </section>
    </div>

    <div
      v-if="drag?.active"
      class="quadrant-ghost"
      :style="{ left: `${drag.x}px`, top: `${drag.y}px` }"
      aria-hidden="true"
    >
      {{ drag.task.description }}
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, reactive, ref } from "vue";
import { api } from "../api";
import TaskBadges from "../components/TaskBadges.vue";
import { countdownChipClass, dueCountdown } from "../countdown";
import { taskAnchorTime } from "../due";
import { focusSecondsByTask, formatFocusDuration } from "../focus";
import { errorMessage, formatDateTime, reminderTone } from "../format";
import { QUADRANTS, groupByQuadrant, quadrantChange, quadrantDefaults, type QuadrantKey } from "../quadrant";
import { collectProjects, collectTags, matchesTaskFilter, type TaskFilter } from "../tasks";
import type { Task } from "../types";
import { useAppData } from "../composables/useAppData";
import { useItemActions } from "../composables/useItemActions";
import { useNow } from "../composables/useNow";

const { tasks, timeSessions, refreshAll } = useAppData();
const { toggleTask, openTaskMenu, openTaskEditor } = useItemActions();
const now = useNow();

const filter = reactive<TaskFilter>({ query: "", tag: "", priority: -1, project: null });
const isFiltering = computed(() => !!filter.query.trim() || !!filter.tag || filter.project !== null);
const allTags = computed(() => collectTags(tasks.value));
const allProjects = computed(() => collectProjects(tasks.value));
const groups = computed(() => groupByQuadrant(tasks.value.filter(task => matchesTaskFilter(task, filter))));

const focusTotals = computed(() => focusSecondsByTask(timeSessions.value));
const focusLabel = (task: Task) => {
  const seconds = focusTotals.value.get(task.id) ?? 0;
  return seconds >= 60 ? `⏱ ${formatFocusDuration(seconds)}` : "";
};

/** 没有截止时间的待办显示提醒时间：“12/6 10:00”，已过的标为逾期色。 */
const shortTime = (value: string) => `${Number(value.slice(5, 7))}/${Number(value.slice(8, 10))} ${value.slice(11, 16)}`;
const timeClass = (task: Task) =>
  task.dueAt ? countdownChipClass(dueCountdown(task, now.value)) : reminderTone(taskAnchorTime(task), now.value.getTime());

const drafts = reactive<Record<QuadrantKey, string>>({ do: "", plan: "", delegate: "", later: "" });
const savingKey = ref<QuadrantKey | null>(null);

const addTask = async (key: QuadrantKey) => {
  const description = drafts[key].trim();
  if (!description || savingKey.value) return;
  savingKey.value = key;
  try {
    const defaults = quadrantDefaults(key);
    const created = await api.createTask({ description, priority: defaults.priority });
    if (defaults.urgent) {
      await api.setTaskUrgent(created.id, true);
    }
    drafts[key] = "";
    await refreshAll();
  } catch (error) {
    alert(`添加失败：${errorMessage(error)}`);
  } finally {
    savingKey.value = null;
  }
};

// 拖动用鼠标事件实现（不用 HTML5 原生拖放，避免被 Windows WebView 的文件拖放拦截）。
const DRAG_THRESHOLD = 5;

interface DragState {
  task: Task;
  from: QuadrantKey;
  startX: number;
  startY: number;
  x: number;
  y: number;
  active: boolean;
  over: QuadrantKey | null;
}

const drag = ref<DragState | null>(null);

const quadrantAt = (x: number, y: number): QuadrantKey | null => {
  const element = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-quadrant]");
  return (element?.dataset.quadrant as QuadrantKey | undefined) ?? null;
};

const onMouseMove = (event: MouseEvent) => {
  const state = drag.value;
  if (!state) return;
  if (!state.active) {
    const distance = Math.hypot(event.clientX - state.startX, event.clientY - state.startY);
    if (distance < DRAG_THRESHOLD) return;
    state.active = true;
  }
  state.x = event.clientX;
  state.y = event.clientY;
  state.over = quadrantAt(event.clientX, event.clientY);
  event.preventDefault();
};

const stopListening = () => {
  window.removeEventListener("mousemove", onMouseMove);
  window.removeEventListener("mouseup", onMouseUp);
};

const onMouseUp = async () => {
  stopListening();
  const state = drag.value;
  drag.value = null;
  if (!state?.active || !state.over) return;
  const change = quadrantChange(state.task, state.over);
  if (!change) return;
  try {
    await api.setTaskQuadrant(state.task.id, change.priority, change.urgent);
  } catch (error) {
    alert(`调整失败：${errorMessage(error)}`);
  }
  await refreshAll();
};

const startDrag = (event: MouseEvent, task: Task) => {
  if (event.button !== 0) return;
  const from = (event.currentTarget as HTMLElement).closest<HTMLElement>("[data-quadrant]")?.dataset.quadrant as QuadrantKey;
  drag.value = {
    task,
    from,
    startX: event.clientX,
    startY: event.clientY,
    x: event.clientX,
    y: event.clientY,
    active: false,
    over: from,
  };
  window.addEventListener("mousemove", onMouseMove);
  window.addEventListener("mouseup", onMouseUp);
};

onBeforeUnmount(stopListening);
</script>

<style scoped>
.quadrant-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.quadrant-grid {
  flex: 1;
  min-height: 0;
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  grid-template-rows: repeat(2, minmax(220px, 1fr));
  gap: 12px;
}

.quadrant-grid.is-dragging {
  cursor: grabbing;
  user-select: none;
}

.quadrant-card {
  --quadrant-accent: var(--primary);
  --quadrant-soft: var(--primary-soft);
  display: flex;
  flex-direction: column;
  min-height: 0;
  border: 1px solid var(--border);
  border-top: 3px solid var(--quadrant-accent);
  border-radius: var(--radius);
  background: var(--bg-surface);
  box-shadow: var(--shadow-soft);
  transition: border-color 0.15s ease, background 0.15s ease;
}

.quadrant-card.is-do {
  --quadrant-accent: var(--danger);
  --quadrant-soft: var(--danger-soft);
}

.quadrant-card.is-plan {
  --quadrant-accent: var(--primary);
  --quadrant-soft: var(--primary-soft);
}

.quadrant-card.is-delegate {
  --quadrant-accent: var(--warning);
  --quadrant-soft: var(--warning-soft);
}

.quadrant-card.is-later {
  --quadrant-accent: var(--text-faint);
  --quadrant-soft: var(--bg-muted);
}

.quadrant-card.is-drop-target {
  border-color: var(--quadrant-accent);
  background: var(--quadrant-soft);
}

.quadrant-header {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 14px 8px;
}

.quadrant-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--quadrant-accent);
  flex: none;
}

.quadrant-title {
  font-size: var(--font-title);
  font-weight: var(--weight-semibold);
  color: var(--text-title);
}

.quadrant-hint {
  font-size: var(--font-meta);
  color: var(--text-faint);
}

.quadrant-count {
  margin-left: auto;
  min-width: 22px;
  padding: 0 7px;
  border-radius: 999px;
  background: var(--quadrant-soft);
  color: var(--text-base);
  font-size: var(--font-meta);
  line-height: 20px;
  text-align: center;
}

.quadrant-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  padding: 0 8px;
}

.quadrant-item {
  display: flex;
  align-items: flex-start;
  gap: 8px;
  padding: 7px 8px;
  border-radius: var(--radius-sm);
  cursor: grab;
  transition: background 0.12s ease;
}

.quadrant-item:hover {
  background: var(--bg-hover);
}

.quadrant-item.is-drag-source {
  opacity: 0.4;
}

.quadrant-item .check-round {
  margin-top: 2px;
  flex: none;
}

.quadrant-item-body {
  display: flex;
  flex-direction: column;
  gap: 3px;
  min-width: 0;
}

.quadrant-item-title {
  color: var(--text-base);
  font-size: var(--font-body);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.quadrant-item-meta {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.quadrant-item-meta:empty {
  display: none;
}

.quadrant-focus {
  font-size: var(--font-meta);
  color: var(--text-muted);
}

.quadrant-empty {
  padding: 18px 8px;
  color: var(--text-faint);
  font-size: var(--font-meta);
  text-align: center;
}

.quadrant-add {
  padding: 8px;
  border-top: 1px solid var(--border);
}

.quadrant-add .input {
  width: 100%;
}

.quadrant-ghost {
  position: fixed;
  z-index: 1000;
  max-width: 260px;
  padding: 6px 12px;
  border: 1px solid var(--primary-border);
  border-radius: var(--radius-sm);
  background: var(--bg-elevated);
  box-shadow: var(--shadow-float);
  color: var(--text-title);
  font-size: var(--font-body);
  pointer-events: none;
  transform: translate(12px, 8px);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 980px) {
  .quadrant-grid {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: none;
  }

  .quadrant-card {
    min-height: 220px;
  }
}
</style>
