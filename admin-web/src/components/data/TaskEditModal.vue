<template>
  <Modal :open="Boolean(task)" :title="editable ? '编辑待办' : '待办详情'" size="lg" @close="emit('close')">
    <template v-if="task">
      <p v-if="task.deletedAt" class="notice" style="margin-bottom: 14px">该待办在回收站中，恢复后才能编辑。</p>
      <form id="task-form" class="stack" @submit.prevent="submit">
        <div class="form-grid">
          <label class="field span-2">
            <span class="field-label">内容</span>
            <textarea v-model="draft.description" class="textarea" rows="2" :disabled="!editable" required />
          </label>
          <label class="field">
            <span class="field-label">提醒时间</span>
            <input v-model="draft.reminderTime" class="input" type="datetime-local" :disabled="!editable" />
          </label>
          <label class="field">
            <span class="field-label">截止时间</span>
            <input v-model="draft.dueAt" class="input" type="datetime-local" :disabled="!editable" />
          </label>
          <label class="field">
            <span class="field-label">标签（逗号或空格分隔）</span>
            <input v-model="draft.tags" class="input" :disabled="!editable" />
          </label>
          <label class="field">
            <span class="field-label">项目</span>
            <input v-model="draft.project" class="input" :disabled="!editable" />
          </label>
          <label class="field">
            <span class="field-label">优先级</span>
            <select v-model.number="draft.priority" class="select" :disabled="!editable">
              <option v-for="option in PRIORITY_OPTIONS" :key="option.value" :value="option.value">{{ option.label }}</option>
            </select>
          </label>
          <label class="field">
            <span class="field-label">便签颜色</span>
            <select v-model="draft.stickyColor" class="select" :disabled="!editable">
              <option v-for="option in colorOptions" :key="option.value" :value="option.value">{{ option.label }}</option>
            </select>
          </label>
          <div class="field span-2 inline-checks">
            <label class="check">
              <input v-model="draft.completed" type="checkbox" :disabled="!editable || !knownStatus" />
              已完成
            </label>
            <label class="check">
              <input v-model="draft.urgent" type="checkbox" :disabled="!editable" />
              加急
            </label>
          </div>
          <div class="field span-2">
            <div class="sticky-head">
              <span class="field-label">便签内容（Markdown）</span>
              <div v-if="editable" class="segmented">
                <button type="button" class="seg" :class="{ 'is-active': !editingSource }" @click="editingSource = false">预览</button>
                <button type="button" class="seg" :class="{ 'is-active': editingSource }" @click="editingSource = true">编辑源码</button>
              </div>
            </div>
            <textarea v-if="editable && editingSource" v-model="draft.stickyContent" class="textarea mono" rows="10" />
            <MarkdownView v-else :source="draft.stickyContent" />
          </div>
        </div>

        <details class="meta">
          <summary>元数据</summary>
          <dl class="kv">
            <dt>ID</dt>
            <dd class="mono">{{ task.id }}</dd>
            <dt>类型 / 状态</dt>
            <dd>{{ task.type }} / {{ task.status }}</dd>
            <dt>创建时间</dt>
            <dd>{{ formatBusinessTime(task.createdAt) }}</dd>
            <dt>完成时间</dt>
            <dd>{{ formatBusinessTime(task.completedAt) }}</dd>
            <dt>更新时间</dt>
            <dd>{{ task.updatedAt ?? "-" }}</dd>
            <dt>删除时间</dt>
            <dd>{{ task.deletedAt ?? "-" }}</dd>
            <dt>便签窗口</dt>
            <dd>{{ task.stickyIsOpen ? "已打开" : "未打开" }} · {{ Math.round(task.stickyWidth) }}×{{ Math.round(task.stickyHeight) }}</dd>
          </dl>
        </details>
        <p v-if="error" class="notice is-danger">{{ error }}</p>
      </form>
    </template>
    <template #footer>
      <button class="btn" type="button" @click="emit('close')">{{ editable ? "取消" : "关闭" }}</button>
      <button v-if="editable" class="btn btn-primary" type="submit" form="task-form" :disabled="saving">
        {{ saving ? "保存中…" : "保存" }}
      </button>
    </template>
  </Modal>
</template>

<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import Modal from "../Modal.vue";
import MarkdownView from "../MarkdownView.vue";
import { dataApi } from "../../api/endpoints";
import { ApiError, errorMessage } from "../../api/client";
import { useToast } from "../../composables/useToast";
import type { TaskPatch, TaskRow } from "../../types";
import { formatBusinessTime, fromDatetimeLocal, parseTagInput, splitTags, toDatetimeLocal } from "../../utils/format";
import { PRIORITY_OPTIONS, STICKY_COLOR_OPTIONS } from "../../utils/labels";

const props = defineProps<{ userId: string; task: TaskRow | null; canEdit: boolean }>();
const emit = defineEmits<{ close: []; saved: [TaskRow] }>();

const toast = useToast();
const saving = ref(false);
const error = ref("");
const editingSource = ref(false);
const draft = reactive({
  description: "",
  reminderTime: "",
  dueAt: "",
  tags: "",
  project: "",
  priority: 0,
  stickyColor: "",
  completed: false,
  urgent: false,
  stickyContent: ""
});

const editable = computed(() => props.canEdit && Boolean(props.task) && !props.task?.deletedAt);
const knownStatus = computed(() => props.task?.status === "PENDING" || props.task?.status === "COMPLETED");
const colorOptions = computed(() => {
  const current = props.task?.stickyColor ?? "";
  return STICKY_COLOR_OPTIONS.some((o) => o.value === current)
    ? STICKY_COLOR_OPTIONS
    : [...STICKY_COLOR_OPTIONS, { value: current, label: `${current}（新版本颜色）` }];
});

watch(
  () => props.task,
  (task) => {
    if (!task) return;
    error.value = "";
    editingSource.value = false;
    Object.assign(draft, {
      description: task.description,
      reminderTime: toDatetimeLocal(task.reminderTime),
      dueAt: toDatetimeLocal(task.dueAt),
      tags: splitTags(task.tags).join(", "),
      project: task.project,
      priority: task.priority,
      stickyColor: task.stickyColor,
      completed: task.status === "COMPLETED",
      urgent: task.urgent,
      stickyContent: task.stickyContent
    });
  }
);

/** 只提交有变化的字段，避免覆盖用户在桌面端同时修改的其他字段。 */
function buildPatch(task: TaskRow): TaskPatch {
  const patch: TaskPatch = { expectedUpdatedAt: task.updatedAt };
  if (draft.description.trim() !== task.description) patch.description = draft.description.trim();
  if (draft.reminderTime !== toDatetimeLocal(task.reminderTime)) patch.reminderTime = fromDatetimeLocal(draft.reminderTime);
  if (draft.dueAt !== toDatetimeLocal(task.dueAt)) patch.dueAt = fromDatetimeLocal(draft.dueAt);
  const tags = parseTagInput(draft.tags);
  if (tags.join(",") !== splitTags(task.tags).join(",")) patch.tags = tags;
  if (draft.project.trim() !== task.project) patch.project = draft.project.trim();
  if (draft.priority !== task.priority) patch.priority = draft.priority;
  if (draft.stickyColor !== task.stickyColor) patch.stickyColor = draft.stickyColor;
  if (draft.urgent !== task.urgent) patch.urgent = draft.urgent;
  if (draft.stickyContent !== task.stickyContent) patch.stickyContent = draft.stickyContent;
  if (knownStatus.value && draft.completed !== (task.status === "COMPLETED")) patch.completed = draft.completed;
  return patch;
}

async function submit() {
  const task = props.task;
  if (!task) return;
  const patch = buildPatch(task);
  if (Object.keys(patch).length === 1) {
    emit("close");
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    const saved = await dataApi.updateTask(props.userId, task.id, patch);
    toast.success("已保存，修改会实时同步到该账号的桌面端");
    emit("saved", saved);
  } catch (e) {
    error.value =
      e instanceof ApiError && e.status === 409 ? "该待办刚被用户在桌面端修改过，请关闭后刷新列表再编辑。" : errorMessage(e);
  } finally {
    saving.value = false;
  }
}
</script>

<style scoped>
.inline-checks {
  flex-direction: row;
  gap: 20px;
}

.sticky-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.segmented {
  display: inline-flex;
  padding: 2px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-xs);
  background: var(--bg-muted);
}

.seg {
  padding: 2px 10px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: var(--font-meta);
  cursor: pointer;
}

.seg.is-active {
  background: var(--bg-surface);
  color: var(--text-title);
}

.meta summary {
  color: var(--text-muted);
  cursor: pointer;
  margin-bottom: 10px;
}
</style>
