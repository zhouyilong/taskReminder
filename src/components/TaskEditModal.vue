<template>
  <Modal
    :open="taskEditor.open"
    :title="taskEditor.draft ? '新建待办' : '编辑任务'"
    :showDelete="!taskEditor.draft"
    @close="close"
    @confirm="save"
    @delete="remove"
  >
    <div class="form-row">
      <input class="input" v-model="description" placeholder="任务标题" style="flex: 1" />
    </div>
    <div class="form-row form-row-markdown">
      <MarkdownNoteEditor
        ref="noteEditor"
        v-model="stickyContent"
        class="task-markdown-editor task-markdown-editor-modal"
        :theme="isLightTheme ? 'light' : 'dark'"
        placeholder="输入任务描述，支持 Markdown 所见即所得"
      />
    </div>
    <div class="form-row compact">
      <span class="form-row-label">截止时间</span>
      <DateTimeInput
        type="datetime-local"
        v-model="due"
        label="截止时间"
      />
      <select class="select" v-model="lead" :disabled="!due" title="提醒时间 = 截止时间 - 提前量">
        <option v-for="option in leadOptions" :key="option.value" :value="option.value">{{ option.label }}</option>
        <option v-if="lead === 'custom'" value="custom">自定义提醒时间</option>
      </select>
      <button v-if="due" class="button secondary" @click="clearDue">清除截止</button>
    </div>
    <div v-if="showExtraLeads" class="form-row compact">
      <span class="form-row-label">再提醒</span>
      <div class="lead-chips" role="group" aria-label="再提醒">
        <button
          v-for="option in extraLeadChoices"
          :key="option.value"
          type="button"
          class="lead-chip"
          :class="{ 'is-active': extraLeads.includes(option.value) }"
          :aria-pressed="extraLeads.includes(option.value)"
          :disabled="!extraLeads.includes(option.value) && extraLeads.length >= MAX_REMINDER_POINTS - 1"
          @click="toggleExtraLead(option.value)"
        >
          {{ option.label }}
        </button>
      </div>
    </div>
    <div class="form-row compact">
      <span class="form-row-label">提醒时间</span>
      <DateTimeInput
        type="datetime-local"
        v-model="reminder"
        label="提醒时间"
        :disabled="isMulti"
        @input="syncLeadFromReminder"
      />
      <button class="button secondary" @click="clearReminder">清除提醒</button>
      <span v-if="isMulti" class="field-hint">共 {{ offsets.length }} 次提醒，这里显示下一次</span>
    </div>
    <div class="form-row compact">
      <span class="form-row-label">优先级</span>
      <PriorityPicker v-model="priority" />
    </div>
    <div class="form-row compact">
      <span class="form-row-label">标签</span>
      <TagInput v-model="tags" :suggestions="tagSuggestions" />
    </div>
    <div class="form-row compact">
      <span class="form-row-label">项目</span>
      <input
        class="input"
        v-model="project"
        list="task-project-suggestions"
        :maxlength="MAX_PROJECT_CHARS"
        placeholder="未分组"
        style="width: 220px"
      />
      <datalist id="task-project-suggestions">
        <option v-for="item in projectSuggestions" :key="item.project" :value="item.project" />
      </datalist>
    </div>
    <p v-if="draftError" class="form-error" role="alert">{{ draftError }}</p>
  </Modal>
</template>

<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Modal from "./Modal.vue";
import MarkdownNoteEditor from "./MarkdownNoteEditor.vue";
import PriorityPicker from "./PriorityPicker.vue";
import TagInput from "./TagInput.vue";
import { MAX_PROJECT_CHARS, collectProjects, collectTags, normalizeProject, priorityOf } from "../tasks";
import {
  LEAD_OPTIONS,
  MAX_REMINDER_POINTS,
  MULTI_LEAD_OPTIONS,
  NO_REMINDER,
  formatLead,
  leadOf,
  nextReminderPoint,
  normalizeOffsets,
  reminderForDue,
  type LeadChoice
} from "../due";
import { SYNC_FEATURE_TASK_REMINDER_OFFSETS } from "../cloudMode";
import { useCloud } from "../composables/useCloud";
import { api } from "../api";
import { errorMessage, fromDatetimeLocal, toDatetimeLocal } from "../format";
import DateTimeInput from "./DateTimeInput.vue";
import { useAppData } from "../composables/useAppData";
import { useDialogs } from "../composables/useDialogs";
import { useItemActions } from "../composables/useItemActions";
import { useUiPrefs } from "../composables/useUiPrefs";

const { taskEditor } = useDialogs();
const { tasks, completedTasks, refreshAll } = useAppData();
const { confirmDeleteTask } = useItemActions();
const { isLightTheme } = useUiPrefs();

const description = ref("");
const stickyContent = ref("");
const reminder = ref("");
// 截止时间与提前提醒（v2.1）：选择提前量时按截止时间算出提醒时间；手动改提醒时间时反推提前量。
const due = ref("");
const lead = ref<LeadChoice>(NO_REMINDER);
// 多次提醒（v3.2.0）：除下拉选的提前量外再提醒的提前量。只有一个提醒点时仍是普通的单次提醒。
const extraLeads = ref<number[]>([]);
const { canUseSyncFeature } = useCloud();
const multiAvailable = computed(() => canUseSyncFeature(SYNC_FEATURE_TASK_REMINDER_OFFSETS));
const showExtraLeads = computed(
  () => Boolean(due.value) && typeof lead.value === "number" && lead.value >= 0 && multiAvailable.value
);
const offsets = computed(() =>
  showExtraLeads.value ? normalizeOffsets([lead.value as number, ...extraLeads.value]) : []
);
const isMulti = computed(() => offsets.value.length >= 2);
// 下拉框与“再提醒”的选项：标准提前量加上已有的自定义提前量（例如自然语言识别出的 2 小时）。
const withCustom = (values: number[]) =>
  [...new Set([...MULTI_LEAD_OPTIONS.map(option => option.value), ...values])]
    .sort((a, b) => a - b)
    .map(value => ({ value, label: formatLead(value) }));
const leadOptions = computed(() => {
  const custom = typeof lead.value === "number" && lead.value >= 0 ? [lead.value] : [];
  return [...withCustom(custom), LEAD_OPTIONS[LEAD_OPTIONS.length - 1]];
});
const extraLeadChoices = computed(() => withCustom(extraLeads.value).filter(option => option.value !== lead.value));
const toggleExtraLead = (value: number) => {
  extraLeads.value = extraLeads.value.includes(value)
    ? extraLeads.value.filter(item => item !== value)
    : [...extraLeads.value, value];
};
// 打开弹窗时载入已有的值，不触发“按提前量重算提醒时间”。
let loading = false;
const priority = ref(0);
const tags = ref<string[]>([]);
const tagSuggestions = computed(() => collectTags([...tasks.value, ...completedTasks.value]).map(item => item.tag));
// 项目（v2.2）：建议来自已有待办的项目。
const project = ref("");
const projectSuggestions = computed(() => collectProjects([...tasks.value, ...completedTasks.value]));

// 新建（由草稿打开）时的校验与保存错误。
const draftError = ref("");
const creating = ref(false);

watch(
  () => taskEditor.open,
  open => {
    // 草稿按“还没有任何设置的待办”载入。
    const task = taskEditor.task ?? taskEditor.draft;
    if (!open || !task) {
      return;
    }
    draftError.value = "";
    description.value = task.description;
    stickyContent.value = task.stickyContent || "";
    loading = true;
    void nextTick(() => {
      loading = false;
    });
    const saved = taskEditor.task;
    reminder.value = toDatetimeLocal(saved?.reminderTime ?? null);
    due.value = toDatetimeLocal(saved?.dueAt ?? null);
    // 多次提醒：下拉选离截止时间最近的提醒点，其余放到“再提醒”。
    const savedOffsets = due.value ? normalizeOffsets(saved?.reminderOffsets ?? []) : [];
    if (savedOffsets.length >= 2) {
      lead.value = savedOffsets[savedOffsets.length - 1];
      extraLeads.value = savedOffsets.slice(0, -1);
    } else {
      lead.value = due.value ? leadOf(due.value, reminder.value) : reminder.value ? "custom" : NO_REMINDER;
      extraLeads.value = [];
    }
    priority.value = saved ? priorityOf(saved) : 0;
    tags.value = [...(saved?.tags ?? [])];
    project.value = saved?.project ?? "";
  },
  { immediate: true }
);

const close = () => {
  taskEditor.open = false;
};

watch([due, lead], ([dueValue, leadValue], [previousDue]) => {
  if (loading || !dueValue || leadValue === "custom") {
    return;
  }
  // 第一次设置截止时间且原本没有提醒时，默认准时提醒。
  if (!previousDue && leadValue === NO_REMINDER && !reminder.value) {
    lead.value = 0;
    return;
  }
  reminder.value = reminderForDue(dueValue, leadValue);
});

// 多次提醒时提醒时间由提醒点决定（与后端一致），只读显示下一次。
watch([due, offsets], ([dueValue, values]) => {
  if (loading || values.length < 2) return;
  reminder.value = nextReminderPoint(dueValue, values);
});

const syncLeadFromReminder = () => {
  lead.value = due.value ? leadOf(due.value, reminder.value) : "custom";
};

const clearReminder = () => {
  reminder.value = "";
  lead.value = NO_REMINDER;
  extraLeads.value = [];
};

const clearDue = () => {
  due.value = "";
  lead.value = reminder.value ? "custom" : NO_REMINDER;
  extraLeads.value = [];
};

const noteEditor = ref<InstanceType<typeof MarkdownNoteEditor> | null>(null);

const createFromDraft = async () => {
  if (creating.value) return;
  const title = description.value.trim();
  if (!title) {
    draftError.value = "请输入待办标题";
    return;
  }
  const reminderTime = fromDatetimeLocal(reminder.value);
  if (reminderTime && new Date(reminderTime).getTime() <= Date.now()) {
    draftError.value = "提醒时间需晚于当前时间";
    return;
  }
  creating.value = true;
  try {
    await api.createTask({
      description: title,
      stickyContent: stickyContent.value.trim() ? stickyContent.value : null,
      reminderTime,
      dueAt: fromDatetimeLocal(due.value),
      tags: tags.value,
      priority: priority.value,
      project: normalizeProject(project.value),
      reminderOffsets: isMulti.value ? offsets.value : []
    });
    close();
    await refreshAll();
  } catch (error) {
    draftError.value = errorMessage(error);
  } finally {
    creating.value = false;
  }
};

const save = async () => {
  // 编辑器内容变更有 200ms 防抖：保存前先取当前内容，避免丢掉最后的输入。
  noteEditor.value?.flush();
  if (taskEditor.draft) {
    await createFromDraft();
    return;
  }
  const task = taskEditor.task;
  if (!task) {
    close();
    return;
  }
  await api.updateTask({
    id: task.id,
    description: description.value,
    stickyContent: stickyContent.value.trim() ? stickyContent.value : null,
    reminderTime: fromDatetimeLocal(reminder.value),
    dueAt: fromDatetimeLocal(due.value),
    tags: tags.value,
    priority: priority.value,
    project: normalizeProject(project.value),
    reminderOffsets: isMulti.value ? offsets.value : null
  });
  close();
  await refreshAll();
};

const remove = () => {
  const task = taskEditor.task;
  if (!task) {
    close();
    return;
  }
  confirmDeleteTask(task, close);
};
</script>

<style scoped>
.lead-chips {
  display: inline-flex;
  flex-wrap: wrap;
  gap: 4px;
}

.lead-chip {
  height: 30px;
  padding: 0 10px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-strong);
  background: var(--bg-input);
  color: var(--text-muted);
  font: inherit;
  font-size: var(--font-meta);
  font-weight: 600;
  cursor: pointer;
  transition: background 0.15s ease, border-color 0.15s ease, color 0.15s ease;
}

.lead-chip:hover:not(:disabled) {
  border-color: var(--primary-border);
  background: var(--bg-hover);
  color: var(--text-title);
}

.lead-chip.is-active {
  border-color: transparent;
  background: var(--primary-soft);
  color: var(--primary-text);
}

.lead-chip:disabled {
  cursor: not-allowed;
  opacity: 0.5;
}
</style>
