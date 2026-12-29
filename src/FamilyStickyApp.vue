<template>
  <div class="sticky-note-item-root" :style="rootStyle">
    <article v-if="state.note" class="paper-note paper-note-window family-sticky" :inert="preparingUpdate">
      <StickyResizeEdges />
      <header class="paper-note-header" data-tauri-drag-region :class="{ 'paper-note-header-pinned': pinned }">
        <div class="paper-note-heading" data-tauri-drag-region>
          <span class="family-sticky-mark" :title="`家庭待办：${state.note.spaceName}的人都能看到、修改`">家</span>
          <span class="paper-note-title-field" :data-value="state.title || '标题'">
            <input
              ref="titleInputRef"
              v-model="state.title"
              class="paper-note-title-input"
              type="text"
              placeholder="标题"
              :maxlength="MAX_TITLE"
              :readonly="readonly"
              :title="state.title"
              @mousedown.stop="onMouseDown"
              @keydown="onKeydown"
              @blur="onBlur"
              @input="scheduleSave"
            />
          </span>
        </div>
        <div class="paper-note-actions">
          <button class="paper-note-action copy" :class="{ 'is-copied': copied }" type="button" :title="copied ? '已复制' : '复制便签内容'" @mousedown.stop.prevent @click.stop="copyNote">
            <svg v-if="copied" viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12"></polyline>
            </svg>
            <svg v-else viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <rect x="9" y="9" width="11" height="11" rx="2"></rect>
              <path d="M5 15V6a2 2 0 0 1 2-2h9"></path>
            </svg>
          </button>
          <button class="paper-note-action pin" :class="{ active: pinned }" type="button" :title="pinned ? '取消锚定（取消置顶）' : '锚定便签（置顶，仍可拖动）'" @mousedown.stop.prevent @click.stop="togglePin">
            <StickyPinIcon />
          </button>
          <button class="paper-note-action complete" type="button" :title="readonly ? '离线时不能完成' : completeTitle" :disabled="readonly" @mousedown.stop.prevent @click.stop="complete">
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round">
              <polyline points="20 6 9 17 4 12"></polyline>
            </svg>
          </button>
          <button class="paper-note-close" type="button" title="关闭" @mousedown.stop.prevent @click.stop="close">
            <svg viewBox="0 0 24 24" aria-hidden="true" stroke="currentColor" fill="none" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">
              <line x1="18" y1="6" x2="6" y2="18"></line>
              <line x1="6" y1="6" x2="18" y2="18"></line>
            </svg>
          </button>
        </div>
      </header>
      <div v-if="state.ended && unsaved" class="family-sticky-alert" role="alert">
        <span>{{ state.ended === "gone" ? "这条待办已被删除，或你已不在这个家庭里。" : "这条待办已经完成。" }}你的文字还没有保存。</span>
        <div>
          <button type="button" class="button secondary" @click="copyAndClose">复制文字并关闭</button>
          <button type="button" class="button ghost" @click="hideNote">直接关闭</button>
        </div>
      </div>
      <div v-else-if="state.conflict" class="family-sticky-alert" role="alert">
        <span><strong>{{ state.conflict.by || "家人" }}</strong> 刚改过备注，你的改动还没有保存。</span>
        <div>
          <button type="button" class="button secondary" @click="keepMine">用我的</button>
          <button type="button" class="button secondary" @click="takeTheirs">用对方的（先复制我的文字）</button>
        </div>
      </div>
      <MarkdownNoteEditor
        ref="editorRef"
        v-model="state.content"
        class="paper-note-editor paper-note-editor-host"
        variant="ghost"
        :theme="light ? 'light' : 'dark'"
        :readonly="readonly"
        placeholder="备注，全家可见..."
        move-struck-lines
        move-checked-items
        @update:model-value="scheduleSave"
        @text-selection-change="hasTextSelection = $event"
      />
      <footer class="paper-note-footer">
        <div v-if="checklist" class="paper-note-progress" aria-hidden="true">
          <span class="paper-note-progress-fill" :style="{ width: `${(checklist.done / checklist.total) * 100}%` }"></span>
        </div>
        <div class="paper-note-format-actions">
          <div class="paper-note-color">
            <button class="paper-note-color-trigger" type="button" title="便签颜色（只在这台电脑上）" @mousedown.stop @click.stop="toggleColorMenu">
              <span class="sticky-color-dot" :class="stickyDotClass(color)"></span>
            </button>
            <div v-if="colorMenuOpen" class="paper-note-color-menu" role="menu" @mousedown.stop>
              <button
                v-for="option in STICKY_COLOR_OPTIONS"
                :key="option.value"
                class="paper-note-color-option"
                :class="{ active: resolveStickyColor(color) === option.value }"
                type="button"
                :title="option.label"
                @click.stop="chooseColor(option.value)"
              >
                <span class="sticky-color-dot" :class="stickyDotClass(option.value)"></span>
              </button>
            </div>
          </div>
          <NoteTextColorMenu
            v-model:open="textColorMenuOpen"
            :enabled="hasTextSelection && !readonly"
            @toggle="colorMenuOpen = false"
            @choose="value => editorRef?.setTextColor(value)"
          />
        </div>
        <span v-if="checklist" class="paper-note-progress-text" :title="`清单已完成 ${checklist.done} / ${checklist.total} 项`">{{ checklist.done }}/{{ checklist.total }}</span>
        <span class="paper-note-save-hint family-sticky-hint" :title="hint">{{ hint }}</span>
        <button
          class="family-sticky-info"
          :class="{ 'is-overdue': state.note.overdue }"
          type="button"
          title="时间、相关的人与重复在家庭日历里改，点击查看"
          @mousedown.stop
          @click.stop="showInCalendar"
        >
          <span class="family-sticky-person" :class="`tone-${state.note.color}`" aria-hidden="true"></span>
          <span>{{ info }}</span>
        </button>
      </footer>
    </article>
    <div v-else class="sticky-item-loading">载入便签...</div>
  </div>
</template>

<script setup lang="ts">
// 家庭便签窗口（v3.2.27）：标题与备注全家共用，时间、相关的人与重复在家庭日历里改；
// 位置、大小、颜色与锚定只存本机。编辑与冲突处理见 familySticky.ts。
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { api } from "./api";
import { copyText } from "./clipboard";
import MarkdownNoteEditor from "./components/MarkdownNoteEditor.vue";
import NoteTextColorMenu from "./components/NoteTextColorMenu.vue";
import StickyPinIcon from "./components/StickyPinIcon.vue";
import StickyResizeEdges from "./components/StickyResizeEdges.vue";
import { createStickySession, familyStickyWhen } from "./familySticky";
import { errorMessage } from "./format";
import { checklistProgress, markdownToCopyText } from "./markdown";
import { STICKY_COLOR_OPTIONS, resolveStickyColor, stickyDotClass } from "./stickies";
import { applyStickyColorClass, openFamilyCalendar, settleEditorInput, useStickyTitle, useStickyUi } from "./stickyWindow";
import { MAX_TITLE } from "./workbench/apps/family/logic";
import type { FamilyEntry, FamilyMutation } from "./workbench/apps/family/types";
import { family, FamilyApiError } from "./workbench/sdk";

const LABEL_PREFIX = "sticky-family-";
const AUTO_SAVE_IDLE_MS = 5000;

const windowRef = getCurrentWindow();
// 浏览器预览与端到端测试没有对应的窗口标签，用 `?entryId=`。
const entryId = windowRef.label.startsWith(LABEL_PREFIX)
  ? windowRef.label.slice(LABEL_PREFIX.length)
  : (new URLSearchParams(window.location.search).get("entryId") ?? "");

const { light, rootStyle, start: startUi, listenSafely } = useStickyUi();
const session = createStickySession({
  load: occurrence => api.getFamilySticky(entryId, occurrence),
  save: (note, patch) => family.request<FamilyMutation>("PATCH", `spaces/${note.spaceId}/entries/${note.entryId}`, patch),
  conflictOf: error => {
    if (!(error instanceof FamilyApiError) || error.status !== 409) return null;
    const body = error.body as { code?: string; entry?: FamilyEntry } | null;
    return body?.code === "NOTE_CONFLICT" && body.entry ? body.entry : null;
  },
  copy: copyText
});
const { state } = session;

const now = ref(new Date());
const readonly = computed(() => !state.note?.online);
const info = computed(() => {
  const note = state.note;
  return note ? [note.spaceName, note.who, familyStickyWhen(note, now.value)].filter(Boolean).join(" · ") : "";
});
const completeTitle = computed(() => (state.note?.repeating ? "完成这一次并关闭" : "标记完成并关闭"));
const checklist = computed(() => checklistProgress(state.content));

const editorRef = ref<InstanceType<typeof MarkdownNoteEditor> | null>(null);
const titleInputRef = ref<HTMLInputElement | null>(null);
const { onMouseDown, onKeydown, onBlur } = useStickyTitle(titleInputRef);
const hasTextSelection = ref(false);
const textColorMenuOpen = ref(false);
const colorMenuOpen = ref(false);

// ---------- 只存本机的状态 ----------

const pinned = ref(false);
const color = ref("");
watch(color, value => applyStickyColorClass(value), { immediate: true });
watch(
  () => state.note,
  note => {
    if (!note) return;
    pinned.value = note.pinned;
    color.value = note.stickyColor;
  }
);

const togglePin = async () => {
  const next = !pinned.value;
  try {
    await api.setFamilyStickyPinned(entryId, next);
    pinned.value = next;
  } catch (error) {
    console.warn("[family-sticky] 切换锚定失败", error);
  }
};

const toggleColorMenu = () => {
  textColorMenuOpen.value = false;
  colorMenuOpen.value = !colorMenuOpen.value;
};
const chooseColor = async (value: string) => {
  colorMenuOpen.value = false;
  const previous = color.value;
  color.value = value;
  try {
    await api.setFamilyStickyColor(entryId, value);
  } catch (error) {
    color.value = previous;
    console.warn("[family-sticky] 设置颜色失败", error);
  }
};
const closeMenus = () => {
  colorMenuOpen.value = false;
  textColorMenuOpen.value = false;
};

// ---------- 保存 ----------

const saveHint = ref("");
/** 有没保存的文字；编辑后、保存后更新（`session.dirty` 不是响应式的）。 */
const unsaved = ref(false);
const preparingUpdate = ref(false);
let saveTimer = 0;
let hintTimer = 0;
const hint = computed(() => {
  if (saveHint.value) return saveHint.value;
  return readonly.value ? (unsaved.value ? "保存失败，连上后重试" : "离线，只能查看") : "";
});

const showHint = (text: string, ms = 4000) => {
  saveHint.value = text;
  window.clearTimeout(hintTimer);
  hintTimer = window.setTimeout(() => (saveHint.value = ""), ms);
};

const save = async () => {
  window.clearTimeout(saveTimer);
  saveTimer = 0;
  const changed = session.dirty();
  let ok = false;
  try {
    ok = await session.save();
    if (ok && changed) showHint("已保存");
  } catch (error) {
    console.error("[family-sticky] 保存失败", error);
    showHint(`保存失败：${errorMessage(error)}`);
  }
  unsaved.value = session.dirty();
  return ok;
};

const scheduleSave = () => {
  unsaved.value = session.dirty();
  window.clearTimeout(saveTimer);
  if (unsaved.value) saveTimer = window.setTimeout(() => void save(), AUTO_SAVE_IDLE_MS);
};

/** 失去焦点或被隐藏时立即保存还在等待的修改。 */
const savePending = () => {
  editorRef.value?.flush();
  if (saveTimer) void save();
};
const handleVisibility = () => {
  if (document.visibilityState === "hidden") savePending();
};

const keepMine = async () => {
  try {
    if (await session.useMine()) showHint("已保存");
  } catch (error) {
    showHint(`保存失败：${errorMessage(error)}`);
  }
  unsaved.value = session.dirty();
};
const takeTheirs = async () => {
  editorRef.value?.flush();
  if (!(await session.useTheirs())) {
    showHint("复制失败，没有替换你的文字");
    return;
  }
  showHint("已换成对方的备注，你的文字在剪贴板里", 6000);
  scheduleSave();
};

// ---------- 关闭与完成 ----------

let busy = false;
const exclusively = async (action: () => Promise<void>) => {
  if (busy) return;
  busy = true;
  try {
    await action();
  } finally {
    busy = false;
  }
};

const hideNote = async () => {
  window.clearTimeout(saveTimer);
  saveTimer = 0;
  try {
    await api.closeFamilySticky(entryId);
  } catch (error) {
    console.error("[family-sticky] 关闭便签失败", error);
  }
};

const saveBeforeClose = async () => {
  await settleEditorInput(editorRef.value);
  if (await save()) return true;
  return window.confirm("便签内容还没有保存，仍要关闭吗？未保存的修改会丢失。");
};

const close = () =>
  exclusively(async () => {
    if (await saveBeforeClose()) await hideNote();
  });

const complete = () =>
  exclusively(async () => {
    const note = state.note;
    if (!note?.occurrence || !(await saveBeforeClose())) return;
    try {
      await family.request("POST", `spaces/${note.spaceId}/entries/${note.entryId}/complete`, { occurrence: note.occurrence, done: true });
      await hideNote();
    } catch (error) {
      alert(`标记完成失败：${errorMessage(error)}`);
    }
  });

const copyAndClose = async () => {
  const text = [state.title.trim(), markdownToCopyText(state.content)].filter(Boolean).join("\n");
  if (await copyText(text)) await hideNote();
  else showHint("复制失败");
};

const copied = ref(false);
const copyNote = async () => {
  editorRef.value?.flush();
  const text = markdownToCopyText(state.content) || state.title.trim();
  copied.value = Boolean(text) && (await copyText(text));
  if (!copied.value) showHint("复制失败");
  window.setTimeout(() => (copied.value = false), 1600);
};

const showInCalendar = async () => {
  const note = state.note;
  if (!note) return;
  try {
    await openFamilyCalendar({ spaceId: note.spaceId, page: "todos", entryId: note.entryId, occurrence: note.occurrence ?? undefined });
  } catch (error) {
    showHint(`打开失败：${errorMessage(error)}`);
  }
};

// ---------- 刷新 ----------

/** 做完了或内容不在了：没有未保存的文字就关闭；做完的先试着保存。 */
const settleEnded = async () => {
  if (!state.ended) return;
  editorRef.value?.flush();
  if (!session.dirty() || (state.ended === "done" && (await save()))) await hideNote();
  else unsaved.value = true;
};

const refresh = async (load: () => Promise<void>) => {
  try {
    editorRef.value?.flush();
    await load();
  } catch (error) {
    console.warn("[family-sticky] 读取便签失败", error);
    return;
  }
  unsaved.value = session.dirty();
  if (busy) return;
  if (state.ended) await settleEnded();
  // 断网期间没保存成的，连上后重试。
  else if (state.failed && !readonly.value && !state.conflict) void save();
};

let clockTimer = 0;
let stopPrepareQuit: (() => void) | null = null;

onMounted(async () => {
  window.addEventListener("mousedown", closeMenus);
  window.addEventListener("blur", savePending);
  window.addEventListener("pagehide", savePending);
  document.addEventListener("visibilitychange", handleVisibility);
  const uiReady = startUi();
  await listenSafely("family-changed", () => void refresh(session.refresh));
  await listenSafely("family-sticky-shown", () => void refresh(session.reopen));
  await listenSafely<{ phase: string }>("updater-status", ({ phase }) => {
    if (phase !== "installing") preparingUpdate.value = false;
  });
  try {
    stopPrepareQuit = await listen<string>(
      "updater-prepare-quit",
      async ({ payload }) => {
        let saved = false;
        try {
          await settleEditorInput(editorRef.value);
          preparingUpdate.value = true;
          saved = await save();
        } finally {
          await api.acknowledgeUpdaterQuit(payload, saved);
        }
      },
      { target: { kind: "WebviewWindow", label: windowRef.label } }
    );
  } catch (error) {
    console.warn("[family-sticky] 监听更新退出失败", error);
  }
  await refresh(session.refresh);
  await uiReady;
  // 走到第二天、过了截止时间时，时间说明与重复的那一次要重新算。
  clockTimer = window.setInterval(() => {
    now.value = new Date();
    void refresh(session.refresh);
  }, 60_000);
});

onBeforeUnmount(() => {
  stopPrepareQuit?.();
  window.clearInterval(clockTimer);
  window.clearTimeout(saveTimer);
  window.clearTimeout(hintTimer);
  window.removeEventListener("mousedown", closeMenus);
  window.removeEventListener("blur", savePending);
  window.removeEventListener("pagehide", savePending);
  document.removeEventListener("visibilitychange", handleVisibility);
});
</script>

<style scoped>
.family-sticky-mark {
  flex-shrink: 0;
  display: inline-flex;
  align-items: center;
  height: calc(18px * var(--sticky-ui-scale));
  margin-right: calc(6px * var(--sticky-ui-scale));
  padding: 0 calc(5px * var(--sticky-ui-scale));
  border-radius: calc(5px * var(--sticky-ui-scale));
  background: var(--primary-soft);
  color: var(--primary-text);
  font-size: calc(11px * var(--sticky-ui-scale));
  font-weight: 700;
}

.family-sticky-alert {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: calc(6px * var(--sticky-ui-scale));
  margin: calc(6px * var(--sticky-ui-scale)) calc(12px * var(--sticky-ui-scale)) 0;
  padding: calc(8px * var(--sticky-ui-scale)) calc(10px * var(--sticky-ui-scale));
  border: 1px solid var(--warning-border);
  border-radius: var(--radius-sm);
  background: var(--warning-soft);
  color: var(--warning-text);
  font-size: calc(12px * var(--sticky-ui-scale));
}

.family-sticky-alert > div {
  display: flex;
  flex-wrap: wrap;
  gap: calc(6px * var(--sticky-ui-scale));
}

.family-sticky-alert .button {
  height: calc(26px * var(--sticky-ui-scale));
  padding: 0 calc(10px * var(--sticky-ui-scale));
  font-size: calc(12px * var(--sticky-ui-scale));
}

/* 离线只读时仍要能滚动、选中文字。 */
.family-sticky :deep(.markdown-note-editor.is-readonly) {
  pointer-events: auto;
}

.paper-note-action:disabled {
  cursor: default;
  opacity: 0.4;
}

.family-sticky-hint {
  flex: 1 1 0;
  min-width: 0;
  overflow: hidden;
  text-align: right;
  text-overflow: ellipsis;
}

.family-sticky-info {
  display: inline-flex;
  align-items: center;
  flex: 0 1 auto;
  gap: calc(6px * var(--sticky-ui-scale));
  min-width: 0;
  height: calc(22px * var(--sticky-ui-scale));
  padding: 0 calc(8px * var(--sticky-ui-scale));
  border: 1px solid transparent;
  border-radius: 999px;
  background: transparent;
  color: var(--sticky-text-muted);
  font-family: var(--font-sans);
  font-size: calc(12px * var(--sticky-ui-scale));
  cursor: pointer;
}

.family-sticky-info > span:last-child {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.family-sticky-info:hover,
.family-sticky-info:focus-visible {
  background: var(--sticky-control-hover);
  color: var(--sticky-title);
  outline: none;
}

.family-sticky-info.is-overdue {
  border-color: var(--danger-border);
  background: var(--danger-soft);
  color: var(--danger-text);
}

.family-sticky-person {
  flex-shrink: 0;
  width: calc(8px * var(--sticky-ui-scale));
  height: calc(8px * var(--sticky-ui-scale));
  border-radius: 50%;
  background: var(--tone);
}
</style>
