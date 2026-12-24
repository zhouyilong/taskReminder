<template>
  <Modal :open="ui.quickEdit.open" :title="ui.quickEdit.mode === 'when' ? '改期' : '改相关的人'" size="form" :busy="saving" :error="error" confirm-text="保存" @close="close" @confirm="save">
    <div v-if="target" class="fam-form">
      <p class="fam-quick-title">{{ target.entry.title }}</p>
      <template v-if="ui.quickEdit.mode === 'when'">
        <div class="fam-row">
          <input v-model="date" class="input fam-date" type="date" aria-label="改到哪天" />
          <DateTimeInput v-if="target.entry.startTime" v-model="time" type="time" label="时间" class="fam-time" />
          <span v-if="target.entry.endTime" class="fam-faint">结束时间一起移动</span>
        </div>
        <p v-if="target.entry.rule" class="fam-faint">只改这一次。要改以后每一次，请用“编辑”。</p>
      </template>
      <template v-else>
        <div v-if="target.entry.rule" class="segmented" role="radiogroup" aria-label="修改范围">
          <button type="button" class="segmented-item" role="radio" :class="{ active: !series }" :aria-checked="!series" @click="series = false">只改这一次</button>
          <button type="button" class="segmented-item" role="radio" :class="{ active: series }" :aria-checked="series" @click="series = true">全部</button>
        </div>
        <PeoplePicker :key="seed" v-model="people" :kind="target.entry.kind" :dated="Boolean(target.startDate) && target.entry.reminders.length > 0" />
      </template>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 右键的“改期”与“改相关的人”（v3.2.27）。
import { computed, ref, watch } from "vue";
import DateTimeInput from "../../../../components/DateTimeInput.vue";
import Modal from "../../../../components/Modal.vue";
import { daysBetween, moveTimes, occurrenceTimes, timesPatch, type EntryTimes } from "../logic";
import { errorText, today, updateEntry } from "../store";
import type { EntryPatch } from "../types";
import { patchOne, toast, ui } from "../view";
import PeoplePicker from "./PeoplePicker.vue";

const target = computed(() => ui.quickEdit.target);
const date = ref("");
const time = ref("");
const people = ref<string[]>([]);
const series = ref(false);
const seed = ref(0);
const saving = ref(false);
const error = ref("");

watch(
  () => ui.quickEdit.open,
  open => {
    if (!open || !target.value) return;
    date.value = target.value.startDate ?? today.value;
    time.value = target.value.entry.startTime ?? "";
    people.value = [...target.value.entry.people];
    series.value = false;
    error.value = "";
    seed.value += 1;
  }
);

const close = () => {
  if (!saving.value) ui.quickEdit.open = false;
};

const whenPatch = (): EntryPatch => {
  const item = target.value!;
  const before = occurrenceTimes(item.entry, item.startDate, item.endDate);
  if (!before.startDate) return { startDate: date.value };
  let after: EntryTimes = moveTimes(before, daysBetween(before.startDate, date.value));
  if (time.value && before.startTime && time.value !== before.startTime) {
    // 先按整点移动保持时长，再补上分钟。
    const minute = Number(time.value.slice(3, 5)) - Number(before.startTime.slice(3, 5));
    after = moveTimes(after, 0, Number(time.value.slice(0, 2)));
    if (minute) after = shiftMinutes(after, minute);
  }
  return timesPatch(before, after);
};

const shiftMinutes = (times: EntryTimes, minutes: number): EntryTimes => {
  const at = (day: string | null, clock: string | null) => {
    if (!day || !clock) return null;
    const value = new Date(`${day}T${clock}:00`);
    value.setMinutes(value.getMinutes() + minutes);
    const pad = (n: number) => String(n).padStart(2, "0");
    return {
      day: `${value.getFullYear()}-${pad(value.getMonth() + 1)}-${pad(value.getDate())}`,
      clock: `${pad(value.getHours())}:${pad(value.getMinutes())}`
    };
  };
  const start = at(times.startDate, times.startTime)!;
  const end = at(times.endDate ?? times.startDate, times.endTime);
  return {
    startDate: start.day,
    startTime: start.clock,
    endDate: end && end.day !== start.day ? end.day : null,
    endTime: end?.clock ?? null
  };
};

const save = async () => {
  const item = target.value;
  if (!item || saving.value) return;
  if (ui.quickEdit.mode === "when" && !date.value) {
    error.value = "请选择日期";
    return;
  }
  const patch = ui.quickEdit.mode === "when" ? whenPatch() : { people: people.value };
  if (!Object.keys(patch).length) return close();
  saving.value = true;
  error.value = "";
  try {
    if (ui.quickEdit.mode === "people" && series.value) await updateEntry(item.entry.id, patch);
    else await patchOne(item, patch);
    ui.quickEdit.open = false;
    toast("已保存");
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
