<template>
  <div class="tab-panel">
    <div class="section-heading">
      <div class="section-title">便签</div>
      <span class="section-meta">显示中 {{ counts.showing }} · 共 {{ notes.length }} 张</span>
      <div class="segmented" role="radiogroup" aria-label="便签筛选">
        <button
          v-for="option in STICKY_FILTER_OPTIONS"
          :key="option.value"
          class="segmented-item"
          :class="{ active: filter === option.value }"
          type="button"
          role="radio"
          :aria-checked="filter === option.value"
          @click="filter = option.value"
        >
          {{ option.label }}
        </button>
      </div>
    </div>
    <div class="form-row compact filter-bar">
      <div class="search-field sticky-search">
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <circle cx="11" cy="11" r="6.5" />
          <path d="M16 16l4 4" />
        </svg>
        <input data-shortcut="search" class="input" v-model="keyword" placeholder="搜索便签标题或内容" />
        <button v-if="keyword" class="search-clear" type="button" title="清空" @click="keyword = ''">
          <svg viewBox="0 0 24 24" aria-hidden="true">
            <path d="M7 7l10 10M17 7L7 17" />
          </svg>
        </button>
      </div>
      <select class="select sticky-color-filter" v-model="colorFilter" title="按颜色筛选">
        <option value="all">全部颜色</option>
        <option v-for="option in STICKY_COLOR_OPTIONS" :key="option.value" :value="option.value">
          {{ option.label }}
        </option>
      </select>
      <button class="button secondary" type="button" title="桌面上常驻的全部待办列表" @click="openTodoSticky">便签集合</button>
      <button v-if="familyHidden" class="button secondary" type="button" title="便签集合里隐藏了家庭待办，点击恢复显示" @click="showFamilyTodos">显示家庭待办</button>
      <button class="button secondary" type="button" :disabled="busy" title="记事不进入便签集合与待办，完成后进入已办" @click="createNote(true)">新建记事</button>
      <button class="button" type="button" :disabled="busy" @click="createNote(false)">新建便签</button>
    </div>
    <div class="table-card">
      <div class="table-scroll table-scroll-no-x">
        <table class="table sticky-table">
          <thead>
            <tr>
              <th class="col-sticky-state">状态</th>
              <th class="col-desc">标题</th>
              <th class="col-note">内容</th>
              <th class="col-sticky-reminder">提醒</th>
              <th class="col-datetime">修改时间</th>
              <th class="col-sticky-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="item in stickyPage"
              :key="`${item.note.family?.spaceId ?? ''}/${item.note.taskId}`"
              class="table-row"
              @contextmenu.prevent.stop="openItemMenu($event, item)"
            >
              <td class="col-sticky-state">
                <span class="status-pill" :class="`sticky-${item.state}`">{{ STICKY_STATE_LABELS[item.state] }}</span>
              </td>
              <td class="col-desc cell-title" :title="item.note.title">
                <span class="sticky-title-cell">
                  <span
                    class="sticky-color-dot"
                    :class="stickyDotClass(item.note.color)"
                    :title="stickyColorLabel(item.note.color)"
                  ></span>
                  <span v-if="item.note.isNote" class="chip sticky-note-kind" title="记事便签：不进入便签集合与待办">记事</span>
                  <span v-if="item.note.family" class="chip sticky-note-kind" :title="`家庭待办：${item.note.family.spaceName}的人都能看到、修改`">家庭</span>
                  <button class="sticky-title-link" type="button" :disabled="busy" @click="bringToFront(item)">
                    {{ item.note.title || "（无标题）" }}
                  </button>
                </span>
              </td>
              <td class="col-note cell-muted" :class="{ 'cell-empty': !item.preview }" :title="item.preview">
                <span class="note-cell-with-progress">
                  <ChecklistProgress :content="item.note.content" />
                  <span class="note-cell-text">{{ item.preview || "-" }}</span>
                </span>
              </td>
              <td class="col-sticky-reminder">
                <span v-if="item.note.reminderTime" class="time-chip" :class="reminderTone(item.note.reminderTime)">
                  <svg viewBox="0 0 24 24" aria-hidden="true">
                    <circle cx="12" cy="12" r="8" />
                    <path d="M12 8v4l2.5 1.5" />
                  </svg>
                  {{ formatDateTime(item.note.reminderTime).slice(5, 16) }}
                </span>
                <span v-else class="cell-empty">-</span>
              </td>
              <td class="col-datetime cell-time" :title="formatDateTime(item.note.updatedAt)">
                {{ formatDateTime(item.note.updatedAt).slice(5, 16) }}
              </td>
              <td class="col-sticky-actions">
                <div class="row-actions">
                  <button class="button secondary" type="button" :disabled="busy" @click="bringToFront(item)">
                    {{ primaryActionLabel(item) }}
                  </button>
                  <button
                    v-if="item.state !== 'closed'"
                    class="button ghost"
                    type="button"
                    :disabled="busy"
                    @click="closeNote(item)"
                  >
                    关闭
                  </button>
                </div>
              </td>
            </tr>
            <tr v-if="!stickyPage.length" class="table-empty-row">
              <td colspan="6">
                <div class="table-empty">
                  <span class="table-empty-title">{{ emptyTitle }}</span>
                  <span class="table-empty-hint">{{ emptyHint }}</span>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <Pagination :total="list.length" :total-pages="totalPages" v-model:page-index="pageIndex" v-model:page-size="pageSize" />
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import ChecklistProgress from "../components/ChecklistProgress.vue";
import Pagination from "../components/Pagination.vue";
import { api } from "../api";
import { familyStickySummary } from "../familySticky";
import { errorMessage, formatDateTime, reminderTone } from "../format";
import {
  STICKY_FILTER_OPTIONS,
  STICKY_STATE_LABELS,
  STICKY_COLOR_OPTIONS,
  buildStickyList,
  resolveStickyColor,
  stickyDotClass,
  type StickyColorFilter,
  countStickyStates,
  type StickyFilter,
  type StickyListItem,
} from "../stickies";
import type { StickyNoteSummary, TodoStickyState } from "../types";
import { family } from "../workbench/sdk";
import { useAppData } from "../composables/useAppData";
import { useContextMenu } from "../composables/useContextMenu";
import { useDialogs } from "../composables/useDialogs";
import { openFamilyApp, useFamily } from "../composables/useFamily";
import { usePagination } from "../composables/usePagination";

const { activeTasks, dataVersion, refreshAll } = useAppData();
const { showContextMenu } = useContextMenu();
const { confirmAction, openTaskEditor } = useDialogs();

const ownNotes = ref<StickyNoteSummary[]>([]);
// 家庭便签（v3.2.27）：打开着的，以及与自己有关、写过备注且没完成的家庭待办。
const familyNotes = ref<StickyNoteSummary[]>([]);
const notes = computed(() => [...ownNotes.value, ...familyNotes.value]);
const keyword = ref("");
const filter = ref<StickyFilter>("all");
const busy = ref(false);

const counts = computed(() => countStickyStates(notes.value));
const colorFilter = ref<StickyColorFilter>("all");
const list = computed(() => buildStickyList(notes.value, keyword.value, filter.value, colorFilter.value));
const listKey = computed(() => `${keyword.value}|${filter.value}|${colorFilter.value}`);
const stickyColorLabel = (color?: string | null) =>
  STICKY_COLOR_OPTIONS.find(option => option.value === resolveStickyColor(color))?.label ?? "";
const { pageIndex, pageSize, totalPages, page: stickyPage } = usePagination(list, listKey);

const emptyTitle = computed(() => {
  if (keyword.value.trim()) {
    return "没有匹配的便签";
  }
  if (filter.value === "notes" && notes.value.length) return "还没有记事便签";
  return notes.value.length ? "没有符合筛选的便签" : "还没有便签";
});
const emptyHint = computed(() =>
  keyword.value.trim() || notes.value.length
    ? "换个关键词或筛选试试"
    : "点击“新建便签”，或在待办上右键“打开便签卡片”",
);

const primaryActionLabel = (item: StickyListItem) =>
  item.state === "showing" ? "置前" : item.state === "hidden" ? "显示" : "打开";

const loadNotes = async () => {
  try {
    ownNotes.value = await api.listStickyNoteSummaries();
  } catch (error) {
    console.error("[stickies] 读取便签列表失败", error);
  }
  try {
    familyNotes.value = (await api.listFamilyStickies()).map(familyStickySummary);
  } catch (error) {
    console.error("[stickies] 读取家庭便签失败", error);
  }
};

// 便签集合里隐藏了家庭待办时，在这里恢复（v3.2.27）；没有家庭时不显示。
const { boards } = useFamily();
const hideFamily = ref(false);
const familyHidden = computed(() => hideFamily.value && boards.value.length > 0);
const applyTodoSticky = (state: TodoStickyState) => (hideFamily.value = Boolean(state.hideFamily));
const showFamilyTodos = async () => {
  try {
    applyTodoSticky(await api.setTodoStickyFamily(true));
  } catch (error) {
    alert(`操作失败：${errorMessage(error)}`);
  }
};

watch(dataVersion, loadNotes, { immediate: true });

const withBusy = async (action: () => Promise<void>) => {
  busy.value = true;
  try {
    await action();
  } catch (error) {
    alert(`操作失败：${errorMessage(error)}`);
  } finally {
    busy.value = false;
    await loadNotes();
  }
};

/** 已打开的便签只显示并置前（不写库）；已关闭的重新打开。 */
const bringToFront = (item: StickyListItem) =>
  withBusy(async () => {
    if (item.note.family) {
      await api.openFamilySticky(item.note.taskId);
    } else if (item.state === "closed") {
      await api.openStickyNote({ taskId: item.note.taskId });
    } else {
      await api.showStickyNote(item.note.taskId);
    }
  });

const closeNote = (item: StickyListItem) =>
  withBusy(() => (item.note.family ? api.closeFamilySticky(item.note.taskId) : api.closeStickyNote(item.note.taskId)));

// 便签集合（v2.2.4 的待办清单便签，v3.2.3 改名）。
const openTodoSticky = async () => {
  try {
    await api.openTodoSticky();
  } catch (error) {
    alert(`打开便签集合失败：${errorMessage(error)}`);
  }
};

const createNote = (isNote: boolean) =>
  withBusy(async () => {
    await api.createStickyNote({ isNote });
    await refreshAll();
  });

// 转为记事 / 转为待办（v3.2.5）。
const toggleNoteKind = (item: StickyListItem) =>
  withBusy(async () => {
    await api.setTaskNote(item.note.taskId, !item.note.isNote);
    await refreshAll();
  });

// 便签窗口里的编辑可能还没保存，只允许清空已关闭的便签；重新打开时窗口会载入清空后的内容。
const confirmClearContent = (item: StickyListItem) => {
  confirmAction({
    title: "清空便签内容",
    message: `确定要清空“${item.note.title || "（无标题）"}”的便签内容吗？待办本身会保留。`,
    action: () =>
      withBusy(async () => {
        await api.saveStickyNoteContent({ taskId: item.note.taskId, content: "" });
        await refreshAll();
      }),
  });
};

const confirmDelete = (item: StickyListItem) => {
  confirmAction({
    message: `确定要删除“${item.note.title || "（无标题）"}”吗？便签与所属待办会一起进入回收站。`,
    action: () =>
      withBusy(async () => {
        // 后端删除待办时会一并收起它的便签窗口。
        await api.deleteTask(item.note.taskId);
        await refreshAll();
      }),
  });
};

const openFamilyMenu = (event: MouseEvent, item: StickyListItem) => {
  const { taskId: entryId } = item.note;
  const { spaceId, occurrence, date } = item.note.family!;
  showContextMenu(event, [
    { label: primaryActionLabel(item), action: () => void bringToFront(item) },
    ...(item.state !== "closed" ? [{ label: "关闭", action: () => void closeNote(item) }] : []),
    ...(occurrence
      ? [
          {
            label: "标记完成",
            action: () =>
              void withBusy(async () => {
                await family.request("POST", `spaces/${spaceId}/entries/${entryId}/complete`, { occurrence, done: true });
              })
          }
        ]
      : []),
    {
      label: "在家庭日历中查看",
      action: () =>
        void openFamilyApp({ app: "family", spaceId, page: "todos", date: date ?? undefined, entryId, occurrence: occurrence ?? undefined })
    }
  ]);
};

const openItemMenu = (event: MouseEvent, item: StickyListItem) => {
  if (item.note.family) return openFamilyMenu(event, item);
  const task = activeTasks.value.find(candidate => candidate.id === item.note.taskId);
  showContextMenu(event, [
    { label: primaryActionLabel(item), action: () => void bringToFront(item) },
    ...(item.state !== "closed" ? [{ label: "关闭", action: () => void closeNote(item) }] : []),
    ...(task ? [{ label: item.note.isNote ? "编辑" : "编辑待办", action: () => openTaskEditor(task) }] : []),
    {
      label: item.note.isNote ? "转为待办（加入便签集合）" : "转为记事（移出便签集合）",
      action: () => void toggleNoteKind(item),
    },
    ...(item.state === "closed" && item.note.content.trim()
      ? [{ label: "清空内容", action: () => confirmClearContent(item) }]
      : []),
    { label: "删除", action: () => confirmDelete(item), danger: true },
  ]);
};

// 便签窗口里关闭、托盘“隐藏/显示全部便签”都会发出该事件；切回主窗口时也刷新一次。
const unlisteners: Array<() => void> = [];
const handleWindowFocus = () => void loadNotes();

onMounted(async () => {
  window.addEventListener("focus", handleWindowFocus);
  try {
    applyTodoSticky(await api.getTodoStickyState());
  } catch (error) {
    console.error("[stickies] 读取便签集合状态失败", error);
  }
  try {
    unlisteners.push(await listen("sticky-note-changed", () => void loadNotes()));
    unlisteners.push(await listen("family-changed", () => void loadNotes()));
    unlisteners.push(await listen<TodoStickyState>("todo-sticky-changed", event => applyTodoSticky(event.payload)));
  } catch (error) {
    console.error("[stickies] 监听便签变更失败", error);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("focus", handleWindowFocus);
  unlisteners.forEach(stop => stop());
});
</script>
