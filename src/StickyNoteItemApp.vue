<template>
  <div class="sticky-note-item-root" :style="rootStyle">
    <article v-if="note" class="paper-note paper-note-window" :inert="preparingUpdate">
      <!-- Invisible resize borders -->
      <div class="resize-edge resize-top" @mousedown.stop.prevent="startResize('North')"></div>
      <div class="resize-edge resize-right" @mousedown.stop.prevent="startResize('East')"></div>
      <div class="resize-edge resize-bottom" @mousedown.stop.prevent="startResize('South')"></div>
      <div class="resize-edge resize-left" @mousedown.stop.prevent="startResize('West')"></div>
      <div class="resize-edge resize-top-left" @mousedown.stop.prevent="startResize('NorthWest')"></div>
      <div class="resize-edge resize-top-right" @mousedown.stop.prevent="startResize('NorthEast')"></div>
      <div class="resize-edge resize-bottom-left" @mousedown.stop.prevent="startResize('SouthWest')"></div>
      <div class="resize-edge resize-bottom-right" @mousedown.stop.prevent="startResize('SouthEast')"></div>

      <header
        class="paper-note-header"
        data-tauri-drag-region
        :class="{ 'paper-note-header-pinned': isPinned }"
      >
        <div class="paper-note-heading" data-tauri-drag-region>
        <!-- 优先级与加急（v3.2.7，只有待办便签） -->
        <div v-if="!note.isNote" class="paper-note-priority" @mousedown.stop @dblclick.stop>
          <button
            class="paper-note-priority-trigger"
            :class="{ 'is-empty': !notePriority && !note.urgent }"
            type="button"
            :title="priorityTriggerTitle"
            :aria-label="priorityTriggerTitle"
            aria-haspopup="menu"
            :aria-expanded="priorityMenuOpen"
            @click.stop="togglePriorityMenu"
          >
            <span v-if="notePriority" class="paper-note-priority-chip" :class="`is-p${notePriority}`">{{ priorityLabel(notePriority) }}</span>
            <span v-if="note.urgent" class="paper-note-urgent-chip">急</span>
            <svg v-if="!notePriority && !note.urgent" viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="2" stroke-linecap="round">
              <line x1="6" y1="18" x2="6" y2="14"></line>
              <line x1="12" y1="18" x2="12" y2="10"></line>
              <line x1="18" y1="18" x2="18" y2="6"></line>
            </svg>
          </button>
          <div v-if="priorityMenuOpen" class="paper-note-priority-menu" role="menu" @keydown.esc.stop="priorityMenuOpen = false">
            <span class="paper-note-priority-label">优先级</span>
            <div class="paper-note-priority-choices">
              <button
                v-for="value in STICKY_PRIORITY_CHOICES"
                :key="value"
                class="paper-note-priority-choice"
                :class="[`is-p${value}`, { active: notePriority === value }]"
                type="button"
                role="menuitemradio"
                :aria-checked="notePriority === value"
                @click.stop="chooseNotePriority(value)"
              >
                {{ priorityLabel(value) }}
              </button>
            </div>
            <button
              class="paper-note-urgent-switch"
              :class="{ active: note.urgent }"
              type="button"
              role="menuitemcheckbox"
              :aria-checked="Boolean(note.urgent)"
              @click.stop="toggleNoteUrgent"
            >
              <span class="paper-note-urgent-switch-box" aria-hidden="true"></span>
              加急
            </button>
          </div>
        </div>
        <span class="paper-note-title-field" :data-value="note.title || '便签标题'">
          <input
            ref="titleInputRef"
            v-model="note.title"
            class="paper-note-title-input"
            type="text"
            placeholder="便签标题"
            :title="note.title && note.title.trim() ? note.title : '便签'"
            @mousedown.stop="handleTitleMouseDown"
            @keydown="handleTitleKeydown"
            @blur="handleTitleBlur"
            @input="handleTitleInput"
          />
        </span>
        </div>
        <div class="paper-note-actions">
          <button
            class="paper-note-action copy"
            :class="{ 'is-copied': copyState === 'copied', 'is-failed': copyState === 'failed' }"
            type="button"
            :title="copyTitle"
            :aria-label="copyTitle"
            @mousedown.stop.prevent
            @click.stop="copyNote"
          >
            <svg v-if="copyState === 'copied'" viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12"></polyline>
            </svg>
            <svg v-else viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <rect x="9" y="9" width="11" height="11" rx="2"></rect>
              <path d="M5 15V6a2 2 0 0 1 2-2h9"></path>
            </svg>
          </button>
          <button
            class="paper-note-action pin"
            :class="{ active: isPinned }"
            type="button"
            :title="isPinned ? '取消锚定（取消置顶）' : '锚定便签（置顶，仍可拖动）'"
            @mousedown.stop.prevent
            @click.stop="handleTogglePin"
          >
            <svg
              viewBox="0 0 1024 1024"
              aria-hidden="true"
              class="pin-icon-pencil"
            >
              <path
                d="M628.992 46.208a32 32 0 0 1 22.656 9.344l316.8 316.8a32 32 0 0 1 0 45.248c-30.72 30.72-68.608 37.632-96.192 37.632-11.328 0-21.44-1.152-29.44-2.496l-200.576 200.576a379.328 379.328 0 0 1 10.24 64.832c2.944 44.928-2.048 107.968-46.08 152a32 32 0 0 1-45.248 0l-181.056-180.992-203.648 203.648c-12.48 12.48-78.016 57.728-90.496 45.248-12.48-12.48 32.768-78.08 45.248-90.496l203.648-203.648-180.992-181.056a32 32 0 0 1 0-45.248c44.032-44.032 107.072-49.088 152-46.08a379.008 379.008 0 0 1 64.832 10.24l200.576-200.512a177.408 177.408 0 0 1-2.56-29.504c0-27.52 6.912-65.408 37.696-96.192a32 32 0 0 1 22.592-9.344z m7.808 135.168v-0.128 0.128z m0-0.128v0.128a32 32 0 0 1-7.808 32.64L402.752 440.192a32 32 0 0 1-32.704 7.68H369.92l-0.896-0.256a288.448 288.448 0 0 0-18.432-4.864 315.008 315.008 0 0 0-48.96-7.424c-27.008-1.792-53.504 0.512-75.2 9.6l352.64 352.576c9.024-21.76 11.328-48.192 9.536-75.2a315.136 315.136 0 0 0-12.288-67.456l-0.256-0.832v-0.064a32 32 0 0 1 7.68-32.768l226.304-226.24a32 32 0 0 1 34.048-7.36l6.144 1.408c5.568 1.088 13.312 2.176 22.016 2.176 7.296 0 14.72-0.704 21.952-2.56L635.328 129.792c-1.856 7.232-2.56 14.72-2.56 21.952a113.856 113.856 0 0 0 3.968 29.44z"
                fill="currentColor"
              ></path>
            </svg>
          </button>
          <button
            class="paper-note-action note-kind"
            :class="{ active: note.isNote }"
            type="button"
            :title="noteKindTitle"
            :aria-label="noteKindTitle"
            :aria-pressed="Boolean(note.isNote)"
            @mousedown.stop.prevent
            @click.stop="toggleNoteKind"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <line x1="9" y1="7" x2="19" y2="7"></line>
              <line x1="9" y1="12" x2="19" y2="12"></line>
              <line x1="9" y1="17" x2="19" y2="17"></line>
              <circle cx="5" cy="7" r="0.6" fill="currentColor"></circle>
              <circle cx="5" cy="12" r="0.6" fill="currentColor"></circle>
              <circle cx="5" cy="17" r="0.6" fill="currentColor"></circle>
              <line v-if="note.isNote" x1="3" y1="3" x2="21" y2="21"></line>
            </svg>
          </button>
          <button
            class="paper-note-action"
            type="button"
            title="新增便签"
            @mousedown.stop.prevent
            @click.stop="createSiblingNote"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <line x1="12" y1="5" x2="12" y2="19"></line>
              <line x1="5" y1="12" x2="19" y2="12"></line>
            </svg>
          </button>
          <button
            class="paper-note-action complete"
            type="button"
            title="标记完成并关闭"
            @mousedown.stop.prevent
            @click.stop="completeAndCloseNote"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12"></polyline>
            </svg>
          </button>
          <button
            class="paper-note-close"
            type="button"
            title="关闭"
            @mousedown.stop.prevent
            @click.stop="closeNote"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <line x1="18" y1="6" x2="6" y2="18"></line>
              <line x1="6" y1="6" x2="18" y2="18"></line>
            </svg>
          </button>
        </div>
      </header>
      <MarkdownNoteEditor
        ref="editorRef"
        v-model="note.content"
        class="paper-note-editor paper-note-editor-host"
        variant="ghost"
        :theme="editorTheme"
        placeholder="在这里写下便签内容..."
        move-struck-lines
        @update:modelValue="handleContentInput"
        @text-selection-change="hasTextSelection = $event"
      />
      <footer class="paper-note-footer">
        <div v-if="checklist" class="paper-note-progress" aria-hidden="true">
          <span class="paper-note-progress-fill" :style="{ width: `${(checklist.done / checklist.total) * 100}%` }"></span>
        </div>
        <div class="paper-note-format-actions">
          <div class="paper-note-color">
            <button
              class="paper-note-color-trigger"
              type="button"
              title="便签颜色"
              @mousedown.stop
              @click.stop="togglePaperColorMenu"
            >
              <span class="sticky-color-dot" :class="dotClass(note.color)"></span>
            </button>
            <div v-if="colorMenuOpen" class="paper-note-color-menu" role="menu" @mousedown.stop>
              <button
                v-for="option in STICKY_COLOR_OPTIONS"
                :key="option.value"
                class="paper-note-color-option"
                :class="{ active: resolveStickyColor(note.color) === option.value }"
                type="button"
                :title="option.label"
                @click.stop="chooseColor(option.value)"
              >
                <span class="sticky-color-dot" :class="dotClass(option.value)"></span>
              </button>
            </div>
          </div>
          <div @keydown.esc.stop="closeTextColorMenu">
            <button
              ref="textColorTrigger"
              class="paper-note-color-trigger paper-note-text-color-trigger"
              type="button"
              title="文字颜色"
              aria-label="文字颜色"
              :aria-expanded="textColorMenuOpen"
              :disabled="!hasTextSelection"
              @mousedown.stop.prevent
              @click.stop="toggleTextColorMenu"
            >A</button>
            <div
              v-if="textColorMenuOpen"
              ref="textColorPalette"
              class="paper-note-color-menu"
              role="group"
              aria-label="文字颜色选项"
              @mousedown.stop.prevent
            >
              <button class="paper-note-color-option" type="button" title="默认文字颜色" aria-label="默认文字颜色" @click="chooseTextColor(null)">
                <span class="paper-note-text-color-swatch" aria-hidden="true">A</span>
              </button>
              <button
                v-for="option in NOTE_TEXT_COLORS"
                :key="option.value"
                class="paper-note-color-option"
                type="button"
                :title="option.label"
                :aria-label="option.label"
                @click="chooseTextColor(option.value)"
              >
                <span class="paper-note-text-color-swatch" :data-note-color="option.value" aria-hidden="true">A</span>
              </button>
            </div>
          </div>
        </div>
        <!-- 全部勾完时页脚放“标记完成”，创建时间让出位置。 -->
        <span v-if="!checklistDone" class="paper-note-time">{{ formattedCreatedAt }}</span>
        <span
          v-if="checklist"
          class="paper-note-progress-text"
          :title="`清单已完成 ${checklist.done} / ${checklist.total} 项`"
        >{{ checklist.done }}/{{ checklist.total }}</span>
        <div class="paper-note-footer-right">
          <button
            v-if="checklistDone"
            class="paper-note-done-button"
            type="button"
            title="清单已全部勾完，标记待办完成并关闭便签"
            @mousedown.stop.prevent
            @click.stop="completeAndCloseNote"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12"></polyline>
            </svg>
            标记完成
          </button>
          <span class="paper-note-save-hint">
            <template v-if="saveCountdownSeconds > 0">
              <span class="paper-note-save-countdown">{{ saveCountdownSeconds }}</span>秒后保存
            </template>
            <template v-else-if="saveHint">{{ saveHint }}</template>
          </span>
          <div v-if="note.dueAt" class="paper-note-reminder paper-note-due">
            <DateTimeInput type="datetime-local" label="截止时间" :model-value="dueInputValue"
              @update:model-value="value => saveDueTime(fromDatetimeLocal(value))" v-slot="{ toggle, open }">
              <button
                class="paper-note-reminder-trigger paper-note-due-trigger"
                :class="{ 'is-overdue': duePhase === 'past' }"
                type="button"
                :title="dueTitle"
                @mousedown.stop
                aria-haspopup="dialog"
                :aria-expanded="open"
                @click.stop="toggle"
              >
                <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <path d="M5 21V4"></path>
                  <path d="M5 4h11l-2 4 2 4H5"></path>
                </svg>
                <span>截止 {{ dueLabel }}</span>
              </button>
            </DateTimeInput>
            <button
              class="paper-note-reminder-clear"
              type="button"
              title="清除截止时间"
              @mousedown.stop
              @click.stop="saveDueTime(null)"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round">
                <line x1="18" y1="6" x2="6" y2="18"></line>
                <line x1="6" y1="6" x2="18" y2="18"></line>
              </svg>
            </button>
          </div>
          <div class="paper-note-reminder">
            <DateTimeInput type="datetime-local" label="提醒时间" :model-value="reminderInputValue"
              @update:model-value="value => saveReminderTime(fromDatetimeLocal(value))" v-slot="{ toggle, open }">
              <button
                class="paper-note-reminder-trigger"
                :class="{
                  'is-upcoming': reminderPhase === 'upcoming',
                  'is-past': reminderPhase === 'past'
                }"
                type="button"
                :title="reminderTitle"
                @mousedown.stop
                aria-haspopup="dialog"
                :aria-expanded="open"
                @click.stop="toggle"
              >
                <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
                  <circle cx="12" cy="12" r="8"></circle>
                  <polyline points="12 8 12 12 15 14"></polyline>
                </svg>
                <span>{{ reminderLabel }}</span>
              </button>
            </DateTimeInput>
            <button
              v-if="note.reminderTime"
              class="paper-note-reminder-clear"
              type="button"
              title="清除提醒"
              @mousedown.stop
              @click.stop="clearReminder"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round">
                <line x1="18" y1="6" x2="6" y2="18"></line>
                <line x1="6" y1="6" x2="18" y2="18"></line>
              </svg>
            </button>
          </div>
        </div>
      </footer>
    </article>
    <div v-else class="sticky-item-loading">载入便签...</div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import MarkdownNoteEditor from "./components/MarkdownNoteEditor.vue";
import { safeStorage } from "./safeStorage";
import { api } from "./api";
import DateTimeInput from "./components/DateTimeInput.vue";
import { checklistProgress, markdownToCopyText } from "./markdown";
import { NOTE_TEXT_COLORS, type NoteTextColor } from "./noteTextColor";
import { copyText } from "./clipboard";
import { STICKY_PRIORITY_CHOICES, priorityLabel } from "./tasks";
import type { AppSettings, StickyNote, UiStatePayload } from "./types";
import { STICKY_COLOR_OPTIONS, resolveStickyColor, stickyColorClass, stickyDotClass as dotClass } from "./stickies";
import { caretIndexAt, exceedsDragThreshold } from "./stickyTitleDrag";

// @tauri-apps/api 未导出该类型，这里按 startResizeDragging 的参数定义同名联合类型。
type ResizeDirection =
  | "East"
  | "North"
  | "NorthEast"
  | "NorthWest"
  | "South"
  | "SouthEast"
  | "SouthWest"
  | "West";

type StickyNoteHostWindow = Window & {
  __TASKREMINDER_STICKY_NOTE?: StickyNote;
};

const readInjectedStickyNote = (): StickyNote | null => {
  const candidate = (window as StickyNoteHostWindow).__TASKREMINDER_STICKY_NOTE;
  if (!candidate || typeof candidate !== "object" || !candidate.taskId) {
    return null;
  }
  return candidate;
};

const noteIdFromLocation = (): string | null => {
  try {
    const fromQuery = new URLSearchParams(window.location.search).get("noteId");
    if (fromQuery && fromQuery.trim()) {
      return fromQuery.trim();
    }
  } catch {
    // ignore malformed search strings
  }
  return null;
};

const note = ref<StickyNote | null>(readInjectedStickyNote());
const saveHint = ref("");
const saveCountdownSeconds = ref(0);
const isPinned = ref(false);
const editorTheme = ref<"light" | "dark">(safeStorage.getItem("appTheme") === "light" ? "light" : "dark");
const windowRef = getCurrentWindow();
const refreshEventName = `sticky-note-item-refresh-${windowRef.label.replace(/^sticky-note-item-/, "")}`;
const AUTO_SAVE_IDLE_MS = 5000;
const AUTO_SAVE_IDLE_SECONDS = AUTO_SAVE_IDLE_MS / 1000;
let saveTimer = 0;
let saveCountdownTimer = 0;
let lastSavedTitle = "";
let lastSavedContent = "";
const MIN_STICKY_OPACITY = 0.35;
const MAX_STICKY_OPACITY = 1;
const DEFAULT_STICKY_OPACITY = 0.95;
const MIN_UI_SCALE = 0.8;
const MAX_UI_SCALE = 1.2;
const DEFAULT_UI_SCALE = 1;
const MIN_WINDOW_OPACITY = 0.3;
const MAX_WINDOW_OPACITY = 1.0;
const DEFAULT_WINDOW_OPACITY = 1.0;
let storageHandler: ((event: StorageEvent) => void) | null = null;
const preparingUpdate = ref(false);
let unlistenPrepareQuit: UnlistenFn | null = null;
let unlistenUpdaterStatus: UnlistenFn | null = null;
let unlistenRefresh: UnlistenFn | null = null;
let unlistenSettingsUpdated: UnlistenFn | null = null;
let unlistenSettingsUpdatedGeneric: UnlistenFn | null = null;
let unlistenUiStateChanged: UnlistenFn | null = null;
let unlistenUiStateChangedWindow: UnlistenFn | null = null;
let unlistenThemeChangedLegacy: UnlistenFn | null = null;
let unlistenScaleChangedLegacy: UnlistenFn | null = null;
let unlistenWindowOpacityChangedLegacy: UnlistenFn | null = null;
let unlistenReminderUpdated: UnlistenFn | null = null;
let unlistenColorUpdated: UnlistenFn | null = null;
let unlistenNoteChanged: UnlistenFn | null = null;

// 便签颜色（v2.1）：在 html/body 上加 sticky-color-<颜色>，覆盖纸面颜色令牌（Linux 不透明窗口的底色也随之改变）。
const colorMenuOpen = ref(false);
const hasTextSelection = ref(false);
const textColorMenuOpen = ref(false);
const textColorTrigger = ref<HTMLButtonElement | null>(null);
const textColorPalette = ref<HTMLDivElement | null>(null);

// 优先级与加急（v3.2.7）：标题前的标记，点击弹出“高 / 中 / 低 / 无”与加急开关；只有待办便签显示。
const priorityMenuOpen = ref(false);
const notePriority = computed(() => Math.min(3, Math.max(0, note.value?.priority ?? 0)));
const priorityTriggerTitle = computed(() => {
  const parts: string[] = [];
  if (notePriority.value) parts.push(`优先级：${priorityLabel(notePriority.value)}`);
  if (note.value?.urgent) parts.push("加急");
  return parts.length ? `${parts.join(" · ")}（点击修改）` : "设置优先级与加急";
});

const togglePriorityMenu = () => {
  colorMenuOpen.value = false;
  textColorMenuOpen.value = false;
  priorityMenuOpen.value = !priorityMenuOpen.value;
};

const chooseNotePriority = async (priority: number) => {
  priorityMenuOpen.value = false;
  const current = note.value;
  if (!current || notePriority.value === priority) return;
  const previous = current.priority ?? 0;
  note.value = { ...current, priority };
  try {
    await api.setTaskPriority(current.taskId, priority);
  } catch (error) {
    console.warn("[sticky-note-item] 修改优先级失败", error);
    if (note.value?.taskId === current.taskId) note.value = { ...note.value, priority: previous };
  }
};

const toggleNoteUrgent = async () => {
  const current = note.value;
  if (!current) return;
  const urgent = !current.urgent;
  note.value = { ...current, urgent };
  try {
    await api.setTaskUrgent(current.taskId, urgent);
  } catch (error) {
    console.warn("[sticky-note-item] 修改加急失败", error);
    if (note.value?.taskId === current.taskId) note.value = { ...note.value, urgent: !urgent };
  }
};

const togglePaperColorMenu = () => {
  priorityMenuOpen.value = false;
  textColorMenuOpen.value = false;
  colorMenuOpen.value = !colorMenuOpen.value;
};

const toggleTextColorMenu = async (event: MouseEvent) => {
  colorMenuOpen.value = false;
  textColorMenuOpen.value = !textColorMenuOpen.value;
  if (event.detail === 0 && textColorMenuOpen.value) {
    await nextTick();
    textColorPalette.value?.querySelector("button")?.focus();
  }
};

const closeTextColorMenu = () => {
  if (!textColorMenuOpen.value) return;
  textColorMenuOpen.value = false;
  textColorTrigger.value?.focus();
};

const chooseTextColor = (color: NoteTextColor | null) => {
  textColorMenuOpen.value = false;
  editorRef.value?.setTextColor(color);
};

watch(hasTextSelection, value => {
  if (!value) textColorMenuOpen.value = false;
});
const applyColorClass = (color?: string | null) => {
  for (const element of [document.documentElement, document.body]) {
    for (const option of STICKY_COLOR_OPTIONS) {
      element.classList.remove(`sticky-color-${option.value}`);
    }
    element.classList.add(stickyColorClass(color));
  }
};
watch(() => note.value?.color, color => applyColorClass(color), { immediate: true });

const chooseColor = async (color: string) => {
  colorMenuOpen.value = false;
  if (!note.value || resolveStickyColor(note.value.color) === color) {
    return;
  }
  const previous = note.value.color ?? "";
  note.value = { ...note.value, color };
  try {
    await api.setStickyNoteColor(note.value.taskId, color);
  } catch (error) {
    console.warn("[sticky-note-item] 设置便签颜色失败", error);
    if (note.value) note.value = { ...note.value, color: previous };
  }
};

const closeColorMenu = () => {
  priorityMenuOpen.value = false;
  colorMenuOpen.value = false;
  textColorMenuOpen.value = false;
};

// 一键复制（v2.2.5）：复制正文（保留 Markdown 的列表与勾选项），正文为空时复制标题。
const editorRef = ref<InstanceType<typeof MarkdownNoteEditor> | null>(null);
const copyState = ref<"idle" | "copied" | "failed">("idle");
let copyStateTimer = 0;
const copyTitle = computed(() =>
  copyState.value === "copied" ? "已复制" : copyState.value === "failed" ? "复制失败" : "复制便签内容"
);
const copyNote = async () => {
  if (!note.value) return;
  editorRef.value?.flush();
  const text = markdownToCopyText(note.value.content) || (note.value.title ?? "").trim();
  const ok = text ? await copyText(text) : false;
  copyState.value = ok ? "copied" : "failed";
  window.clearTimeout(copyStateTimer);
  copyStateTimer = window.setTimeout(() => {
    copyState.value = "idle";
  }, 1600);
};

// 待办清单添加待办后打开便签（v2.2.5）：光标直接放进正文，方便补充内容。
// 新建的窗口由初始化脚本带上 __TASKREMINDER_FOCUS_EDITOR，已打开的窗口收到 focusEventName 事件。
const focusEventName = `sticky-note-item-focus-${windowRef.label.replace(/^sticky-note-item-/, "")}`;
let unlistenFocus: UnlistenFn | null = null;
const focusEditor = async () => {
  for (let i = 0; i < 40 && !editorRef.value; i += 1) {
    await new Promise(resolve => window.setTimeout(resolve, 50));
  }
  await editorRef.value?.focus();
};
let windowUiStateHandler: ((event: Event) => void) | null = null;
let stickyNoteHandler: ((event: Event) => void) | null = null;
let uiStatePollInterval: number = 0;
// Tracks last-applied state key for change detection in the poll loop.
let lastUiStateKey = "";

// 勾选清单进度（v2.1.1）：全部勾完时页脚出现“标记完成”，不自动完成。
const checklist = computed(() => checklistProgress(note.value?.content));
const checklistDone = computed(() => !!checklist.value && checklist.value.done === checklist.value.total);

const formattedCreatedAt = computed(() => {
  if (!note.value?.createdAt) return "";
  try {
    const date = new Date(note.value.createdAt);
    return date.toLocaleString("zh-CN", {
      month: "short",
      day: "numeric",
      hour: "2-digit",
      minute: "2-digit",
      hour12: false
    });
  } catch (e) {
    return "";
  }
});

const reminderClock = ref(Date.now());
let reminderSaveSeq = 0;
let reminderClockTimer = 0;

const toDatetimeLocal = (value?: string | null) => {
  if (!value) {
    return "";
  }
  return value.slice(0, 16);
};

const fromDatetimeLocal = (value: string) => {
  if (!value) {
    return null;
  }
  return value.length === 16 ? `${value}:00` : value;
};

const reminderInputValue = computed(() => toDatetimeLocal(note.value?.reminderTime));

const parsedReminder = computed(() => {
  const value = note.value?.reminderTime;
  if (!value) {
    return null;
  }
  const time = Date.parse(value);
  if (Number.isNaN(time)) {
    return null;
  }
  return new Date(time);
});

const reminderPhase = computed(() => {
  const date = parsedReminder.value;
  if (!date) {
    return "empty" as const;
  }
  return date.getTime() > reminderClock.value ? "upcoming" as const : "past" as const;
});

const parseNoteTime = (value?: string | null) => {
  if (!value) return null;
  const time = Date.parse(value);
  return Number.isNaN(time) ? null : new Date(time);
};

/** 今天只显示钟点，其他日子带月/日。 */
const shortTimeLabel = (date: Date) => {
  const now = new Date(reminderClock.value);
  const timeText = `${String(date.getHours()).padStart(2, "0")}:${String(date.getMinutes()).padStart(2, "0")}`;
  const sameDay =
    date.getFullYear() === now.getFullYear() && date.getMonth() === now.getMonth() && date.getDate() === now.getDate();
  return sameDay ? timeText : `${date.getMonth() + 1}/${date.getDate()} ${timeText}`;
};

// 截止时间（v3.2.5）：便签上看得到、改得了，避免“便签上没时间、集合里却显示逾期”。
const dueInputValue = computed(() => toDatetimeLocal(note.value?.dueAt));
const parsedDue = computed(() => parseNoteTime(note.value?.dueAt));
const duePhase = computed(() => {
  const date = parsedDue.value;
  if (!date) return "empty" as const;
  return date.getTime() > reminderClock.value ? ("upcoming" as const) : ("past" as const);
});
const dueLabel = computed(() => (parsedDue.value ? shortTimeLabel(parsedDue.value) : ""));
const dueTitle = computed(() => {
  const date = parsedDue.value;
  if (!date) return "截止时间";
  const text = date.toLocaleString("zh-CN", { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false });
  return duePhase.value === "past" ? `已逾期：${text} 截止（点击修改）` : `截止时间：${text}（点击修改）`;
});

let dueSaveSeq = 0;
const saveDueTime = async (dueAt: string | null) => {
  if (!note.value) return;
  const taskId = note.value.taskId;
  const previous = note.value.dueAt ?? null;
  if (previous === dueAt) return;
  const seq = ++dueSaveSeq;
  note.value = { ...note.value, dueAt };
  try {
    await api.updateStickyNoteDue({ taskId, dueAt });
  } catch (error) {
    if (seq === dueSaveSeq && note.value?.taskId === taskId) {
      note.value = { ...note.value, dueAt: previous };
    }
    alert(`设置截止时间失败：${error instanceof Error ? error.message : String(error)}`);
  }
};

// 记事便签（v3.2.5）：不进入便签集合与待办。
const noteKindTitle = computed(() =>
  note.value?.isNote ? "记事便签：点击加入便签集合（转为待办）" : "移出便签集合（转为记事，不再作为待办）"
);
const toggleNoteKind = async () => {
  if (!note.value) return;
  const taskId = note.value.taskId;
  const next = !note.value.isNote;
  note.value = { ...note.value, isNote: next };
  try {
    await api.setTaskNote(taskId, next);
  } catch (error) {
    if (note.value?.taskId === taskId) note.value = { ...note.value, isNote: !next };
    alert(`操作失败：${error instanceof Error ? error.message : String(error)}`);
  }
};

/** 其他窗口改了这张便签的类型、截止或提醒时：只同步这几项，不动正在编辑的标题与正文。 */
const syncNoteMeta = async (taskId: string) => {
  if (!note.value || note.value.taskId !== taskId) return;
  try {
    const fresh = await api.getStickyNote(taskId);
    if (!fresh || !note.value || note.value.taskId !== taskId) return;
    note.value = {
      ...note.value,
      isNote: fresh.isNote,
      dueAt: fresh.dueAt ?? null,
      reminderTime: fresh.reminderTime ?? null,
      priority: fresh.priority ?? 0,
      urgent: Boolean(fresh.urgent)
    };
  } catch (error) {
    console.warn("[sticky-note-item] 刷新便签信息失败", error);
  }
};

const reminderLabel = computed(() => {
  const date = parsedReminder.value;
  if (!date) {
    return "提醒";
  }
  const now = new Date(reminderClock.value);
  const hours = String(date.getHours()).padStart(2, "0");
  const minutes = String(date.getMinutes()).padStart(2, "0");
  const timeText = `${hours}:${minutes}`;
  const sameDay =
    date.getFullYear() === now.getFullYear() &&
    date.getMonth() === now.getMonth() &&
    date.getDate() === now.getDate();
  if (sameDay) {
    return timeText;
  }
  return `${date.getMonth() + 1}/${date.getDate()} ${timeText}`;
});

const reminderTitle = computed(() => {
  const date = parsedReminder.value;
  if (!date) {
    return "设置提醒时间";
  }
  const text = date.toLocaleString("zh-CN", {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hour12: false
  });
  return reminderPhase.value === "past" ? `提醒已过：${text}` : `提醒时间：${text}`;
});

const saveReminderTime = async (reminderTime: string | null) => {
  if (!note.value) {
    return;
  }
  const taskId = note.value.taskId;
  const previous = note.value.reminderTime ?? null;
  if ((previous ?? null) === (reminderTime ?? null)) {
    return;
  }
  const seq = ++reminderSaveSeq;
  note.value = { ...note.value, reminderTime };
  try {
    await api.updateStickyNoteReminder({ taskId, reminderTime });
  } catch (error) {
    if (seq === reminderSaveSeq && note.value?.taskId === taskId) {
      note.value = { ...note.value, reminderTime: previous };
    }
    const message = error instanceof Error ? error.message : String(error);
    alert(`设置提醒失败：${message}`);
  }
};

const clearReminder = () => {
  void saveReminderTime(null);
};

const applyTheme = (useLight: boolean) => {
  document.documentElement.classList.toggle("light-theme", useLight);
  document.body.classList.toggle("light-theme", useLight);
  editorTheme.value = useLight ? "light" : "dark";
};

const applyThemeFromStorage = () => {
  applyTheme(safeStorage.getItem("appTheme") === "light");
};

const normalizeStickyOpacity = (value: number) => {
  if (!Number.isFinite(value)) {
    return DEFAULT_STICKY_OPACITY;
  }
  return Math.min(MAX_STICKY_OPACITY, Math.max(MIN_STICKY_OPACITY, value));
};

const applyStickyOpacity = (value: number) => {
  const normalized = normalizeStickyOpacity(value);
  document.documentElement.style.setProperty("--sticky-note-opacity", normalized.toFixed(2));
};

const normalizeUiScale = (value: number): number => {
  if (!Number.isFinite(value)) return DEFAULT_UI_SCALE;
  return Math.min(MAX_UI_SCALE, Math.max(MIN_UI_SCALE, value));
};

const uiScale = ref(DEFAULT_UI_SCALE);

const applyUiScale = (value: number) => {
  uiScale.value = normalizeUiScale(value);
};

const rootStyle = computed(() => {
  const scale = uiScale.value || DEFAULT_UI_SCALE;
  return {
    width: "100%",
    height: "100%",
    "--sticky-ui-scale": `${scale}`,
    opacity: windowOpacity.value
  };
});

const normalizeWindowOpacity = (value: number): number => {
  if (!Number.isFinite(value)) return DEFAULT_WINDOW_OPACITY;
  return Math.min(MAX_WINDOW_OPACITY, Math.max(MIN_WINDOW_OPACITY, value));
};

const windowOpacity = ref(DEFAULT_WINDOW_OPACITY);

const applyWindowOpacity = (value: number) => {
  windowOpacity.value = normalizeWindowOpacity(value);
};

const normalizeTitle = (title: string) => {
  const resolved = title.trim();
  return resolved ? resolved : "便签";
};

if (note.value) {
  lastSavedTitle = normalizeTitle(note.value.title);
  lastSavedContent = note.value.content;
}

const syncPinnedState = async () => {
  try {
    isPinned.value = await api.getStickyNotePinnedByWindowLabel(windowRef.label);
  } catch (error) {
    console.warn("[sticky-note-item] 读取锚定状态失败", error);
    try {
      isPinned.value = await windowRef.isAlwaysOnTop();
    } catch {
      isPinned.value = false;
    }
  }
};

const runWindowAction = async (label: string, action: () => Promise<void>) => {
  try {
    await action();
    return true;
  } catch (error) {
    console.warn(`[sticky-note-item] ${label}失败`, error);
    return false;
  }
};

const togglePin = async () => {
  const nextPinned = !isPinned.value;
  if (nextPinned) {
    await runWindowAction("取消底层", () => windowRef.setAlwaysOnBottom(false));
    await runWindowAction("开启置顶", () => windowRef.setAlwaysOnTop(true));
    // Focus failure should not block pin state sync.
    await runWindowAction("激活窗口", () => windowRef.setFocus());
  } else {
    await runWindowAction("关闭置顶", () => windowRef.setAlwaysOnTop(false));
    await runWindowAction("恢复底层", () => windowRef.setAlwaysOnBottom(true));
  }
  await syncPinnedState();
};

const clearSaveTimer = () => {
  if (saveTimer) {
    window.clearTimeout(saveTimer);
    saveTimer = 0;
  }
};

const clearSaveCountdownTimer = () => {
  if (saveCountdownTimer) {
    window.clearInterval(saveCountdownTimer);
    saveCountdownTimer = 0;
  }
  saveCountdownSeconds.value = 0;
};

const clearAutoSaveTrackers = () => {
  clearSaveTimer();
  clearSaveCountdownTimer();
};

/** 保存还没保存的标题与正文；返回是否已全部保存（没有改动也算成功）。 */
const saveStickyChanges = async (force: boolean): Promise<boolean> => {
  if (!note.value) {
    return true;
  }

  if (!force && saveTimer) {
    window.clearTimeout(saveTimer);
    saveTimer = 0;
  }
  clearSaveCountdownTimer();

  const nextTitle = normalizeTitle(note.value.title);
  const nextContent = note.value.content;
  const titleChanged = nextTitle !== lastSavedTitle;
  const contentChanged = nextContent !== lastSavedContent;

  if (!titleChanged && !contentChanged) {
    saveHint.value = "";
    return true;
  }

  saveHint.value = "保存中...";
  note.value.title = nextTitle;
  try {
    if (titleChanged) {
      await api.updateStickyNoteTitle({
        taskId: note.value.taskId,
        title: nextTitle
      });
    }
    if (contentChanged) {
      await api.saveStickyNoteContent({
        taskId: note.value.taskId,
        content: nextContent
      });
    }
    lastSavedTitle = nextTitle;
    lastSavedContent = nextContent;
    saveHint.value = `已保存 ${new Date().toLocaleTimeString("zh-CN", { hour12: false })}`;
    // Clear the success hint after a few seconds so it returns to blank
    setTimeout(() => {
      if (saveHint.value.startsWith("已保存")) {
        saveHint.value = "";
      }
    }, 4000);
    return true;
  } catch (error) {
    console.error("[sticky-note-item] 自动保存失败", error);
    saveHint.value = "保存失败";
    return false;
  }
};

let saveInFlight = Promise.resolve(true);
const flushPendingSave = (force = false) => {
  const save = () => saveStickyChanges(force);
  saveInFlight = saveInFlight.then(save, save);
  return saveInFlight;
};

/**
 * 关闭、完成前收齐还没进入 note 的输入（v2.2.6）：失焦让输入法把正在组合的文字上屏
 * （ProseMirror 在 compositionend 后约 20ms 才读取 DOM 改动，所以稍等一下），
 * 再冲刷编辑器 200ms 的防抖。
 */
const settleEditorInput = async () => {
  const active = document.activeElement;
  if (active instanceof HTMLElement && active !== document.body) {
    active.blur();
    await new Promise(resolve => window.setTimeout(resolve, 60));
  }
  editorRef.value?.flush();
};

/** 关闭、完成前立即保存；保存失败时询问是否仍然关闭，返回是否继续。 */
const saveBeforeClose = async () => {
  clearAutoSaveTrackers();
  await settleEditorInput();
  clearAutoSaveTrackers();
  if (await flushPendingSave(true)) {
    return true;
  }
  return window.confirm("便签内容保存失败，仍要关闭吗？未保存的修改会丢失。");
};

/**
 * 便签窗口失去焦点或被隐藏时（在主窗口关闭、完成这张便签，或系统关闭窗口）立即保存
 * 还在倒计时的修改，不再等 5 秒（v2.2.6）。
 */
const savePendingNow = () => {
  editorRef.value?.flush();
  if (saveTimer) {
    void flushPendingSave();
  }
};
const handleVisibilityChange = () => {
  if (document.visibilityState === "hidden") {
    savePendingNow();
  }
};

const scheduleAutoSave = () => {
  if (!note.value) {
    return;
  }
  clearAutoSaveTrackers();
  saveCountdownSeconds.value = AUTO_SAVE_IDLE_SECONDS;
  saveCountdownTimer = window.setInterval(() => {
    if (saveCountdownSeconds.value > 1) {
      saveCountdownSeconds.value -= 1;
    }
  }, 1000);
  saveTimer = window.setTimeout(() => {
    void flushPendingSave();
  }, AUTO_SAVE_IDLE_MS);
};

const handleTitleInput = () => {
  if (!note.value) {
    return;
  }
  scheduleAutoSave();
};

const handleContentInput = () => {
  scheduleAutoSave();
};

const titleInputRef = ref<HTMLInputElement | null>(null);
let titlePress: { screenX: number; screenY: number; offsetX: number } | null = null;
let titleMeasureContext: CanvasRenderingContext2D | null = null;

const measureTitlePrefix = (input: HTMLInputElement) => {
  titleMeasureContext ??= document.createElement("canvas").getContext("2d");
  const context = titleMeasureContext;
  if (!context) {
    return null;
  }
  const style = getComputedStyle(input);
  context.font = style.font;
  if ("letterSpacing" in context) {
    context.letterSpacing = style.letterSpacing === "normal" ? "0px" : style.letterSpacing;
  }
  return (prefix: string) => context.measureText(prefix).width;
};

const endTitlePress = () => {
  titlePress = null;
  window.removeEventListener("mousemove", handleTitlePressMove);
  window.removeEventListener("mouseup", handleTitlePressUp);
};

const handleTitlePressMove = (event: MouseEvent) => {
  if (!titlePress) {
    return;
  }
  if (!exceedsDragThreshold(event.screenX - titlePress.screenX, event.screenY - titlePress.screenY)) {
    return;
  }
  endTitlePress();
  void windowRef.startDragging().catch((error) => {
    console.error("[sticky-note-item] 拖动便签失败", error);
  });
};

const handleTitlePressUp = () => {
  const press = titlePress;
  endTitlePress();
  const input = titleInputRef.value;
  if (!press || !input) {
    return;
  }
  input.focus();
  const measure = measureTitlePrefix(input);
  const caret = measure ? caretIndexAt(input.value, press.offsetX, measure) : input.value.length;
  input.setSelectionRange(caret, caret);
};

// 标题未聚焦时按住即可拖动窗口，原地松开才进入编辑；已在编辑时保留原生的选字行为。
const handleTitleMouseDown = (event: MouseEvent) => {
  const input = event.currentTarget as HTMLInputElement;
  if (event.button !== 0 || document.activeElement === input) {
    return;
  }
  event.preventDefault();
  endTitlePress();
  titlePress = {
    screenX: event.screenX,
    screenY: event.screenY,
    offsetX: event.clientX - input.getBoundingClientRect().left + input.scrollLeft
  };
  window.addEventListener("mousemove", handleTitlePressMove);
  window.addEventListener("mouseup", handleTitlePressUp);
};

const handleTitleKeydown = (event: KeyboardEvent) => {
  if (event.isComposing || (event.key !== "Enter" && event.key !== "Escape")) {
    return;
  }
  event.preventDefault();
  (event.currentTarget as HTMLInputElement).blur();
};

const handleTitleBlur = (event: FocusEvent) => {
  (event.currentTarget as HTMLInputElement).scrollLeft = 0;
};

// 正在关闭或完成时忽略重复点击。
let closing = false;

const closeNote = async () => {
  if (closing) {
    return;
  }
  closing = true;
  try {
    if (await saveBeforeClose()) {
      await hideAndCloseNote();
    }
  } finally {
    closing = false;
  }
};

const hideAndCloseNote = async () => {
  try {
    await windowRef.hide();
  } catch (error) {
    console.error("[sticky-note-item] 本地隐藏失败", error);
  }
  try {
    await api.closeStickyNoteByWindowLabel(windowRef.label);
  } catch (error) {
    console.error("[sticky-note-item] 关闭便签失败", error);
  }
};

const startResize = async (edge: ResizeDirection) => {
  try {
    await windowRef.startResizeDragging(edge);
  } catch (error) {
    console.error("[sticky-note-item] 调整大小失败", error);
  }
};

const applyUiState = (payload: UiStatePayload) => {
  applyUiScale(payload.uiScale);
  applyTheme(payload.theme === "light");
  applyWindowOpacity(payload.windowOpacity);
};

const rememberUiState = (payload: UiStatePayload) => {
  applyUiState(payload);
  lastUiStateKey = `${payload.uiScale}:${payload.theme}:${payload.windowOpacity}`;
};

const resolveUiStatePayload = (value: Partial<UiStatePayload> | null | undefined): UiStatePayload | null => {
  if (!value || typeof value !== "object") {
    return null;
  }
  return {
    uiScale: Number(value.uiScale ?? DEFAULT_UI_SCALE),
    theme: value.theme === "light" ? "light" : "dark",
    windowOpacity: Number(value.windowOpacity ?? DEFAULT_WINDOW_OPACITY)
  };
};

const readInjectedUiState = (): UiStatePayload | null => {
  const candidate = (window as Window & { __TASKREMINDER_UI_STATE?: Partial<UiStatePayload> }).__TASKREMINDER_UI_STATE;
  return resolveUiStatePayload(candidate);
};

const handleTogglePin = async () => {
  const nextPinned = !isPinned.value;
  try {
    const applied = await api.setStickyNotePinnedByWindowLabel(windowRef.label, nextPinned);
    isPinned.value = applied;
    if (applied) {
      await windowRef.setFocus();
    }
  } catch (error) {
    console.warn("[sticky-note-item] 切换锚定状态失败", error);
    return;
  }
  await syncPinnedState();
};

const resolveCurrentLogicalSize = async () => {
  try {
    const [scaleFactor, size] = await Promise.all([
      windowRef.scaleFactor(),
      windowRef.innerSize()
    ]);
    return {
      width: size.width / scaleFactor,
      height: size.height / scaleFactor
    };
  } catch (error) {
    console.warn("[sticky-note-item] 读取当前窗口大小失败", error);
    return null;
  }
};

const COPY_SUFFIX = "【拷贝】";
const DATE_PREFIX_PATTERN = /^(\d{4})-(\d{2})-(\d{2})(.*)$/;

const formatDatePart = (value: number) => String(value).padStart(2, "0");

const buildCopiedTitle = (title: string) => {
  const baseTitle = title.trim() || "新便签";
  const matched = DATE_PREFIX_PATTERN.exec(baseTitle);
  if (!matched) {
    return `${baseTitle}${COPY_SUFFIX}`;
  }

  const [, yearText, monthText, dayText, restTitle] = matched;
  const year = Number(yearText);
  const month = Number(monthText);
  const day = Number(dayText);
  const sourceDate = new Date(Date.UTC(year, month - 1, day));
  if (
    sourceDate.getUTCFullYear() !== year ||
    sourceDate.getUTCMonth() !== month - 1 ||
    sourceDate.getUTCDate() !== day
  ) {
    return `${baseTitle}${COPY_SUFFIX}`;
  }

  sourceDate.setUTCDate(sourceDate.getUTCDate() + 1);
  return `${sourceDate.getUTCFullYear()}-${formatDatePart(sourceDate.getUTCMonth() + 1)}-${formatDatePart(sourceDate.getUTCDate())}${restTitle}`;
};

/** 复制出一张新便签，放在当前便签旁边（v2.2.7，后端按右、左、下、上找有空间的一侧，不重叠）。 */
const createSiblingNote = async () => {
  const size = await resolveCurrentLogicalSize();
  const payload: {
    title?: string;
    content?: string;
    width?: number;
    height?: number;
    besideWindow?: string;
  } = { besideWindow: windowRef.label };
  if (size) {
    payload.width = size.width;
    payload.height = size.height;
  } else if (note.value) {
    payload.width = note.value.width;
    payload.height = note.value.height;
  }
  if (note.value) {
    payload.title = buildCopiedTitle(note.value.title || "");
    payload.content = note.value.content;
  }
  try {
    await api.createStickyNote(payload);
  } catch (error) {
    console.error("[sticky-note-item] 新增便签失败", error);
    const message = error instanceof Error ? error.message : String(error);
    alert(`新增便签失败：${message}`);
  }
};

const completeAndCloseNote = async () => {
  if (!note.value) {
    return;
  }
  if (closing) {
    return;
  }
  closing = true;
  const taskId = note.value.taskId;
  try {
    if (!(await saveBeforeClose())) {
      return;
    }
    await api.completeTask(taskId);
  } catch (error) {
    console.error("[sticky-note-item] 标记完成失败", error);
    const message = error instanceof Error ? error.message : String(error);
    alert(`标记完成失败：${message}`);
  } finally {
    closing = false;
  }
  // 完成待办时后端已收起便签窗口并清掉 sticky_is_open，不需要再调用 closeStickyNote。
};

const applyLoadedNote = (row: StickyNote | null | undefined) => {
  if (!row || !row.taskId) {
    return false;
  }
  note.value = row;
  lastSavedTitle = normalizeTitle(row.title);
  lastSavedContent = row.content;
  clearSaveCountdownTimer();
  saveHint.value = "";
  return true;
};

const loadCurrentNote = async () => {
  try {
    const row = await api.getStickyNoteByWindowLabel(windowRef.label);
    if (applyLoadedNote(row)) {
      return;
    }
  } catch (error) {
    console.warn("[sticky-note-item] 按窗口标签读取便签失败", error);
  }
  const noteId = noteIdFromLocation();
  if (!noteId) {
    return;
  }
  try {
    const row = await api.getStickyNote(noteId);
    applyLoadedNote(row);
  } catch (error) {
    console.warn("[sticky-note-item] 按便签 ID 读取失败", error);
  }
};

const loadCurrentNoteWithRetry = async () => {
  applyLoadedNote(readInjectedStickyNote());
  await loadCurrentNote();
  if (note.value) {
    return;
  }
  await new Promise(resolve => {
    window.setTimeout(resolve, 120);
  });
  applyLoadedNote(readInjectedStickyNote());
  await loadCurrentNote();
};

onMounted(async () => {
  try {
    unlistenPrepareQuit = await listen<string>("updater-prepare-quit", async ({ payload }) => {
      let saved = false;
      try {
        await settleEditorInput();
        preparingUpdate.value = true;
        clearAutoSaveTrackers();
        saved = await flushPendingSave(true);
      } finally {
        await api.acknowledgeUpdaterQuit(payload, saved);
      }
    }, { target: { kind: "WebviewWindow", label: windowRef.label } });
    unlistenUpdaterStatus = await listen<{ phase: string }>("updater-status", ({ payload }) => {
      if (payload.phase !== "installing") preparingUpdate.value = false;
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听更新退出失败", error);
  }
  window.addEventListener("mousedown", closeColorMenu);
  window.addEventListener("blur", savePendingNow);
  window.addEventListener("pagehide", savePendingNow);
  document.addEventListener("visibilitychange", handleVisibilityChange);
  applyThemeFromStorage();
  applyUiScale(Number(safeStorage.getItem("uiScale") ?? DEFAULT_UI_SCALE));
  applyWindowOpacity(Number(safeStorage.getItem("windowOpacity") ?? DEFAULT_WINDOW_OPACITY));
  const injectedUiState = readInjectedUiState();
  if (injectedUiState) {
    rememberUiState(injectedUiState);
  }
  windowUiStateHandler = event => {
    const payload = event instanceof CustomEvent ? resolveUiStatePayload(event.detail as Partial<UiStatePayload>) : null;
    if (payload) {
      rememberUiState(payload);
    }
  };
  window.addEventListener("taskreminder-ui-state", windowUiStateHandler as EventListener);
  stickyNoteHandler = event => {
    const payload = event instanceof CustomEvent ? (event.detail as StickyNote | undefined) : undefined;
    applyLoadedNote(payload ?? readInjectedStickyNote());
  };
  window.addEventListener("taskreminder-sticky-note", stickyNoteHandler);
  await syncPinnedState();
  try {
    await loadCurrentNoteWithRetry();
  } catch (error) {
    console.error("[sticky-note-item] 读取便签失败", error);
  }
  try {
    const settings = await api.getSettings();
    applyStickyOpacity(settings.stickyNoteOpacity ?? DEFAULT_STICKY_OPACITY);
    applyWindowOpacity(settings.windowOpacity ?? DEFAULT_WINDOW_OPACITY);
  } catch (error) {
    console.error("[sticky-note-item] 读取透明度设置失败", error);
    applyStickyOpacity(DEFAULT_STICKY_OPACITY);
    applyWindowOpacity(DEFAULT_WINDOW_OPACITY);
  }
  reminderClockTimer = window.setInterval(() => {
    reminderClock.value = Date.now();
  }, 15000);
  try {
    unlistenReminderUpdated = await listen<{ taskId: string; reminderTime?: string | null }>(
      "sticky-note-reminder-updated",
      event => {
        if (!note.value || event.payload.taskId !== note.value.taskId) {
          return;
        }
        note.value = {
          ...note.value,
          reminderTime: event.payload.reminderTime ?? null
        };
      }
    );
    unlistenNoteChanged = await listen<string>("sticky-note-changed", event => {
      if (typeof event.payload === "string") void syncNoteMeta(event.payload);
    });
    unlistenColorUpdated = await listen<{ taskId: string; color: string }>("sticky-note-color-updated", event => {
      if (note.value && event.payload.taskId === note.value.taskId) {
        note.value = { ...note.value, color: event.payload.color };
      }
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听提醒时间变更失败", error);
  }
  const focusHost = window as Window & { __TASKREMINDER_FOCUS_EDITOR?: boolean };
  if (focusHost.__TASKREMINDER_FOCUS_EDITOR) {
    focusHost.__TASKREMINDER_FOCUS_EDITOR = false;
    void focusEditor();
  }
  try {
    unlistenFocus = await listen(focusEventName, () => void focusEditor());
  } catch (error) {
    console.warn("[sticky-note-item] 监听聚焦正文失败", error);
  }
  unlistenRefresh = await listen<StickyNote>(refreshEventName, event => {
    clearAutoSaveTrackers();
    note.value = event.payload;
    // 已打开的便签再次被打开时可能刚被锚定（v2.2.7，清单锚定时从清单打开），图钉跟着更新。
    isPinned.value = Boolean(event.payload.isPinned);
    lastSavedTitle = normalizeTitle(event.payload.title);
    lastSavedContent = event.payload.content;
    saveHint.value = "";
  });
  unlistenSettingsUpdated = await listen<AppSettings>("sticky-note-settings-updated", event => {
    applyStickyOpacity(event.payload.stickyNoteOpacity ?? DEFAULT_STICKY_OPACITY);
  });
  // Also listen for the generic settings-updated event (used for windowOpacity sync)
  unlistenSettingsUpdatedGeneric = await listen<AppSettings>("settings-updated", event => {
    applyStickyOpacity(event.payload.stickyNoteOpacity ?? DEFAULT_STICKY_OPACITY);
    applyWindowOpacity(event.payload.windowOpacity ?? DEFAULT_WINDOW_OPACITY);
  });
  try {
    unlistenUiStateChanged = await listen<UiStatePayload>("ui-state-changed", event => {
      rememberUiState(event.payload);
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听 UI 状态变化失败", error);
  }
  try {
    unlistenUiStateChangedWindow = await windowRef.listen<UiStatePayload>("ui-state-changed", event => {
      rememberUiState(event.payload);
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听窗口 UI 状态变化失败", error);
  }
  try {
    unlistenThemeChangedLegacy = await listen<string>("app-theme-updated", event => {
      applyTheme(event.payload === "light");
      lastUiStateKey = "";
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听主题变更失败", error);
  }
  try {
    unlistenScaleChangedLegacy = await listen<number>("ui-scale-changed", event => {
      applyUiScale(event.payload);
      lastUiStateKey = "";
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听缩放变更失败", error);
  }
  try {
    unlistenWindowOpacityChangedLegacy = await listen<number>("window-opacity-changed", event => {
      applyWindowOpacity(event.payload);
      lastUiStateKey = "";
    });
  } catch (error) {
    console.warn("[sticky-note-item] 监听透明度变更失败", error);
  }
  try {
    const uiState = await api.getUiState();
    if (uiState) {
      rememberUiState(uiState);
    }
  } catch (error) {
    console.warn("[sticky-note-item] 读取 UI 状态快照失败", error);
  }
  // Poll every 2 s as a reliable fallback in case the push event is missed.
  uiStatePollInterval = window.setInterval(async () => {
    try {
      const uiState = await api.getUiState();
      if (!uiState) return;
      const key = `${uiState.uiScale}:${uiState.theme}:${uiState.windowOpacity}`;
      if (key !== lastUiStateKey) {
        rememberUiState(uiState);
      }
    } catch {
      // ignore poll errors silently
    }
  }, 2000);
  storageHandler = event => {
    if (event.key === "appTheme") {
      applyThemeFromStorage();
    }
    if (event.key === "uiScale") {
      applyUiScale(Number(event.newValue ?? DEFAULT_UI_SCALE));
    }
    if (event.key === "windowOpacity") {
      applyWindowOpacity(Number(event.newValue ?? DEFAULT_WINDOW_OPACITY));
    }
  };
  window.addEventListener("storage", storageHandler);
});

onBeforeUnmount(() => {
  unlistenPrepareQuit?.();
  unlistenUpdaterStatus?.();
  unlistenColorUpdated?.();
  unlistenNoteChanged?.();
  unlistenFocus?.();
  window.clearTimeout(copyStateTimer);
  window.removeEventListener("mousedown", closeColorMenu);
  endTitlePress();
  window.removeEventListener("blur", savePendingNow);
  window.removeEventListener("pagehide", savePendingNow);
  document.removeEventListener("visibilitychange", handleVisibilityChange);
  if (reminderClockTimer) {
    window.clearInterval(reminderClockTimer);
    reminderClockTimer = 0;
  }
  if (uiStatePollInterval) {
    window.clearInterval(uiStatePollInterval);
    uiStatePollInterval = 0;
  }
  if (storageHandler) {
    window.removeEventListener("storage", storageHandler);
  }
  if (windowUiStateHandler) {
    window.removeEventListener("taskreminder-ui-state", windowUiStateHandler as EventListener);
  }
  if (stickyNoteHandler) {
    window.removeEventListener("taskreminder-sticky-note", stickyNoteHandler);
  }
  if (unlistenReminderUpdated) {
    unlistenReminderUpdated();
  }
  if (unlistenRefresh) {
    unlistenRefresh();
  }
  if (unlistenSettingsUpdated) {
    unlistenSettingsUpdated();
  }
  if (unlistenSettingsUpdatedGeneric) {
    unlistenSettingsUpdatedGeneric();
  }
  if (unlistenUiStateChanged) {
    unlistenUiStateChanged();
  }
  if (unlistenUiStateChangedWindow) {
    unlistenUiStateChangedWindow();
  }
  if (unlistenThemeChangedLegacy) {
    unlistenThemeChangedLegacy();
  }
  if (unlistenScaleChangedLegacy) {
    unlistenScaleChangedLegacy();
  }
  if (unlistenWindowOpacityChangedLegacy) {
    unlistenWindowOpacityChangedLegacy();
  }
  clearAutoSaveTrackers();
});
</script>



