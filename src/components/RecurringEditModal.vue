<template>
  <Modal
    :open="recurringEditor.open"
    :title="editing ? '编辑循环提醒' : '新建循环提醒'"
    :show-delete="editing"
    :confirm-text="editing ? '确认' : '添加提醒'"
    :busy="saving"
    :error="error"
    size="form"
    @close="close"
    @confirm="save"
    @delete="remove"
  >
    <div class="form-grid">
      <label class="form-grid-label" for="recurring-description">描述</label>
      <div class="form-grid-control">
        <input
          id="recurring-description"
          ref="descriptionInput"
          class="input"
          v-model="draft.description"
          placeholder="输入提醒描述"
          style="flex: 1"
        />
      </div>
      <label class="form-grid-label" for="recurring-mode">重复</label>
      <div class="form-grid-control">
        <select id="recurring-mode" class="select" v-model="draft.mode" style="width: 200px">
          <option v-for="mode in modeChoices" :key="mode.value" :value="mode.value" :disabled="mode.disabled">
            {{ mode.label }}
          </option>
        </select>
      </div>
      <RecurringFields :draft="draft" :repeat-options-supported="repeatOptionsSupported" />
      <span class="form-grid-label">标签</span>
      <div class="form-grid-control">
        <TagInput v-model="draft.tags" :suggestions="tagSuggestions" />
      </div>
      <button
        ref="moreButton"
        type="button"
        class="recurring-more form-grid-full"
        :aria-expanded="moreOpen"
        @click="toggleMore"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M9 6l6 6-6 6" /></svg>
        更多选项
        <span v-if="!moreOpen" class="recurring-more-summary">{{ moreSummary }}</span>
      </button>
      <RecurringMoreFields
        v-if="moreOpen"
        :draft="draft"
        :repeat-options-supported="repeatOptionsSupported"
        :editing="editing"
      />
    </div>
    <template #footer>
      <RecurringPreview :draft="draft" />
    </template>
  </Modal>
</template>

<script setup lang="ts">
// 新建与编辑循环提醒共用的弹窗：常用项直接显示，低频项收在“更多选项”，底部预览接下来几次。
import { computed, nextTick, reactive, ref, watch } from "vue";
import Modal from "./Modal.vue";
import RecurringFields from "./RecurringFields.vue";
import RecurringMoreFields from "./RecurringMoreFields.vue";
import RecurringPreview from "./RecurringPreview.vue";
import TagInput from "./TagInput.vue";
import { collectTags } from "../tasks";
import { api } from "../api";
import { errorMessage } from "../format";
import {
  buildRecurringPayload,
  createRecurringDraft,
  draftFromRecurringTask,
  recurringModeChoices,
  recurringMoreOptions,
  validateRecurringForSave
} from "../recurring";
import { SYNC_FEATURE_RECURRING_REPEAT_OPTIONS } from "../cloudMode";
import { useAppData } from "../composables/useAppData";
import { useCloud } from "../composables/useCloud";
import { useDialogs } from "../composables/useDialogs";
import { useItemActions } from "../composables/useItemActions";

const { recurringEditor } = useDialogs();
const { tasks, completedTasks, recurringTasks, refreshAll } = useAppData();
const tagSuggestions = computed(() =>
  collectTags([...recurringTasks.value, ...tasks.value, ...completedTasks.value]).map(item => item.tag)
);
const { confirmDeleteRecurring } = useItemActions();

const editing = computed(() => recurringEditor.task !== null);
const draft = reactive(createRecurringDraft());
const descriptionInput = ref<HTMLInputElement | null>(null);
const saving = ref(false);
const error = ref("");

const { canUseSyncFeature } = useCloud();
const repeatOptionsSupported = computed(() => canUseSyncFeature(SYNC_FEATURE_RECURRING_REPEAT_OPTIONS));
const modeChoices = computed(() => recurringModeChoices(repeatOptionsSupported.value));

// 更多选项：默认收起；设置过其中任一项时打开弹窗就展开，收起后在同一行写明设置了什么。
const moreOpen = ref(false);
const moreOptions = computed(() => recurringMoreOptions(draft, repeatOptionsSupported.value));
const activeMoreOptions = computed(() => moreOptions.value.filter(item => item.active));
const moreSummary = computed(() =>
  activeMoreOptions.value.length
    ? `已设置：${activeMoreOptions.value.map(item => item.label).join("、")}`
    : moreOptions.value.map(item => item.label).join("、")
);

// 窗口较矮时展开的内容在可视区域之外，把“更多选项”滚到顶部露出来。
const moreButton = ref<HTMLButtonElement | null>(null);
const toggleMore = async () => {
  moreOpen.value = !moreOpen.value;
  if (!moreOpen.value) return;
  await nextTick();
  moreButton.value?.scrollIntoView({ block: "start" });
};

watch(
  () => recurringEditor.open,
  async open => {
    if (!open) return;
    const task = recurringEditor.task;
    Object.assign(draft, task ? draftFromRecurringTask(task) : createRecurringDraft());
    moreOpen.value = activeMoreOptions.value.length > 0;
    error.value = "";
    if (!task) {
      await nextTick();
      descriptionInput.value?.focus();
    }
  }
);

// 改动后收起上一次的错误。
watch(draft, () => {
  error.value = "";
});

const close = () => {
  recurringEditor.open = false;
};

const save = async () => {
  if (saving.value) return;
  if (!draft.description.trim()) {
    error.value = "请填写提醒描述";
    descriptionInput.value?.focus();
    return;
  }
  const invalid = validateRecurringForSave(draft, repeatOptionsSupported.value);
  if (invalid) {
    error.value = invalid;
    // 出错的可能是收起的选项。
    if (activeMoreOptions.value.length) moreOpen.value = true;
    return;
  }
  const payload = buildRecurringPayload(draft);
  const task = recurringEditor.task;
  saving.value = true;
  try {
    if (task) {
      // 以最新数据为基准，避免覆盖打开弹窗后发生的变化（如暂停状态）。
      const target = recurringTasks.value.find(item => item.id === task.id) ?? task;
      await api.updateRecurringTask({ ...target, ...payload });
    } else {
      await api.createRecurringTask(payload);
    }
  } catch (reason) {
    error.value = errorMessage(reason);
    return;
  } finally {
    saving.value = false;
  }
  close();
  await refreshAll();
};

const remove = () => {
  if (recurringEditor.task) confirmDeleteRecurring(recurringEditor.task, close);
};
</script>

<style scoped>
.recurring-more {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
  height: 30px;
  padding: 0;
  border: none;
  background: transparent;
  color: var(--text-base);
  font: inherit;
  font-size: var(--font-meta);
  font-weight: 600;
  cursor: pointer;
}

.recurring-more:hover {
  color: var(--primary-text);
}

.recurring-more svg {
  width: 14px;
  height: 14px;
  flex-shrink: 0;
  fill: none;
  stroke: currentColor;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
  transition: transform 0.16s ease;
}

.recurring-more[aria-expanded="true"] svg {
  transform: rotate(90deg);
}

.recurring-more-summary {
  min-width: 0;
  overflow: hidden;
  color: var(--text-muted);
  font-weight: 400;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
