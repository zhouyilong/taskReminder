<template>
  <div
    class="markdown-note-editor"
    :class="[`variant-${variant}`, `theme-${theme}`, { 'is-readonly': readonly }]"
    @mousedown.stop
    @contextmenu="handleContextMenu"
  >
    <div ref="editorRoot" class="markdown-note-editor-root"></div>
    <Teleport to="body">
      <div
        v-if="menu.open"
        ref="menuRef"
        class="md-context-menu"
        role="menu"
        aria-label="插入 Markdown 语法"
        :style="{ left: `${menu.x}px`, top: `${menu.y}px` }"
        @mousedown.stop.prevent
        @contextmenu.prevent.stop
      >
        <template v-if="menu.selectedText">
          <button
            class="md-context-menu-item"
            type="button"
            role="menuitem"
            @click="copySelection"
          >
            <span>复制</span>
          </button>
          <div class="md-context-menu-divider" role="separator"></div>
        </template>
        <div class="md-context-menu-group" role="group" aria-label="标题">
          <span class="md-context-menu-label">标题</span>
          <div class="md-context-menu-chips">
            <button
              v-for="item in MARKDOWN_HEADING_MENU_ITEMS"
              :key="item.action"
              class="md-context-menu-chip"
              type="button"
              role="menuitem"
              :title="item.label"
              :aria-label="item.label"
              @click="applyMenuAction(item.action)"
            >
              {{ item.syntax }}
            </button>
          </div>
        </div>
        <div class="md-context-menu-divider" role="separator"></div>
        <button
          v-for="item in MARKDOWN_BLOCK_MENU_ITEMS"
          :key="item.action"
          class="md-context-menu-item"
          type="button"
          role="menuitem"
          @click="applyMenuAction(item.action)"
        >
          <span>{{ item.label }}</span>
          <span class="md-context-menu-syntax">{{ item.syntax }}</span>
        </button>
        <div class="md-context-menu-divider" role="separator"></div>
        <div class="md-context-menu-group" role="group" aria-label="文本格式">
          <span class="md-context-menu-label">格式</span>
          <div class="md-context-menu-chips">
            <button
              v-for="item in MARKDOWN_INLINE_MENU_ITEMS"
              :key="item.action"
              class="md-context-menu-chip"
              :class="`is-${item.action}`"
              type="button"
              role="menuitem"
              :title="item.label"
              :aria-label="item.label"
              @click="applyMenuAction(item.action)"
            >
              {{ item.syntax }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>

<script setup lang="ts">
import { Crepe } from "@milkdown/crepe";
import { editorViewCtx } from "@milkdown/kit/core";
import { nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from "vue";
import "@milkdown/crepe/theme/common/style.css";
import { copyText } from "../clipboard";
import { isUserMarkdownChange, type MarkdownBaselineState } from "../markdownBaseline";
import {
  MARKDOWN_BLOCK_MENU_ITEMS,
  MARKDOWN_HEADING_MENU_ITEMS,
  MARKDOWN_INLINE_MENU_ITEMS,
  placeCaretAtContextMenu,
  runMarkdownAction,
  type MarkdownInsertAction
} from "../markdownEditorActions";
import { noteTextColorSchema, remarkNoteTextColor, type NoteTextColor } from "../noteTextColor";
import { stickyChecklist } from "../stickyChecklist";
import { stickyStrikeThrough } from "../stickyStrikeThrough";

const props = withDefaults(defineProps<{
  modelValue: string;
  placeholder?: string;
  readonly?: boolean;
  theme?: "light" | "dark";
  variant?: "card" | "ghost";
  moveStruckLines?: boolean;
  moveCheckedItems?: boolean;
  contextMenu?: boolean;
}>(), {
  placeholder: "",
  readonly: false,
  theme: "dark",
  variant: "card",
  contextMenu: true
});

const emit = defineEmits<{
  "update:modelValue": [value: string];
  "text-selection-change": [hasText: boolean];
}>();

const editorRoot = ref<HTMLDivElement | null>(null);
const crepe = shallowRef<Crepe | null>(null);
const menuRef = ref<HTMLDivElement | null>(null);
const menu = reactive({ open: false, x: 0, y: 0, selectedText: "" });
const currentMarkdown = ref(props.modelValue ?? "");
let lastEmittedMarkdown = props.modelValue ?? "";
let buildToken = 0;
// 当前编辑器实例的载入基准，flush() 用它判断是否是用户修改。
let activeBaseline: MarkdownBaselineState | null = null;

const destroyEditor = async () => {
  const instance = crepe.value;
  crepe.value = null;
  emit("text-selection-change", false);
  if (instance) {
    await instance.destroy();
  }
  if (editorRoot.value) {
    editorRoot.value.innerHTML = "";
  }
};

const buildEditor = async (markdown: string) => {
  const token = ++buildToken;
  await nextTick();
  if (!editorRoot.value) {
    return;
  }

  await destroyEditor();
  if (token !== buildToken || !editorRoot.value) {
    return;
  }

  const instance = new Crepe({
    root: editorRoot.value,
    defaultValue: markdown,
    features: {
      [Crepe.Feature.ImageBlock]: false,
      [Crepe.Feature.Latex]: false,
      [Crepe.Feature.Table]: false
    },
    featureConfigs: {
      [Crepe.Feature.Placeholder]: {
        text: props.placeholder,
        mode: "doc"
      }
    }
  });
  instance.editor.use(remarkNoteTextColor).use(noteTextColorSchema);
  if (props.moveStruckLines) instance.editor.use(stickyStrikeThrough);
  if (props.moveCheckedItems) instance.editor.use(stickyChecklist);

  // 载入内容的重新序列化不算修改（见 markdownBaseline.ts），否则打开便签就会自动保存一次。
  const baselineState: MarkdownBaselineState = { ready: false, baseline: null, userEdited: false };
  activeBaseline = baselineState;
  instance.on(listener => {
    listener.selectionUpdated((ctx, selection) => {
      if (!baselineState.ready || token !== buildToken) return;
      const { from, to } = selection;
      const { doc } = ctx.get(editorViewCtx).state;
      emit("text-selection-change", from !== to && !!doc.textBetween(from, to).trim());
    });
    listener.markdownUpdated((_ctx, nextMarkdown) => {
      currentMarkdown.value = nextMarkdown;
      if (!isUserMarkdownChange(baselineState, nextMarkdown)) {
        return;
      }
      baselineState.userEdited = true;
      lastEmittedMarkdown = nextMarkdown;
      emit("update:modelValue", nextMarkdown);
    });
  });

  await instance.create();
  if (token !== buildToken) {
    await instance.destroy();
    return;
  }

  instance.setReadonly(props.readonly);
  crepe.value = instance;
  currentMarkdown.value = instance.getMarkdown();
  lastEmittedMarkdown = currentMarkdown.value;
  baselineState.baseline = currentMarkdown.value;
  baselineState.ready = true;
};

const closeContextMenu = () => {
  menu.open = false;
  menu.selectedText = "";
};

const handleMenuKeydown = (event: KeyboardEvent) => {
  if (event.key === "Escape" && menu.open) {
    event.preventDefault();
    closeContextMenu();
  }
};

const handleContextMenu = async (event: MouseEvent) => {
  if (props.readonly || !props.contextMenu || !crepe.value) return;
  event.preventDefault();
  event.stopPropagation();
  let selectedText = "";
  crepe.value.editor.action(ctx => {
    const view = ctx.get(editorViewCtx);
    placeCaretAtContextMenu(view, event.clientX, event.clientY);
    const { from, to } = view.state.selection;
    if (from !== to) {
      selectedText = view.state.doc.textBetween(from, to, "\n");
    }
  });
  menu.open = true;
  menu.x = event.clientX;
  menu.y = event.clientY;
  menu.selectedText = selectedText;
  await nextTick();
  if (menuRef.value) {
    const margin = 6;
    menu.x = Math.max(margin, Math.min(menu.x, window.innerWidth - menuRef.value.offsetWidth - margin));
    menu.y = Math.max(margin, Math.min(menu.y, window.innerHeight - menuRef.value.offsetHeight - margin));
  }
};

const applyMenuAction = (action: MarkdownInsertAction) => {
  closeContextMenu();
  if (props.readonly) return;
  crepe.value?.editor.action(ctx => runMarkdownAction(ctx, action));
};

const copySelection = async () => {
  const text = menu.selectedText;
  closeContextMenu();
  if (text) await copyText(text);
};

onMounted(() => {
  window.addEventListener("mousedown", closeContextMenu);
  window.addEventListener("keydown", handleMenuKeydown);
  window.addEventListener("blur", closeContextMenu);
  window.addEventListener("scroll", closeContextMenu, true);
  void buildEditor(props.modelValue ?? "");
});

/**
 * 立即同步编辑器的当前内容（v2.2）：Milkdown 的 markdownUpdated 有 200ms 防抖，输入后马上提交会丢掉
 * 最后的输入。提交前调用，内容有用户修改时同步发出 update:modelValue（父组件的 v-model 随即更新）。
 */
const flush = () => {
  const instance = crepe.value;
  if (!instance || !activeBaseline) {
    return;
  }
  const nextMarkdown = instance.getMarkdown();
  currentMarkdown.value = nextMarkdown;
  if (nextMarkdown === lastEmittedMarkdown || !isUserMarkdownChange(activeBaseline, nextMarkdown)) {
    return;
  }
  activeBaseline.userEdited = true;
  lastEmittedMarkdown = nextMarkdown;
  emit("update:modelValue", nextMarkdown);
};

/** 把光标放进正文末尾（v2.2.5）；编辑器还在创建时等它就绪（最多约 2 秒）。 */
const focus = async () => {
  for (let i = 0; i < 40 && !crepe.value; i += 1) {
    await new Promise(resolve => window.setTimeout(resolve, 50));
  }
  await nextTick();
  const element = editorRoot.value?.querySelector<HTMLElement>(".ProseMirror[contenteditable='true'], [contenteditable='true']");
  if (!element) return;
  element.focus();
  const selection = window.getSelection();
  if (selection) {
    selection.selectAllChildren(element);
    selection.collapseToEnd();
  }
};

const setTextColor = (color: NoteTextColor | null) => {
  if (props.readonly) return;
  crepe.value?.editor.action(ctx => {
    const view = ctx.get(editorViewCtx);
    const { selection: { from, to }, tr } = view.state;
    if (from === to) return;
    const type = noteTextColorSchema.type(ctx);
    if (color) {
      tr.addMark(from, to, type.create({ color }));
    } else {
      tr.removeMark(from, to, type);
    }
    if (tr.docChanged) view.dispatch(tr);
    view.focus();
  });
};

defineExpose({ flush, focus, setTextColor });

onBeforeUnmount(() => {
  window.removeEventListener("mousedown", closeContextMenu);
  window.removeEventListener("keydown", handleMenuKeydown);
  window.removeEventListener("blur", closeContextMenu);
  window.removeEventListener("scroll", closeContextMenu, true);
  buildToken += 1;
  void destroyEditor();
});

watch(() => props.readonly, value => {
  crepe.value?.setReadonly(value);
});

watch(() => props.modelValue, value => {
  const nextMarkdown = value ?? "";
  if (nextMarkdown === lastEmittedMarkdown || nextMarkdown === currentMarkdown.value) {
    return;
  }
  currentMarkdown.value = nextMarkdown;
  void buildEditor(nextMarkdown);
});

watch(() => props.placeholder, () => {
  if (!crepe.value) {
    return;
  }
  void buildEditor(props.modelValue ?? "");
});
</script>

<style scoped>
.markdown-note-editor {
  --md-editor-padding-x: 14px;
  --md-editor-padding-y: 12px;
  position: relative;
  width: 100%;
  height: 100%;
  min-height: 136px;
  overflow: hidden;
  color: inherit;
}

.markdown-note-editor.variant-card {
  border: 1px solid var(--border);
  border-radius: var(--radius-xs);
  background: var(--bg-panel, var(--bg-base));
  transition:
    border-color 0.16s ease,
    box-shadow 0.16s ease,
    background-color 0.16s ease;
}

.markdown-note-editor.variant-card:hover {
  border-color: var(--border-strong);
}

.markdown-note-editor.variant-card:focus-within {
  border-color: var(--primary);
  box-shadow: 0 0 0 3px var(--focus-ring);
}

.markdown-note-editor.variant-ghost {
  min-height: 0;
  background: transparent;
}

.markdown-note-editor-root {
  width: 100%;
  height: 100%;
  min-height: inherit;
}

.markdown-note-editor :deep(.milkdown) {
  height: 100%;
  color: inherit;
  background: transparent;
  font-family: inherit;
  --crepe-font-default: "Source Han Sans SC", "PingFang SC", "Noto Sans SC", "Segoe UI", sans-serif;
  --crepe-font-title: "Source Han Sans SC", "PingFang SC", "Noto Sans SC", "Segoe UI", sans-serif;
  --crepe-font-code: "JetBrains Mono", "Cascadia Code", "Consolas", monospace;
}

.markdown-note-editor :deep(.milkdown) {
  --crepe-color-background: var(--bg-input);
  --crepe-color-on-background: var(--text-base);
  --crepe-color-surface: var(--bg-elevated);
  --crepe-color-surface-low: var(--bg-muted);
  --crepe-color-on-surface: var(--text-title);
  --crepe-color-on-surface-variant: var(--text-muted);
  --crepe-color-outline: var(--text-faint);
  --crepe-color-primary: var(--primary-text);
  --crepe-color-secondary: var(--primary-soft);
  --crepe-color-on-secondary: var(--primary-text);
  --crepe-color-inverse: var(--text-title);
  --crepe-color-on-inverse: var(--bg-surface);
  --crepe-color-inline-code: var(--danger-text);
  --crepe-color-error: var(--danger-text);
  --crepe-color-hover: var(--bg-hover);
  --crepe-color-selected: var(--primary-soft);
  --crepe-color-inline-area: var(--bg-muted);
  --crepe-shadow-1: var(--shadow-card-hover);
  --crepe-shadow-2: var(--shadow-float);
}

.markdown-note-editor :deep(.milkdown .crepe-placeholder) {
  font-style: normal;
}

.markdown-note-editor :deep(.milkdown .ProseMirror) {
  min-height: inherit;
  padding: var(--md-editor-padding-y) var(--md-editor-padding-x);
  outline: none;
  white-space: pre-wrap;
}

.markdown-note-editor.variant-ghost :deep(.milkdown .ProseMirror) {
  padding: var(--md-ghost-padding, 14px 20px 18px);
}

.markdown-note-editor :deep(.milkdown .ProseMirror h1),
.markdown-note-editor :deep(.milkdown .ProseMirror h2),
.markdown-note-editor :deep(.milkdown .ProseMirror h3),
.markdown-note-editor :deep(.milkdown .ProseMirror h4),
.markdown-note-editor :deep(.milkdown .ProseMirror h5),
.markdown-note-editor :deep(.milkdown .ProseMirror h6) {
  line-height: 1.3;
}

.markdown-note-editor :deep(.milkdown .ProseMirror pre) {
  border-radius: var(--radius);
}

.markdown-note-editor :deep(.milkdown .ProseMirror code) {
  border-radius: var(--radius-xs);
}

.markdown-note-editor :deep(.milkdown .ProseMirror ul[data-type="taskList"]) {
  padding-left: 0.2rem;
}

.markdown-note-editor.variant-ghost :deep(.milkdown .milkdown-toolbar) {
  z-index: 8;
}

.markdown-note-editor.is-readonly {
  pointer-events: none;
}
</style>
