<template>
  <div class="recurring-preview field-hint" :class="{ 'is-warning': warning }" aria-live="polite">{{ text }}</div>
</template>

<script setup lang="ts">
// 循环提醒弹窗底部的“接下来”：按草稿向后端预估接下来几次，保存前就能确认规则；规则未填完时留空。
import { onBeforeUnmount, ref, watch } from "vue";
import { api } from "../api";
import { errorMessage } from "../format";
import { buildRecurringPayload, formatTriggerPreview, validateRecurringDraft, type RecurringDraft } from "../recurring";

const props = defineProps<{ draft: RecurringDraft }>();

const text = ref("");
const warning = ref(false);
let timer: ReturnType<typeof setTimeout> | null = null;
let seq = 0;

const show = (value: string, isWarning = false) => {
  text.value = value;
  warning.value = isWarning;
};

const refresh = async () => {
  const current = ++seq;
  if (validateRecurringDraft(props.draft)) {
    show("");
    return;
  }
  try {
    const payload = buildRecurringPayload(props.draft);
    const times = await api.previewRecurringRule(payload, 3);
    // 提前提醒（v3.2.22）：显示实际那天，避开非工作日时可能比设置的更早。
    const advance = props.draft.advanceDays > 0 ? await api.previewRecurringAdvance(payload).catch(() => null) : null;
    if (current !== seq) return;
    const advanceText = advance ? `；提前提醒在 ${formatTriggerPreview([advance])}` : "";
    if (times.length) show(`接下来：${formatTriggerPreview(times)}${advanceText}`);
    else show("按现在的设置不会再提醒，请检查结束条件", true);
  } catch (error) {
    if (current === seq) show(errorMessage(error), true);
  }
};

watch(
  () => props.draft,
  () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      void refresh();
    }, 250);
  },
  { deep: true, immediate: true }
);

onBeforeUnmount(() => {
  if (timer) clearTimeout(timer);
  seq += 1;
});
</script>

<style scoped>
/* 预留一行高度，内容出现时按钮不跳动。 */
.recurring-preview {
  flex-shrink: 0;
  min-height: 1.45em;
  margin-top: 12px;
}
</style>
