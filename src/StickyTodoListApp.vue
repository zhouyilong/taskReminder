<template>
  <div class="sticky-note-item-root todo-sticky-root" :style="rootStyle">
    <article class="paper-note paper-note-window todo-sticky">
      <StickyResizeEdges />

      <header
        class="paper-note-header todo-sticky-header"
        data-tauri-drag-region
        :class="{ 'paper-note-header-pinned': pinned }"
      >
        <div class="todo-sticky-heading" data-tauri-drag-region>
          <span class="todo-sticky-title" data-tauri-drag-region>便签集合</span>
          <span class="todo-sticky-count" data-tauri-drag-region>{{ summary }}</span>
        </div>
        <div class="paper-note-actions">
          <div class="paper-note-color todo-sticky-color">
            <button
              class="paper-note-action todo-sticky-color-trigger"
              :class="{ 'is-open': colorMenuOpen }"
              type="button"
              title="便签集合颜色"
              @mousedown.stop.prevent
              @click.stop="colorMenuOpen = !colorMenuOpen"
            >
              <span class="sticky-color-dot" :class="dotClass(color)"></span>
            </button>
            <div v-if="colorMenuOpen" class="paper-note-color-menu todo-sticky-color-menu" role="menu" @mousedown.stop>
              <button
                v-for="option in STICKY_COLOR_OPTIONS"
                :key="option.value"
                class="paper-note-color-option"
                :class="{ active: resolveStickyColor(color) === option.value }"
                type="button"
                role="menuitemradio"
                :aria-checked="resolveStickyColor(color) === option.value"
                :title="option.label"
                @click.stop="chooseColor(option.value)"
              >
                <span class="sticky-color-dot" :class="dotClass(option.value)"></span>
              </button>
            </div>
          </div>
          <button
            class="paper-note-action pin"
            :class="{ active: pinned }"
            type="button"
            :title="pinned ? '取消锚定（取消置顶）' : '锚定便签集合（置顶，仍可拖动）'"
            @mousedown.stop.prevent
            @click.stop="togglePin"
          >
            <StickyPinIcon />
          </button>
          <button
            class="paper-note-action"
            type="button"
            title="添加待办"
            @mousedown.stop.prevent
            @click.stop="focusInput"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <line x1="12" y1="5" x2="12" y2="19"></line>
              <line x1="5" y1="12" x2="19" y2="12"></line>
            </svg>
          </button>
          <button
            class="paper-note-close"
            type="button"
            title="关闭便签集合"
            @mousedown.stop.prevent
            @click.stop="closeList"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <line x1="18" y1="6" x2="6" y2="18"></line>
              <line x1="6" y1="6" x2="18" y2="18"></line>
            </svg>
          </button>
        </div>
      </header>

      <TransitionGroup
        tag="ul"
        name="todo-row"
        class="todo-sticky-list"
        :class="{ 'is-dragging': drag.active }"
        aria-label="待办"
      >
        <li
          v-for="(item, index) in items"
          :key="item.task.id"
          class="todo-sticky-row"
          :class="[
            `is-${item.tone}`,
            {
              'is-urgent': item.urgent,
              'is-checked': checked.has(item.task.id),
              'is-editing': editingId === item.task.id,
              'is-drag-source': drag.active && drag.id === item.task.id,
              'is-drop-before': dropMarker === index,
              'is-drop-after': dropMarker === items.length && index === items.length - 1,
            },
          ]"
          :title="editingId === item.task.id ? '' : `${item.task.description}\n双击打开便签，拖动调整顺序`"
          @mousedown="startDrag($event, item)"
          @dblclick="openItem(item)"
          @contextmenu.prevent.stop="openRowMenu($event, item)"
        >
          <button
            class="todo-sticky-check"
            type="button"
            role="checkbox"
            :aria-checked="checked.has(item.task.id)"
            :aria-label="`完成：${item.title}`"
            :title="checked.has(item.task.id) ? '撤销完成' : '标记完成'"
            @mousedown.stop
            @dblclick.stop
            @click.stop="toggleCheck(item)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12"></polyline>
            </svg>
          </button>
          <span v-if="item.urgent" class="todo-sticky-urgent-badge" title="加急">急</span>
          <button
            v-if="item.priority"
            class="todo-sticky-priority"
            :class="`is-p${item.priority}`"
            type="button"
            :aria-label="`优先级${priorityLabel(item.priority)}，点击修改`"
            :title="`优先级：${priorityLabel(item.priority)}（点击修改）`"
            @mousedown.stop
            @dblclick.stop
            @click.stop="openPriorityMenu($event, item)"
          >
            {{ priorityLabel(item.priority) }}
          </button>
          <input
            v-if="editingId === item.task.id"
            :ref="setRenameInputRef"
            v-model="editingTitle"
            class="todo-sticky-rename-input"
            type="text"
            aria-label="修改便签名称"
            @mousedown.stop
            @dblclick.stop
            @click.stop
            @keydown.enter.prevent="commitRename($event)"
            @keydown.esc.prevent.stop="cancelRename"
            @blur="commitRename()"
          />
          <span v-else class="todo-sticky-text">{{ item.title }}</span>
          <span v-if="item.when && editingId !== item.task.id" class="todo-sticky-when">
            {{ item.when }}<template v-if="item.countdown"> · {{ item.countdown }}</template>
          </span>
          <button
            v-if="editingId !== item.task.id"
            class="todo-sticky-urgent-toggle todo-sticky-rename-toggle"
            type="button"
            :aria-label="`重命名：${item.title}`"
            title="重命名"
            @mousedown.stop
            @dblclick.stop
            @click.stop="startRename(item)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M12 20h9"></path>
              <path d="M16.5 3.5a2.12 2.12 0 0 1 3 3L7 19l-4 1 1-4Z"></path>
            </svg>
          </button>
          <button
            v-if="!item.priority && editingId !== item.task.id"
            class="todo-sticky-urgent-toggle todo-sticky-priority-toggle"
            type="button"
            :aria-label="`设置优先级：${item.title}`"
            title="设置优先级"
            @mousedown.stop
            @dblclick.stop
            @click.stop="openPriorityMenu($event, item)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="2" stroke-linecap="round">
              <line x1="6" y1="18" x2="6" y2="14"></line>
              <line x1="12" y1="18" x2="12" y2="10"></line>
              <line x1="18" y1="18" x2="18" y2="6"></line>
            </svg>
          </button>
          <button
            v-if="editingId !== item.task.id"
            class="todo-sticky-urgent-toggle"
            :class="{ active: item.urgent }"
            type="button"
            :aria-pressed="item.urgent"
            :aria-label="item.urgent ? `取消加急：${item.title}` : `加急：${item.title}`"
            :title="item.urgent ? '取消加急' : '加急'"
            @mousedown.stop
            @dblclick.stop
            @click.stop="toggleUrgent(item)"
          >
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <path d="M12 3c.5 3.2 4.5 5.4 4.5 10a4.5 4.5 0 0 1-9 0c0-1.9.8-3.3 1.8-4.4.2 1.5 1 2.6 2.2 3.1C11 9.6 10.6 6.2 12 3z"></path>
            </svg>
          </button>
        </li>
        <li v-if="loaded && !items.length" key="empty" class="todo-sticky-empty">
          <span>没有待办</span>
          <span class="todo-sticky-empty-hint">在下方输入后回车添加</span>
        </li>
        <!-- 家庭待办（v3.2.27）：排在自己的待办后面，不能拖动、没有优先级与加急。 -->
        <template v-if="showFamily">
          <li
            key="family-head"
            class="todo-sticky-group"
            title="家庭日历里与我有关的待办（右键可以隐藏）"
            @contextmenu.prevent.stop="openFamilyMenu($event, null)"
          >
            <button
              class="todo-sticky-group-toggle"
              type="button"
              :aria-expanded="!familyCollapsed"
              @click="toggleFamilyCollapsed"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="9 6 15 12 9 18"></polyline>
              </svg>
              家庭
              <span class="todo-sticky-count">{{ familyItems.length }} 项</span>
            </button>
            <button class="paper-note-action todo-sticky-group-add" type="button" title="新增家庭待办" aria-label="新增家庭待办" @click="addFamilyTodo">
              <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round">
                <line x1="12" y1="5" x2="12" y2="19"></line>
                <line x1="5" y1="12" x2="19" y2="12"></line>
              </svg>
            </button>
          </li>
          <li
            v-for="item in familyCollapsed ? [] : familyItems"
            :key="familyTodoKey(item)"
            class="todo-sticky-row is-family"
            :class="[`is-${familyStickyTone(item, now)}`, { 'is-checked': familyChecked.has(familyTodoKey(item)) }]"
            :title="`${item.title}\n${item.who} · ${item.spaceName}\n双击打开便签`"
            @dblclick="openFamilyNote(item)"
            @contextmenu.prevent.stop="openFamilyMenu($event, item)"
          >
            <button
              class="todo-sticky-check"
              type="button"
              role="checkbox"
              :aria-checked="familyChecked.has(familyTodoKey(item))"
              :aria-label="`完成：${item.title}`"
              :title="familyOnline ? (familyChecked.has(familyTodoKey(item)) ? '撤销完成' : '标记完成') : '离线时不能完成'"
              :disabled="!familyOnline"
              @dblclick.stop
              @click.stop="toggleFamily(item)"
            >
              <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="3" stroke-linecap="round" stroke-linejoin="round">
                <polyline points="20 6 9 17 4 12"></polyline>
              </svg>
            </button>
            <span class="todo-sticky-person" :class="`tone-${item.color}`" :title="item.who"></span>
            <span class="todo-sticky-text">{{ item.title }}</span>
            <span v-if="familyMultiple" class="todo-sticky-space">{{ item.spaceName }}</span>
            <span v-if="item.date" class="todo-sticky-when">{{ familyStickyWhen(item, now) }}</span>
          </li>
        </template>
      </TransitionGroup>

      <footer class="paper-note-footer todo-sticky-footer">
        <input
          ref="inputRef"
          v-model="draft"
          class="todo-sticky-input"
          type="text"
          placeholder="添加待办，回车保存（如“明天3点 交周报”）"
          :disabled="saving"
          @mousedown.stop
          @keydown.enter.prevent="submit"
          @keydown.esc.prevent="draft = ''"
        />
      </footer>
      <div
        v-if="rowMenu.item"
        ref="rowMenuRef"
        class="todo-sticky-menu"
        role="menu"
        :style="{ left: `${rowMenu.x}px`, top: `${rowMenu.y}px` }"
        @mousedown.stop
        @contextmenu.prevent.stop
      >
        <div class="todo-sticky-menu-priority" role="group" aria-label="优先级">
          <span class="todo-sticky-menu-label">优先级</span>
          <div class="todo-sticky-menu-choices">
            <button
              v-for="value in STICKY_PRIORITY_CHOICES"
              :key="value"
              class="todo-sticky-menu-choice"
              :class="[`is-p${value}`, { active: rowMenu.item.priority === value }]"
              type="button"
              role="menuitemradio"
              :aria-checked="rowMenu.item.priority === value"
              @click="setRowPriority(value)"
            >
              {{ priorityLabel(value) }}
            </button>
          </div>
        </div>
        <template v-if="rowMenu.mode === 'full'">
          <div class="todo-sticky-menu-divider" role="separator"></div>
          <button class="todo-sticky-menu-item" type="button" role="menuitem" @click="renameRowItem">重命名</button>
          <button class="todo-sticky-menu-item" type="button" role="menuitem" @click="copyRowTitle">复制标题</button>
          <button class="todo-sticky-menu-item" type="button" role="menuitem" @click="openRowNote">打开便签</button>
          <button
            class="todo-sticky-menu-item"
            type="button"
            role="menuitem"
            title="转为记事：不再作为待办，仍可在主界面便签页和桌面上查看"
            @click="moveRowToNotes"
          >移出便签集合</button>
        </template>
      </div>
      <div
        v-if="familyMenu.open"
        ref="familyMenuRef"
        class="todo-sticky-menu"
        role="menu"
        :style="{ left: `${familyMenu.x}px`, top: `${familyMenu.y}px` }"
        @mousedown.stop
        @contextmenu.prevent.stop
      >
        <template v-if="familyMenu.item">
          <button class="todo-sticky-menu-item" type="button" role="menuitem" @click="runFamilyMenu(openFamilyNote)">打开便签</button>
          <button class="todo-sticky-menu-item" type="button" role="menuitem" @click="runFamilyMenu(showInFamilyCalendar)">在家庭日历中查看</button>
          <button class="todo-sticky-menu-item" type="button" role="menuitem" @click="runFamilyMenu(copyFamilyTitle)">复制标题</button>
        </template>
        <button v-else class="todo-sticky-menu-item" type="button" role="menuitem" title="之后可以在主界面“便签”页恢复" @click="hideFamily">隐藏家庭待办</button>
      </div>
      <div v-if="message" class="todo-sticky-toast" :class="{ 'is-error': messageIsError }" role="status">{{ message }}</div>
    </article>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "./api";
import { copyText } from "./clipboard";
import { useFamilyStickyTodos } from "./composables/useFamilyStickyTodos";
import { familyStickyTone, familyStickyWhen, familyTodoKey } from "./familySticky";
import { errorMessage } from "./format";
import { safeStorage } from "./safeStorage";
import { planReorder } from "./reorder";
import StickyPinIcon from "./components/StickyPinIcon.vue";
import StickyResizeEdges from "./components/StickyResizeEdges.vue";
import { STICKY_COLOR_OPTIONS, resolveStickyColor, stickyDotClass as dotClass } from "./stickies";
import { applyStickyColorClass, openFamilyCalendar, useStickyUi } from "./stickyWindow";
import { STICKY_PRIORITY_CHOICES, priorityLabel } from "./tasks";
import {
  dropIndexAt,
  parseTodoInput,
  todoStickyItems,
  todoStickySummary,
  type TodoStickyItem
} from "./todoSticky";
import type { Task, TodoStickyState } from "./types";
import type { FamilyTodoCard } from "./workbench/apps/family/types";

/** 清单的窗口标签（与后端 TODO_STICKY_LABEL 一致）：打开便签时后端据此把便签放在清单旁边。 */
const TODO_STICKY_LABEL = "sticky-todo-list";
/** 勾选后先显示勾与划线，过这么久再标记完成并从清单中淡出（期间再点一次可撤销）。 */
const COMPLETE_DELAY_MS = 900;
/** 与样式中 .todo-row-leave-active 的时长一致。 */
const LEAVE_MS = 360;
/** 指针移动超过这个距离才算拖动（否则是点击、双击）。 */
const DRAG_THRESHOLD = 5;
const FAMILY_COLLAPSED_KEY = "todoStickyFamilyCollapsed";
/** 拖到列表上下边缘这个范围内时自动滚动。 */
const AUTO_SCROLL_EDGE = 24;

const windowRef = getCurrentWindow();
const tasks = ref<Task[]>([]);
const loaded = ref(false);
const pinned = ref(false);
const draft = ref("");
const saving = ref(false);
const message = ref("");
const messageIsError = ref(false);
const inputRef = ref<HTMLInputElement | null>(null);
const editingId = ref<string | null>(null);
const editingTitle = ref("");
let editingOriginal = "";
let renameInputEl: HTMLInputElement | null = null;
const setRenameInputRef = (el: unknown) => {
  renameInputEl = el instanceof HTMLInputElement ? el : null;
};
const checked = ref(new Set<string>());
const completeTimers = new Map<string, number>();
const submitting = new Set<string>();
const color = ref("");
const colorMenuOpen = ref(false);
const now = ref(new Date());
const { rootStyle, start: startUi, listenSafely } = useStickyUi();
let messageTimer = 0;
let clockTimer = 0;

const items = computed(() => todoStickyItems(tasks.value, now.value));
const summary = computed(() => (loaded.value ? todoStickySummary(items.value) : "载入中…"));
const showMessage = (text: string, isError = false) => {
  message.value = text;
  messageIsError.value = isError;
  window.clearTimeout(messageTimer);
  messageTimer = window.setTimeout(() => {
    message.value = "";
  }, isError ? 4000 : 2200);
};

const loadTasks = async () => {
  try {
    tasks.value = await api.listActiveTasks();
    loaded.value = true;
  } catch (error) {
    console.error("[todo-sticky] 读取待办失败", error);
  }
};

const {
  items: familyItems,
  online: familyOnline,
  multiple: familyMultiple,
  checked: familyChecked,
  load: loadFamily,
  toggle: toggleFamily
} = useFamilyStickyTodos(text => showMessage(text, true));
const familyHidden = ref(false);
const familyCollapsed = ref(safeStorage.getItem(FAMILY_COLLAPSED_KEY) === "1");
const showFamily = computed(() => loaded.value && !familyHidden.value && familyItems.value.length > 0);

const toggleFamilyCollapsed = () => {
  familyCollapsed.value = !familyCollapsed.value;
  safeStorage.setItem(FAMILY_COLLAPSED_KEY, familyCollapsed.value ? "1" : "0");
};

const openFamilyNote = async (item: FamilyTodoCard) => {
  try {
    await api.openFamilySticky(item.entryId, TODO_STICKY_LABEL);
  } catch (error) {
    showMessage(`打开便签失败：${errorMessage(error)}`, true);
  }
};

const openFamily = async (target: Parameters<typeof openFamilyCalendar>[0]) => {
  try {
    await openFamilyCalendar(target);
  } catch (error) {
    showMessage(`打开家庭日历失败：${errorMessage(error)}`, true);
  }
};
const showInFamilyCalendar = (item: FamilyTodoCard) =>
  openFamily({
    spaceId: item.spaceId,
    page: "todos",
    entryId: item.entryId,
    occurrence: item.occurrence ?? undefined
  });
const addFamilyTodo = () => openFamily({ page: "todos", add: true });

const copyFamilyTitle = async (item: FamilyTodoCard) => {
  if (await copyText(item.title)) showMessage("已复制标题");
  else showMessage("复制失败", true);
};

const familyMenu = reactive({ open: false, x: 0, y: 0, item: null as FamilyTodoCard | null });
const familyMenuRef = ref<HTMLElement | null>(null);

const openFamilyMenu = async (event: MouseEvent, item: FamilyTodoCard | null) => {
  colorMenuOpen.value = false;
  closeRowMenu();
  Object.assign(familyMenu, { open: true, x: event.clientX, y: event.clientY, item });
  await nextTick();
  if (familyMenuRef.value) Object.assign(familyMenu, menuPosition(familyMenuRef.value, familyMenu));
};

const runFamilyMenu = (action: (item: FamilyTodoCard) => unknown) => {
  const { item } = familyMenu;
  familyMenu.open = false;
  if (item) void action(item);
};

const hideFamily = async () => {
  familyMenu.open = false;
  try {
    applyState(await api.setTodoStickyFamily(false));
    showMessage("已隐藏，可在主界面“便签”页恢复");
  } catch (error) {
    showMessage(`隐藏失败：${errorMessage(error)}`, true);
  }
};

const applyState = (state: TodoStickyState | null | undefined) => {
  if (!state) return;
  pinned.value = Boolean(state.pinned);
  color.value = state.color ?? "";
  familyHidden.value = Boolean(state.hideFamily);
};

watch(color, value => applyStickyColorClass(value), { immediate: true });

const chooseColor = async (value: string) => {
  colorMenuOpen.value = false;
  if (resolveStickyColor(color.value) === value) return;
  const previous = color.value;
  color.value = value;
  try {
    applyState(await api.setTodoStickyColor(value));
  } catch (error) {
    color.value = previous;
    showMessage(`设置颜色失败：${errorMessage(error)}`, true);
  }
};

const closeColorMenu = () => {
  colorMenuOpen.value = false;
};

const togglePin = async () => {
  try {
    applyState(await api.setTodoStickyPinned(!pinned.value));
  } catch (error) {
    console.warn("[todo-sticky] 切换锚定失败", error);
  }
};

const closeList = async () => {
  try {
    await api.closeTodoSticky();
  } catch (error) {
    console.error("[todo-sticky] 关闭清单失败", error);
    try {
      await windowRef.hide();
    } catch {
      // 浏览器预览时没有 Tauri 窗口。
    }
  }
};

const focusInput = () => {
  inputRef.value?.focus();
};

/**
 * 打开待办的便签；focus 为真时取得焦点并把光标放进正文（添加后补充内容）。
 * 便签总是放在清单旁边（v2.2.7，后端按右、左、下、上找有空间的一侧），清单锚定时便签也锚定。
 */
const openTask = async (task: Task, focus = false) => {
  try {
    await api.openStickyNote({
      taskId: task.id,
      besideWindow: TODO_STICKY_LABEL,
      ...(focus ? { focus: true } : {}),
    });
  } catch (error) {
    showMessage(`打开便签失败：${errorMessage(error)}`, true);
  }
};

/** 双击打开（v2.2.5 起单击不再打开，避免拖动、勾选时误开）。 */
const openItem = (item: TodoStickyItem) => {
  if (drag.active || editingId.value === item.task.id) return;
  void openTask(item.task);
};

/** 在列表中直接重命名便签（v3.2.30）。 */
const startRename = async (item: TodoStickyItem) => {
  if (checked.value.has(item.task.id)) return;
  colorMenuOpen.value = false;
  closeRowMenu();
  editingId.value = item.task.id;
  editingOriginal = item.task.description.trim();
  editingTitle.value = item.title;
  await nextTick();
  renameInputEl?.focus();
  renameInputEl?.select();
};

const cancelRename = () => {
  editingId.value = null;
  editingTitle.value = "";
  editingOriginal = "";
};

const commitRename = async (event?: KeyboardEvent) => {
  if (event?.isComposing) return;
  const id = editingId.value;
  if (!id) return;
  const nextTitle = editingTitle.value.trim();
  const original = editingOriginal;
  cancelRename();
  if (!nextTitle || nextTitle === original) return;
  const previous = tasks.value;
  tasks.value = tasks.value.map(task => (task.id === id ? { ...task, description: nextTitle } : task));
  try {
    await api.updateStickyNoteTitle({ taskId: id, title: nextTitle });
  } catch (error) {
    tasks.value = previous;
    showMessage(`修改名称失败：${errorMessage(error)}`, true);
  }
};

// 右键菜单（v2.2.8）：复制标题、打开便签。点击别处、Esc、滚动或窗口失焦时关闭。
// v3.2.7：点优先级标记时只显示优先级选项（mode = "priority"）。
const rowMenu = reactive({ x: 0, y: 0, item: null as TodoStickyItem | null, mode: "full" as "full" | "priority" });
const rowMenuRef = ref<HTMLElement | null>(null);

const closeRowMenu = () => {
  rowMenu.item = null;
  familyMenu.open = false;
};

/** 靠近窗口右边、下边时向左、向上展开，不超出窗口。 */
const menuPosition = (menu: HTMLElement, at: { x: number; y: number }) => {
  const margin = 4;
  return {
    x: Math.max(margin, Math.min(at.x, window.innerWidth - menu.offsetWidth - margin)),
    y: Math.max(margin, Math.min(at.y, window.innerHeight - menu.offsetHeight - margin))
  };
};

const openPriorityMenu = (event: MouseEvent, item: TodoStickyItem) => {
  const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
  void openRowMenu(event, item, "priority", { x: rect.left, y: rect.bottom + 4 });
};

// 改优先级（v3.2.7）：先改界面再写库，失败时还原。
const setRowPriority = async (priority: number) => {
  const item = rowMenu.item;
  closeRowMenu();
  if (!item || item.priority === priority) return;
  const id = item.task.id;
  const previous = item.task.priority ?? 0;
  const patch = (value: number) => {
    tasks.value = tasks.value.map(task => (task.id === id ? { ...task, priority: value } : task));
  };
  patch(priority);
  try {
    await api.setTaskPriority(id, priority);
  } catch (error) {
    patch(previous);
    showMessage(`修改优先级失败：${errorMessage(error)}`, true);
  }
};

const openRowMenu = async (
  event: MouseEvent,
  item: TodoStickyItem,
  mode: "full" | "priority" = "full",
  at: { x: number; y: number } = { x: event.clientX, y: event.clientY }
) => {
  colorMenuOpen.value = false;
  familyMenu.open = false;
  rowMenu.item = item;
  rowMenu.mode = mode;
  rowMenu.x = at.x;
  rowMenu.y = at.y;
  await nextTick();
  if (rowMenuRef.value) Object.assign(rowMenu, menuPosition(rowMenuRef.value, at));
};

const renameRowItem = () => {
  const item = rowMenu.item;
  closeRowMenu();
  if (item) void startRename(item);
};

const copyRowTitle = async () => {
  const item = rowMenu.item;
  closeRowMenu();
  if (!item) return;
  const text = item.task.description.trim() || item.title;
  if (await copyText(text)) showMessage("已复制标题");
  else showMessage("复制失败", true);
};

const openRowNote = () => {
  const item = rowMenu.item;
  closeRowMenu();
  if (item) void openTask(item.task);
};

// 转为记事便签（v3.2.5）：从清单中移除，仍在主界面便签页与桌面上。
const moveRowToNotes = async () => {
  const item = rowMenu.item;
  closeRowMenu();
  if (!item) return;
  const id = item.task.id;
  const previous = tasks.value;
  tasks.value = tasks.value.filter(task => task.id !== id);
  try {
    await api.setTaskNote(id, true);
    showMessage("已转为记事，可在主界面便签页找到");
  } catch (error) {
    tasks.value = previous;
    showMessage(`移出失败：${errorMessage(error)}`, true);
  }
};

const handleMenuKeydown = (event: KeyboardEvent) => {
  if (event.key === "Escape" && (rowMenu.item || familyMenu.open)) {
    event.preventDefault();
    closeRowMenu();
  }
};

const setChecked = (id: string, value: boolean) => {
  const next = new Set(checked.value);
  if (value) next.add(id);
  else next.delete(id);
  checked.value = next;
};

/**
 * 勾选完成（v2.2.5）：先显示勾与划线，COMPLETE_DELAY_MS 后再标记完成并淡出；
 * 这期间再点一次撤销。
 */
const toggleCheck = (item: TodoStickyItem) => {
  const id = item.task.id;
  if (editingId.value === id) cancelRename();
  if (submitting.has(id)) return;
  const timer = completeTimers.get(id);
  if (timer !== undefined) {
    window.clearTimeout(timer);
    completeTimers.delete(id);
    setChecked(id, false);
    return;
  }
  setChecked(id, true);
  completeTimers.set(id, window.setTimeout(() => void finishComplete(id), COMPLETE_DELAY_MS));
};

const finishComplete = async (id: string) => {
  completeTimers.delete(id);
  submitting.add(id);
  try {
    await api.completeTask(id);
    // 从列表中移除后由 TransitionGroup 播放淡出、收起动画。
    tasks.value = tasks.value.filter(task => task.id !== id);
    window.setTimeout(() => setChecked(id, false), LEAVE_MS);
  } catch (error) {
    setChecked(id, false);
    showMessage(`标记完成失败：${errorMessage(error)}`, true);
  } finally {
    submitting.delete(id);
  }
};

/** 加急 / 取消加急（v2.2.5）。 */
const toggleUrgent = async (item: TodoStickyItem) => {
  const id = item.task.id;
  const urgent = !item.urgent;
  const patch = (value: boolean) => {
    tasks.value = tasks.value.map(task => (task.id === id ? { ...task, urgent: value } : task));
  };
  patch(urgent);
  try {
    await api.setTaskUrgent(id, urgent);
  } catch (error) {
    patch(!urgent);
    showMessage(`${urgent ? "加急" : "取消加急"}失败：${errorMessage(error)}`, true);
  }
};

// 拖拽排序（v2.2.5）：用鼠标事件实现（Windows 上 WebView 的原生拖放会被窗口的文件拖放接管），
// 写入与待办页“手动顺序”共用的 sortOrder。
const drag = reactive({ id: "", startY: 0, active: false, dropIndex: -1 });

/** 插入线的位置；插回原处（自己前后）时不显示。 */
const dropMarker = computed(() => {
  if (!drag.active || drag.dropIndex < 0) return -1;
  const from = items.value.findIndex(item => item.task.id === drag.id);
  return drag.dropIndex === from || drag.dropIndex === from + 1 ? -1 : drag.dropIndex;
});

const listElement = () => document.querySelector<HTMLElement>(".todo-sticky-list");

const rowRects = () =>
  Array.from(listElement()?.querySelectorAll<HTMLElement>(".todo-sticky-row:not(.is-family):not(.todo-row-leave-active)") ?? []).map(row => {
    const rect = row.getBoundingClientRect();
    return { top: rect.top, height: rect.height };
  });

const onDragMove = (event: MouseEvent) => {
  if (!drag.active) {
    if (Math.abs(event.clientY - drag.startY) < DRAG_THRESHOLD) return;
    drag.active = true;
  }
  event.preventDefault();
  const list = listElement();
  if (list) {
    const rect = list.getBoundingClientRect();
    if (event.clientY < rect.top + AUTO_SCROLL_EDGE) list.scrollTop -= 8;
    else if (event.clientY > rect.bottom - AUTO_SCROLL_EDGE) list.scrollTop += 8;
  }
  drag.dropIndex = dropIndexAt(rowRects(), event.clientY);
};

const stopDragListeners = () => {
  window.removeEventListener("mousemove", onDragMove);
  window.removeEventListener("mouseup", onDragEnd);
};

const onDragEnd = () => {
  stopDragListeners();
  const { id, active } = drag;
  const target = dropMarker.value;
  // 松开后的 dblclick / click 仍能看到 active，下一帧再清除。
  requestAnimationFrame(() => {
    drag.active = false;
    drag.id = "";
    drag.dropIndex = -1;
  });
  if (active && target >= 0) void reorder(id, target);
};

const startDrag = (event: MouseEvent, item: TodoStickyItem) => {
  if (event.button !== 0 || checked.value.has(item.task.id) || editingId.value === item.task.id) return;
  stopDragListeners();
  drag.id = item.task.id;
  drag.startY = event.clientY;
  drag.active = false;
  drag.dropIndex = -1;
  window.addEventListener("mousemove", onDragMove);
  window.addEventListener("mouseup", onDragEnd);
};

const reorder = async (id: string, toIndex: number) => {
  const plan = planReorder(
    items.value.map(item => ({ id: item.task.id, sortOrder: item.task.sortOrder })),
    id,
    toIndex
  );
  if (!plan.length) return;
  const orders = new Map(plan.map(entry => [entry.id, entry.sortOrder]));
  const previous = tasks.value;
  tasks.value = tasks.value.map(task => (orders.has(task.id) ? { ...task, sortOrder: orders.get(task.id) } : task));
  try {
    await api.setTaskOrder(plan);
  } catch (error) {
    tasks.value = previous;
    showMessage(`调整顺序失败：${errorMessage(error)}`, true);
  }
};

const submit = async () => {
  if (saving.value) return;
  const result = parseTodoInput(draft.value);
  if (!result) return;
  if (result.kind === "error") {
    showMessage(result.message, true);
    return;
  }
  saving.value = true;
  let opened = false;
  try {
    let created: Task | null = null;
    if (result.kind === "recurring") {
      await api.createRecurringTask(result.payload);
    } else {
      created = await api.quickAddTask(result.payload);
    }
    draft.value = "";
    showMessage(result.hint);
    await loadTasks();
    // v2.2.5：添加后打开这条待办的便签，光标在正文中，方便补充内容（循环提醒没有便签）。
    if (created) {
      opened = true;
      await openTask(created, true);
    }
  } catch (error) {
    showMessage(errorMessage(error), true);
  } finally {
    saving.value = false;
    if (!opened) requestAnimationFrame(() => inputRef.value?.focus());
  }
};

onMounted(async () => {
  window.addEventListener("mousedown", closeColorMenu);
  window.addEventListener("mousedown", closeRowMenu);
  window.addEventListener("keydown", handleMenuKeydown);
  window.addEventListener("blur", closeRowMenu);
  listElement()?.addEventListener("scroll", closeRowMenu, { passive: true });
  const uiReady = startUi();
  clockTimer = window.setInterval(() => {
    now.value = new Date();
    void loadFamily();
  }, 30000);
  await loadTasks();
  try {
    applyState(await api.getTodoStickyState());
  } catch (error) {
    console.warn("[todo-sticky] 读取清单状态失败", error);
  }
  await loadFamily();
  await uiReady;
  // 任何窗口改动数据（含同步合并）后都会广播 data-updated。
  await listenSafely("data-updated", () => void loadTasks());
  await listenSafely("family-changed", () => void loadFamily());
  await listenSafely<TodoStickyState>("todo-sticky-changed", applyState);
});

onBeforeUnmount(() => {
  window.removeEventListener("mousedown", closeColorMenu);
  window.removeEventListener("mousedown", closeRowMenu);
  window.removeEventListener("keydown", handleMenuKeydown);
  window.removeEventListener("blur", closeRowMenu);
  listElement()?.removeEventListener("scroll", closeRowMenu);
  stopDragListeners();
  completeTimers.forEach(timer => window.clearTimeout(timer));
  window.clearTimeout(messageTimer);
  window.clearInterval(clockTimer);
});
</script>

<style scoped>
/* 标题栏（含颜色菜单）盖在列表行之上：行带 position: relative（插入线）。 */
.todo-sticky-header {
  z-index: 3;
  border-bottom: 1px solid var(--sticky-divider);
}

.todo-sticky-heading {
  flex: 1;
  min-width: 0;
  display: flex;
  align-items: center;
  gap: calc(7px * var(--sticky-ui-scale));
  overflow: hidden;
}

.todo-sticky-title {
  color: var(--sticky-title);
  font-size: calc(14.5px * var(--sticky-ui-scale));
  font-weight: 700;
  letter-spacing: -0.01em;
  white-space: nowrap;
}

.todo-sticky-count {
  color: var(--sticky-text-muted);
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 500;
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.todo-sticky-list {
  flex: 1;
  min-height: 0;
  margin: 0;
  padding: calc(6px * var(--sticky-ui-scale)) calc(8px * var(--sticky-ui-scale));
  list-style: none;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: calc(2px * var(--sticky-ui-scale));
}

.todo-sticky-list::-webkit-scrollbar {
  width: 6px;
}

.todo-sticky-list::-webkit-scrollbar-thumb {
  background: var(--sticky-scrollbar);
  border-radius: 999px;
}

.todo-sticky-row {
  position: relative;
  display: flex;
  align-items: center;
  gap: calc(8px * var(--sticky-ui-scale));
  min-height: calc(34px * var(--sticky-ui-scale));
  padding: calc(2px * var(--sticky-ui-scale)) calc(7px * var(--sticky-ui-scale)) calc(2px * var(--sticky-ui-scale))
    calc(9px * var(--sticky-ui-scale));
  border-radius: calc(9px * var(--sticky-ui-scale));
  color: var(--sticky-text);
  font-size: calc(13px * var(--sticky-ui-scale));
  font-weight: 500;
  cursor: default;
  user-select: none;
  transition: background-color 0.15s ease, opacity 0.25s ease, box-shadow 0.15s ease;
}

.todo-sticky-row:hover {
  background: var(--sticky-control-hover);
}

.todo-sticky-list.is-dragging,
.todo-sticky-list.is-dragging .todo-sticky-row {
  cursor: grabbing;
}

.todo-sticky-list.is-dragging .todo-sticky-row:not(.is-drag-source):hover {
  background: transparent;
}

.todo-sticky-row.is-drag-source {
  opacity: 0.45;
  background: var(--sticky-control-hover);
}

/* 拖动时的插入线。 */
.todo-sticky-row.is-drop-before::before,
.todo-sticky-row.is-drop-after::after {
  content: "";
  position: absolute;
  left: calc(6px * var(--sticky-ui-scale));
  right: calc(6px * var(--sticky-ui-scale));
  height: 2px;
  border-radius: 999px;
  background: var(--primary);
  pointer-events: none;
}

.todo-sticky-row.is-drop-before::before {
  top: -2px;
}

.todo-sticky-row.is-drop-after::after {
  bottom: -2px;
}

/* 方形勾选框（v2.2.5）：勾选后先显示勾与划线，再淡出。 */
.todo-sticky-check {
  flex-shrink: 0;
  width: calc(16px * var(--sticky-ui-scale));
  height: calc(16px * var(--sticky-ui-scale));
  padding: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border: 1.5px solid var(--sticky-text-faint);
  border-radius: calc(5px * var(--sticky-ui-scale));
  background: transparent;
  color: transparent;
  cursor: pointer;
  transition: border-color 0.15s ease, background-color 0.15s ease, color 0.15s ease;
}

.todo-sticky-check svg {
  width: 72%;
  height: 72%;
  stroke-dasharray: 24;
  stroke-dashoffset: 24;
  transition: stroke-dashoffset 0.28s ease 0.05s;
}

.todo-sticky-check:hover,
.todo-sticky-check:focus-visible {
  border-color: var(--success);
  background: var(--success-soft);
  outline: none;
}

.todo-sticky-check:hover svg {
  color: var(--success-text);
  stroke-dashoffset: 12;
  opacity: 0.65;
}

.todo-sticky-row.is-checked .todo-sticky-check {
  border-color: var(--success);
  background: var(--success);
  color: var(--urgent-on);
  animation: todo-check-pop 0.32s ease;
}

.todo-sticky-row.is-checked .todo-sticky-check svg {
  stroke-dashoffset: 0;
  opacity: 1;
}

.todo-sticky-text {
  /* 只占文字宽度，划线不会延伸到时间前；时间与加急按钮由 margin-left: auto 推到右侧。 */
  flex: 0 1 auto;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  /* 划线用背景画出，勾选后从左到右划过。 */
  background-image: linear-gradient(currentColor, currentColor);
  background-repeat: no-repeat;
  background-position: left 55%;
  background-size: 0 1px;
  transition: background-size 0.4s ease, color 0.3s ease;
}

.todo-sticky-row.is-checked .todo-sticky-text {
  background-size: 100% 1px;
  color: var(--sticky-text-faint);
}

.todo-sticky-row.is-checked .todo-sticky-when,
.todo-sticky-row.is-checked .todo-sticky-urgent-badge {
  opacity: 0.5;
}

.todo-sticky-text + .todo-sticky-when,
.todo-sticky-text + .todo-sticky-urgent-toggle {
  margin-left: auto;
}

.todo-sticky-rename-input {
  flex: 1 1 auto;
  min-width: 0;
  height: calc(24px * var(--sticky-ui-scale));
  padding: 0 calc(6px * var(--sticky-ui-scale));
  border: 1px solid var(--primary);
  border-radius: calc(6px * var(--sticky-ui-scale));
  background: var(--sticky-paper-top);
  color: var(--sticky-text);
  font: inherit;
  font-size: calc(13px * var(--sticky-ui-scale));
  font-weight: 500;
  line-height: 1.2;
  outline: none;
  box-shadow: 0 0 0 2px var(--focus-ring);
}

.todo-sticky-row.is-editing {
  background: var(--sticky-control-hover);
}

.todo-sticky-rename-toggle:hover,
.todo-sticky-rename-toggle:focus-visible {
  color: var(--primary-text);
  background: var(--primary-soft);
}

.todo-sticky-when {
  flex-shrink: 0;
  padding: calc(1px * var(--sticky-ui-scale)) calc(6px * var(--sticky-ui-scale));
  border-radius: 999px;
  color: var(--sticky-text-muted);
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 600;
  font-variant-numeric: tabular-nums;
}

.todo-sticky-row.is-today .todo-sticky-when {
  background: var(--primary-soft);
  color: var(--primary-text);
}

.todo-sticky-row.is-overdue .todo-sticky-when {
  background: var(--danger-soft);
  color: var(--danger-text);
}

/* 加急（v2.2.5）：红色底、左侧色条、“急”字徽标与加粗标题。 */
.todo-sticky-row.is-urgent {
  background: var(--urgent-soft);
  box-shadow:
    inset calc(3px * var(--sticky-ui-scale)) 0 0 var(--urgent),
    inset 0 0 0 1px var(--urgent-border);
}

.todo-sticky-row.is-urgent:hover {
  background: var(--urgent-soft);
  box-shadow:
    inset calc(3px * var(--sticky-ui-scale)) 0 0 var(--urgent),
    inset 0 0 0 1px var(--urgent);
}

.todo-sticky-row.is-urgent:not(.is-checked) .todo-sticky-text {
  color: var(--urgent-text);
  font-weight: 700;
}

.todo-sticky-urgent-badge {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: calc(18px * var(--sticky-ui-scale));
  height: calc(18px * var(--sticky-ui-scale));
  padding: 0 calc(4px * var(--sticky-ui-scale));
  border-radius: calc(5px * var(--sticky-ui-scale));
  background: var(--urgent);
  color: var(--urgent-on);
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 700;
  line-height: 1;
  animation: todo-urgent-pulse 2.4s ease-in-out infinite;
}

.todo-sticky-urgent-toggle {
  flex-shrink: 0;
  width: calc(22px * var(--sticky-ui-scale));
  height: calc(22px * var(--sticky-ui-scale));
  margin-left: calc(-2px * var(--sticky-ui-scale));
  padding: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  border: none;
  border-radius: calc(6px * var(--sticky-ui-scale));
  background: transparent;
  color: var(--sticky-text-faint);
  cursor: pointer;
  opacity: 0;
  transition: opacity 0.15s ease, color 0.15s ease, background-color 0.15s ease;
}

.todo-sticky-urgent-toggle svg {
  width: calc(14px * var(--sticky-ui-scale));
  height: calc(14px * var(--sticky-ui-scale));
}

.todo-sticky-row:hover .todo-sticky-urgent-toggle,
.todo-sticky-urgent-toggle:focus-visible {
  opacity: 1;
}

.todo-sticky-urgent-toggle:hover,
.todo-sticky-urgent-toggle:focus-visible {
  color: var(--urgent-text);
  background: var(--urgent-soft);
  outline: none;
}

.todo-sticky-urgent-toggle.active {
  color: var(--urgent-text);
}

.todo-sticky-urgent-toggle.active svg {
  fill: currentColor;
}

.todo-sticky-list.is-dragging .todo-sticky-urgent-toggle {
  opacity: 0;
}

/* 优先级（v3.2.7）：标题前的“高 / 中 / 低”标记，点击修改；没有优先级时悬停显示旗标按钮。 */
.todo-sticky-priority {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  gap: calc(3px * var(--sticky-ui-scale));
  height: calc(18px * var(--sticky-ui-scale));
  padding: 0 calc(5px * var(--sticky-ui-scale));
  border: 1px solid transparent;
  border-radius: calc(5px * var(--sticky-ui-scale));
  font: inherit;
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 700;
  line-height: 1;
  cursor: pointer;
  transition: filter 0.12s ease, border-color 0.12s ease;
}

.todo-sticky-priority::before {
  content: "";
  width: calc(5px * var(--sticky-ui-scale));
  height: calc(5px * var(--sticky-ui-scale));
  border-radius: 50%;
  background: currentColor;
}

.todo-sticky-priority:hover,
.todo-sticky-priority:focus-visible {
  border-color: currentColor;
  outline: none;
}

.todo-sticky-priority.is-p1 {
  background: var(--primary-soft);
  color: var(--primary-text);
}

.todo-sticky-priority.is-p2 {
  background: var(--warning-soft);
  color: var(--warning-text);
}

.todo-sticky-priority.is-p3 {
  background: var(--danger-soft);
  color: var(--danger-text);
}

.todo-sticky-row.is-checked .todo-sticky-priority {
  opacity: 0.5;
}

.todo-sticky-text + .todo-sticky-priority-toggle {
  margin-left: auto;
}

.todo-sticky-priority-toggle:hover,
.todo-sticky-priority-toggle:focus-visible {
  color: var(--warning-text);
  background: var(--warning-soft);
}

/* 行的进出与换位动画：完成后淡出并收起，新添加的淡入，拖动排序后平移到新位置。 */
.todo-row-move {
  transition: transform 0.22s ease;
}

.todo-row-enter-active {
  transition: opacity 0.22s ease, transform 0.22s ease;
}

.todo-row-enter-from {
  opacity: 0;
  transform: translateY(-4px);
}

.todo-row-leave-active {
  overflow: hidden;
  transition: opacity 0.36s ease, transform 0.36s ease, max-height 0.36s ease, min-height 0.36s ease,
    margin 0.36s ease;
}

.todo-row-leave-from {
  max-height: calc(48px * var(--sticky-ui-scale));
}

.todo-row-leave-to {
  opacity: 0;
  transform: translateX(calc(24px * var(--sticky-ui-scale)));
  max-height: 0;
  min-height: 0;
  margin: 0;
}

@keyframes todo-check-pop {
  0% {
    transform: scale(1);
  }
  45% {
    transform: scale(1.22);
  }
  100% {
    transform: scale(1);
  }
}

@keyframes todo-urgent-pulse {
  0%,
  100% {
    box-shadow: 0 0 0 0 var(--urgent-glow);
  }
  50% {
    box-shadow: 0 0 0 calc(3px * var(--sticky-ui-scale)) transparent;
  }
}

@media (prefers-reduced-motion: reduce) {
  .todo-sticky-urgent-badge,
  .todo-sticky-row.is-checked .todo-sticky-check {
    animation: none;
  }
}

/* 清单颜色：选择菜单在标题栏下方展开，靠右对齐。 */
.todo-sticky-color {
  margin-right: 0;
}

.todo-sticky-color-trigger.is-open {
  opacity: 1;
  background: var(--sticky-control-hover);
}

.todo-sticky-color-menu {
  top: calc(100% + 7px);
  bottom: auto;
  left: auto;
  right: 0;
}

.todo-sticky-empty {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 5px;
  padding: calc(34px * var(--sticky-ui-scale)) 0;
  color: var(--sticky-text-muted);
  font-size: calc(13px * var(--sticky-ui-scale));
  font-weight: 600;
}

.todo-sticky-empty-hint {
  color: var(--sticky-text-faint);
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 500;
}

/* 家庭待办（v3.2.27） */
.todo-sticky-group {
  position: relative;
  flex-shrink: 0;
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-top: calc(6px * var(--sticky-ui-scale));
  padding: calc(4px * var(--sticky-ui-scale)) calc(6px * var(--sticky-ui-scale)) 0;
  border-top: 1px solid var(--sticky-divider);
  user-select: none;
}

.todo-sticky-group-toggle {
  display: inline-flex;
  align-items: center;
  gap: calc(6px * var(--sticky-ui-scale));
  height: calc(24px * var(--sticky-ui-scale));
  padding: 0 calc(6px * var(--sticky-ui-scale)) 0 calc(2px * var(--sticky-ui-scale));
  border: none;
  border-radius: calc(6px * var(--sticky-ui-scale));
  background: transparent;
  color: var(--sticky-text-muted);
  font: inherit;
  font-size: calc(12px * var(--sticky-ui-scale));
  font-weight: 600;
  cursor: pointer;
}

.todo-sticky-group-toggle:hover,
.todo-sticky-group-toggle:focus-visible {
  background: var(--sticky-control-hover);
  color: var(--sticky-title);
  outline: none;
}

.todo-sticky-group-toggle svg {
  width: calc(12px * var(--sticky-ui-scale));
  height: calc(12px * var(--sticky-ui-scale));
  transition: transform 0.15s ease;
}

.todo-sticky-group-toggle[aria-expanded="true"] svg {
  transform: rotate(90deg);
}

.todo-sticky-person {
  flex-shrink: 0;
  width: calc(8px * var(--sticky-ui-scale));
  height: calc(8px * var(--sticky-ui-scale));
  border-radius: 50%;
  background: var(--tone);
}

.todo-sticky-space {
  flex-shrink: 1;
  min-width: calc(24px * var(--sticky-ui-scale));
  max-width: calc(84px * var(--sticky-ui-scale));
  margin-left: auto;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--sticky-text-faint);
  font-size: calc(11px * var(--sticky-ui-scale));
}

.todo-sticky-check:disabled {
  cursor: default;
  opacity: 0.5;
}

.todo-sticky-footer {
  height: calc(42px * var(--sticky-ui-scale));
  padding: 0 calc(10px * var(--sticky-ui-scale));
  background: rgba(0, 0, 0, 0.04);
}

.todo-sticky-input {
  width: 100%;
  min-width: 0;
  height: calc(28px * var(--sticky-ui-scale));
  padding: 0 calc(8px * var(--sticky-ui-scale));
  border: 1px solid transparent;
  border-radius: calc(7px * var(--sticky-ui-scale));
  background: transparent;
  color: var(--sticky-text);
  font-family: var(--font-sans);
  font-size: calc(12.5px * var(--sticky-ui-scale));
  outline: none;
  transition: background-color 0.14s ease, border-color 0.14s ease;
}

.todo-sticky-input:focus {
  background: var(--sticky-control-hover);
  border-color: var(--sticky-border);
}

.todo-sticky-input::placeholder {
  color: var(--sticky-text-faint);
}

.todo-sticky-toast {
  position: absolute;
  left: 50%;
  bottom: calc(50px * var(--sticky-ui-scale));
  transform: translateX(-50%);
  max-width: calc(100% - 28px);
  padding: 5px 11px;
  border: 1px solid var(--success-border);
  border-radius: 999px;
  background: var(--sticky-paper-top);
  color: var(--success-text);
  font-size: calc(11.5px * var(--sticky-ui-scale));
  font-weight: 600;
  box-shadow: var(--shadow-float);
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
  pointer-events: none;
}

.todo-sticky-toast.is-error {
  border-color: var(--danger-border);
  color: var(--danger-text);
}

.todo-sticky-menu {
  position: fixed;
  z-index: 30;
  display: flex;
  flex-direction: column;
  min-width: calc(116px * var(--sticky-ui-scale));
  padding: 4px;
  border: 1px solid var(--sticky-border);
  border-radius: 10px;
  background: var(--sticky-paper-top);
  box-shadow: var(--shadow-float);
  animation: menu-in 0.13s cubic-bezier(0.2, 0.9, 0.3, 1.1);
}

.todo-sticky-menu-priority {
  display: flex;
  flex-direction: column;
  gap: calc(4px * var(--sticky-ui-scale));
  padding: calc(4px * var(--sticky-ui-scale)) calc(6px * var(--sticky-ui-scale)) calc(6px * var(--sticky-ui-scale));
}

.todo-sticky-menu-label {
  color: var(--sticky-text-muted);
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 600;
}

.todo-sticky-menu-choices {
  display: flex;
  gap: calc(4px * var(--sticky-ui-scale));
}

.todo-sticky-menu-choice {
  flex: 1;
  min-width: calc(28px * var(--sticky-ui-scale));
  height: calc(24px * var(--sticky-ui-scale));
  padding: 0 calc(6px * var(--sticky-ui-scale));
  border: 1px solid var(--sticky-border);
  border-radius: 6px;
  background: transparent;
  color: var(--sticky-text);
  font: inherit;
  font-size: calc(12px * var(--sticky-ui-scale));
  font-weight: 600;
  cursor: pointer;
  transition: background-color 0.12s ease, border-color 0.12s ease, color 0.12s ease;
}

.todo-sticky-menu-choice:hover,
.todo-sticky-menu-choice:focus-visible {
  background: var(--sticky-control-hover);
  outline: none;
}

.todo-sticky-menu-choice.is-p3 {
  color: var(--danger-text);
}

.todo-sticky-menu-choice.is-p2 {
  color: var(--warning-text);
}

.todo-sticky-menu-choice.is-p1 {
  color: var(--primary-text);
}

.todo-sticky-menu-choice.active.is-p3 {
  border-color: var(--danger-border);
  background: var(--danger-soft);
}

.todo-sticky-menu-choice.active.is-p2 {
  border-color: var(--warning-border);
  background: var(--warning-soft);
}

.todo-sticky-menu-choice.active.is-p1 {
  border-color: var(--primary-border);
  background: var(--primary-soft);
}

.todo-sticky-menu-choice.active.is-p0 {
  border-color: var(--sticky-text-faint);
  background: var(--sticky-control-hover);
}

.todo-sticky-menu-divider {
  height: 1px;
  margin: 2px 4px 4px;
  background: var(--sticky-border);
}

.todo-sticky-menu-item {
  padding: calc(6px * var(--sticky-ui-scale)) calc(10px * var(--sticky-ui-scale));
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--sticky-text);
  font: inherit;
  font-size: calc(12.5px * var(--sticky-ui-scale));
  font-weight: 500;
  text-align: left;
  cursor: pointer;
  transition: background-color 0.12s ease, color 0.12s ease;
}

.todo-sticky-menu-item:hover,
.todo-sticky-menu-item:focus-visible {
  background: var(--sticky-control-hover);
  color: var(--sticky-title);
  outline: none;
}
</style>
