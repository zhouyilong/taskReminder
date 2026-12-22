<template>
  <div class="tab-panel focus-panel">
    <div class="section-heading">
      <div class="section-title">专注</div>
      <span class="section-meta">今天 {{ summary.todayPomodoros }} 个番茄 · 已专注 {{ formatFocusDuration(summary.todaySeconds) }}</span>
    </div>

    <div v-if="!sessionsSyncable" class="cloud-banner is-warning focus-banner">
      云端服务端尚未升级到 v3.2.2，计时记录暂存在本机，服务端升级后会自动同步。
    </div>

    <div class="focus-layout">
      <section class="focus-timer-card" :class="`is-${phase}`">
        <div class="focus-ring">
          <svg viewBox="0 0 120 120" aria-hidden="true">
            <circle class="focus-ring-track" cx="60" cy="60" r="52" />
            <circle
              class="focus-ring-bar"
              cx="60"
              cy="60"
              r="52"
              :stroke-dasharray="RING_LENGTH"
              :stroke-dashoffset="RING_LENGTH * (1 - progress)"
            />
          </svg>
          <div class="focus-ring-center">
            <span class="focus-phase">{{ phaseText }}</span>
            <span class="focus-time" role="timer">{{ timerText }}</span>
            <span v-if="snapshot?.state.cycleCount && phase !== 'stopwatch'" class="focus-cycle">
              本轮第 {{ cycleLabel }} 个番茄
            </span>
          </div>
        </div>

        <div v-if="isActive" class="focus-current-task" :title="snapshot?.state.description">
          {{ snapshot?.state.description || "未关联任务" }}
        </div>

        <template v-if="!isActive">
          <div class="segmented focus-mode" role="radiogroup" aria-label="计时方式">
            <button
              v-for="option in MODE_OPTIONS"
              :key="option.value"
              type="button"
              role="radio"
              class="segmented-item"
              :class="{ active: mode === option.value }"
              :aria-checked="mode === option.value"
              @click="mode = option.value"
            >
              {{ option.label }}
            </button>
          </div>
          <select class="select focus-task-select" v-model="selectedTaskId" title="关联待办">
            <option value="">不关联待办</option>
            <option v-for="task in tasks" :key="task.id" :value="task.id">{{ task.description }}</option>
          </select>
          <input
            v-if="!selectedTaskId"
            class="input focus-note"
            v-model="note"
            maxlength="80"
            placeholder="这段时间做什么（可选）"
          />
        </template>

        <div class="focus-actions">
          <button v-if="!isActive" class="button" type="button" @click="handleStart">
            {{ mode === "pomodoro" ? `开始专注 ${prefs.focusMinutes} 分钟` : "开始计时" }}
          </button>
          <template v-else>
            <button v-if="status === 'running'" class="button" type="button" @click="pause">暂停</button>
            <button v-else class="button" type="button" @click="resume">{{ resumeLabel }}</button>
            <button v-if="isBreakPhase(phase)" class="button secondary" type="button" @click="skipBreak">跳过休息</button>
            <button class="button secondary" type="button" :title="stopHint" @click="stop">
              {{ phase === "stopwatch" ? "停止并记录" : "结束" }}
            </button>
          </template>
        </div>
        <p class="field-hint focus-hint">{{ footerHint }}</p>
      </section>

      <section class="focus-side">
        <div class="stat-row">
          <div class="stat-tile">
            <span class="stat-label">今日专注（{{ todayTile.unit }}）</span>
            <span class="stat-value">{{ todayTile.value }}</span>
          </div>
          <div class="stat-tile">
            <span class="stat-label">今日番茄</span>
            <span class="stat-value">{{ summary.todayPomodoros }}</span>
          </div>
          <div class="stat-tile">
            <span class="stat-label">本周专注（{{ weekTile.unit }}）</span>
            <span class="stat-value">{{ weekTile.value }}</span>
          </div>
        </div>

        <div class="stats-card focus-week">
          <div class="focus-card-title">本周每天</div>
          <div class="focus-week-bars">
            <div v-for="(day, index) in summary.weekDays" :key="day.date" class="focus-week-day" :title="`${day.date} · ${formatFocusDuration(day.seconds)}`">
              <span class="focus-week-bar" :style="{ height: `${barHeight(day.seconds)}%` }"></span>
              <span class="focus-week-label" :class="{ 'is-today': day.date === todayKey }">{{ WEEK_LABELS[index] }}</span>
            </div>
          </div>
          <div v-if="summary.weekRanks.length" class="focus-ranks">
            <div v-for="rank in summary.weekRanks.slice(0, 5)" :key="rank.taskId" class="focus-rank">
              <span class="focus-rank-title" :title="rank.description">{{ rank.description }}</span>
              <span class="cell-muted">{{ rank.count }} 次 · {{ formatFocusDuration(rank.seconds) }}</span>
            </div>
          </div>
        </div>

        <details class="stats-card focus-settings">
          <summary class="focus-card-title">番茄钟与休息提醒设置</summary>
          <div class="form-row compact">
            <label>专注</label>
            <input class="input focus-number" type="number" min="1" max="180" v-model.number="prefsDraft.focusMinutes" @change="savePrefsDraft" />
            <span class="field-unit">分钟</span>
            <label>短休息</label>
            <input class="input focus-number" type="number" min="1" max="60" v-model.number="prefsDraft.shortBreakMinutes" @change="savePrefsDraft" />
            <span class="field-unit">分钟</span>
          </div>
          <div class="form-row compact">
            <label>长休息</label>
            <input class="input focus-number" type="number" min="1" max="120" v-model.number="prefsDraft.longBreakMinutes" @change="savePrefsDraft" />
            <span class="field-unit">分钟</span>
            <label>每</label>
            <input class="input focus-number" type="number" min="2" max="12" v-model.number="prefsDraft.longBreakEvery" @change="savePrefsDraft" />
            <span class="field-unit">个番茄后长休息</span>
          </div>
          <div class="form-row compact">
            <label><input type="checkbox" v-model="prefsDraft.autoStartBreak" @change="savePrefsDraft" /> 自动开始休息</label>
            <label><input type="checkbox" v-model="prefsDraft.autoStartFocus" @change="savePrefsDraft" /> 自动开始下一个番茄</label>
          </div>
          <div class="form-row compact">
            <label>正计时连续</label>
            <select class="select" v-model.number="prefsDraft.restReminderMinutes" @change="savePrefsDraft">
              <option v-for="option in REST_REMINDER_OPTIONS" :key="option" :value="option">
                {{ option ? `${option} 分钟` : "不提醒" }}
              </option>
            </select>
            <span class="field-unit">提醒休息</span>
          </div>
          <div class="form-row compact">
            <label title="与设置中的全屏提醒效果一致；关闭全屏效果时不播放">
              <input type="checkbox" v-model="prefsDraft.breakEffect" @change="savePrefsDraft" /> 全屏提示“该休息了”
            </label>
            <label><input type="checkbox" v-model="prefsDraft.notify" @change="savePrefsDraft" /> 系统通知与提示音</label>
          </div>
        </details>
      </section>
    </div>

    <div class="table-card focus-history">
      <div class="table-scroll">
        <table class="table">
          <thead>
            <tr>
              <th>开始</th>
              <th>内容</th>
              <th>方式</th>
              <th>时长</th>
              <th class="actions-col"></th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="session in recentSessions" :key="session.id">
              <td class="cell-time">{{ formatDateTime(session.startedAt) }}</td>
              <td class="cell-title" :title="sessionTitle(session)">{{ sessionTitle(session) }}</td>
              <td>
                <span class="status-pill" :class="session.kind === 'POMODORO' && !session.completed ? 'action-snoozed' : 'action-completed'">
                  {{ sessionKindLabel(session) }}
                </span>
              </td>
              <td class="cell-muted">{{ formatFocusDuration(session.durationSeconds) }}</td>
              <td class="actions-col">
                <button class="button secondary compact-btn" type="button" @click="confirmDeleteSession(session)">删除</button>
              </td>
            </tr>
            <tr v-if="!recentSessions.length" class="table-empty-row">
              <td colspan="5">
                <div class="table-empty">
                  <span class="table-empty-title">还没有计时记录</span>
                  <span class="table-empty-hint">开始一个番茄，或在待办上右键“开始专注”</span>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import { api } from "../api";
import { SYNC_FEATURE_TIME_SESSIONS } from "../cloudMode";
import {
  PHASE_LABELS,
  REST_REMINDER_OPTIONS,
  focusTileValue,
  formatFocusDuration,
  formatTimer,
  isBreakPhase,
  summarizeFocus,
} from "../focus";
import { dateKey, errorMessage, formatDateTime } from "../format";
import type { FocusMode, FocusPrefs, TimeSession } from "../types";
import { useAppData } from "../composables/useAppData";
import { useCloud } from "../composables/useCloud";
import { useDialogs } from "../composables/useDialogs";
import { useFocus } from "../composables/useFocus";
import { useNow } from "../composables/useNow";

const RING_LENGTH = 2 * Math.PI * 52;
const WEEK_LABELS = ["一", "二", "三", "四", "五", "六", "日"];
const MODE_OPTIONS: Array<{ value: FocusMode; label: string }> = [
  { value: "pomodoro", label: "番茄钟" },
  { value: "stopwatch", label: "正计时" },
];

const { tasks, timeSessions, refreshAll } = useAppData();
const { canUseSyncFeature } = useCloud();
const { confirmAction } = useDialogs();
const { snapshot, elapsed, remaining, progress, status, phase, isActive, start, pause, resume, stop, skipBreak, savePrefs } =
  useFocus();
const now = useNow();

const sessionsSyncable = computed(() => canUseSyncFeature(SYNC_FEATURE_TIME_SESSIONS));
const todayKey = computed(() => dateKey(now.value));

const DEFAULT_PREFS: FocusPrefs = {
  focusMinutes: 25,
  shortBreakMinutes: 5,
  longBreakMinutes: 15,
  longBreakEvery: 4,
  autoStartBreak: true,
  autoStartFocus: false,
  restReminderMinutes: 60,
  breakEffect: true,
  notify: true,
};
const prefs = computed<FocusPrefs>(() => snapshot.value?.prefs ?? DEFAULT_PREFS);
const prefsDraft = reactive<FocusPrefs>({ ...DEFAULT_PREFS });
watch(prefs, value => Object.assign(prefsDraft, value), { immediate: true });
const savePrefsDraft = () => savePrefs({ ...prefsDraft });

const mode = ref<FocusMode>("pomodoro");
const selectedTaskId = ref("");
const note = ref("");

const handleStart = async () => {
  await start(mode.value, selectedTaskId.value || null, selectedTaskId.value ? "" : note.value);
  note.value = "";
};

const phaseText = computed(() => {
  if (status.value === "paused") return `${PHASE_LABELS[phase.value]} · 已暂停`;
  if (status.value === "waiting") return isBreakPhase(phase.value) ? "该休息了" : "准备下一个番茄";
  return PHASE_LABELS[phase.value];
});

const timerText = computed(() => {
  if (!isActive.value) {
    return mode.value === "pomodoro" ? formatTimer(prefs.value.focusMinutes * 60) : formatTimer(0);
  }
  return remaining.value === null ? formatTimer(elapsed.value) : formatTimer(remaining.value);
});

const cycleLabel = computed(() => {
  const state = snapshot.value?.state;
  if (!state) return 1;
  // 休息时显示刚完成的那一个，专注时显示正在进行的这一个。
  return isBreakPhase(state.phase) ? state.cycleCount : state.cycleCount + 1;
});

const resumeLabel = computed(() => {
  if (status.value === "paused") return "继续";
  return isBreakPhase(phase.value) ? "开始休息" : "开始专注";
});

const stopHint = computed(() =>
  phase.value === "focus" ? "专注满 1 分钟会记为未完成的番茄" : phase.value === "stopwatch" ? "满 1 分钟会记一条计时记录" : "结束这一轮番茄钟"
);

const footerHint = computed(() => {
  if (!isActive.value) {
    return mode.value === "pomodoro"
      ? `专注 ${prefs.value.focusMinutes} 分钟后休息 ${prefs.value.shortBreakMinutes} 分钟，每 ${prefs.value.longBreakEvery} 个番茄长休息一次`
      : prefs.value.restReminderMinutes
        ? `连续计时每满 ${prefs.value.restReminderMinutes} 分钟提醒你休息`
        : "停止时记一条计时记录";
  }
  return "关闭主窗口后仍会计时，到点会提醒你";
});

const summary = computed(() =>
  summarizeFocus(timeSessions.value, now.value, new Map(tasks.value.map(task => [task.id, task.description])))
);
const todayTile = computed(() => focusTileValue(summary.value.todaySeconds));
const weekTile = computed(() => focusTileValue(summary.value.weekSeconds));
const maxDaySeconds = computed(() => Math.max(1, ...summary.value.weekDays.map(day => day.seconds)));
const barHeight = (seconds: number) => (seconds ? Math.max(6, Math.round((seconds / maxDaySeconds.value) * 100)) : 0);

const recentSessions = computed(() => timeSessions.value.slice(0, 30));
const titles = computed(() => new Map(tasks.value.map(task => [task.id, task.description])));
const sessionTitle = (session: TimeSession) =>
  (session.taskId && titles.value.get(session.taskId)) || session.description || "未关联任务";
const sessionKindLabel = (session: TimeSession) => {
  if (session.kind === "STOPWATCH") return "正计时";
  if (session.kind === "POMODORO") return session.completed ? "番茄" : "未完成的番茄";
  return session.kind;
};

const confirmDeleteSession = (session: TimeSession) => {
  confirmAction({
    message: "确定要删除这条计时记录吗？",
    action: async () => {
      try {
        await api.deleteTimeSession(session.id);
      } catch (error) {
        alert(errorMessage(error));
      }
      await refreshAll();
    },
  });
};
</script>

<style scoped>
.focus-panel {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow-y: auto;
}

.focus-banner {
  margin-bottom: 12px;
}

.focus-layout {
  display: grid;
  grid-template-columns: minmax(260px, 340px) minmax(0, 1fr);
  gap: 14px;
  margin-bottom: 14px;
}

.focus-timer-card {
  --focus-accent: var(--primary);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 12px;
  padding: 18px 16px 12px;
  border: 1px solid var(--card-border);
  border-radius: var(--radius);
  background: var(--bg-surface);
  box-shadow: var(--shadow-soft);
}

.focus-timer-card.is-short_break,
.focus-timer-card.is-long_break {
  --focus-accent: var(--success);
}

.focus-timer-card.is-stopwatch {
  --focus-accent: var(--violet-text);
}

.focus-ring {
  position: relative;
  width: 200px;
  height: 200px;
}

.focus-ring svg {
  width: 100%;
  height: 100%;
  transform: rotate(-90deg);
}

.focus-ring-track {
  fill: none;
  stroke: var(--bg-muted);
  stroke-width: 7;
}

.focus-ring-bar {
  fill: none;
  stroke: var(--focus-accent);
  stroke-width: 7;
  stroke-linecap: round;
  transition: stroke-dashoffset 0.9s linear;
}

.focus-ring-center {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: 4px;
}

.focus-phase {
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.focus-time {
  color: var(--text-title);
  font-size: 40px;
  font-weight: var(--weight-semibold);
  font-variant-numeric: tabular-nums;
  letter-spacing: 1px;
}

.focus-cycle {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.focus-current-task {
  max-width: 100%;
  color: var(--text-base);
  font-weight: var(--weight-semibold);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.focus-task-select,
.focus-note {
  width: 100%;
}

.focus-actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: center;
  gap: 8px;
}

.focus-hint {
  margin: 0;
  text-align: center;
}

.focus-side {
  display: flex;
  flex-direction: column;
  gap: 12px;
  min-width: 0;
}

.focus-side .stat-row {
  grid-template-columns: repeat(3, minmax(0, 1fr));
  margin-bottom: 0;
}

.actions-col {
  width: 80px;
  text-align: right;
}

.focus-card-title {
  color: var(--text-title);
  font-weight: var(--weight-semibold);
  margin-bottom: 10px;
}

details.focus-settings > summary {
  cursor: pointer;
  margin-bottom: 0;
}

details.focus-settings[open] > summary {
  margin-bottom: 12px;
}

.focus-number {
  width: 72px;
}

.focus-week-bars {
  display: grid;
  grid-template-columns: repeat(7, 1fr);
  gap: 8px;
  height: 96px;
  align-items: end;
}

.focus-week-day {
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: flex-end;
  gap: 4px;
  height: 100%;
}

.focus-week-bar {
  width: 60%;
  max-width: 26px;
  border-radius: 4px 4px 2px 2px;
  background: var(--primary);
  opacity: 0.85;
}

.focus-week-label {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.focus-week-label.is-today {
  color: var(--primary-text);
  font-weight: var(--weight-semibold);
}

.focus-ranks {
  margin-top: 12px;
  border-top: 1px solid var(--border);
  padding-top: 8px;
}

.focus-rank {
  display: flex;
  justify-content: space-between;
  gap: 12px;
  padding: 4px 0;
  font-size: var(--font-body);
}

.focus-rank-title {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text-base);
}

.focus-history {
  flex: none;
  min-height: 200px;
}

@media (max-width: 980px) {
  .focus-layout {
    grid-template-columns: minmax(0, 1fr);
  }
}
</style>
