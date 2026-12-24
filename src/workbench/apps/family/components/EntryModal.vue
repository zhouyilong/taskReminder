<template>
  <Modal
    :open="ui.editor.open"
    :title="title"
    size="form"
    :busy="saving"
    :error="error"
    :confirm-text="ui.editor.entry ? '保存' : '添加'"
    :show-delete="Boolean(ui.editor.entry) && !readonly"
    @close="close"
    @confirm="save"
    @delete="removeCurrent"
  >
    <fieldset class="fam-form" :disabled="readonly">
      <div v-if="ui.editor.entry?.rule" class="fam-scope">
        <div class="segmented" role="radiogroup" aria-label="修改范围">
          <button type="button" class="segmented-item" role="radio" :class="{ active: !ui.editor.series }" :aria-checked="!ui.editor.series" @click="setSeries(false)">
            只改这一次
          </button>
          <button type="button" class="segmented-item" role="radio" :class="{ active: ui.editor.series }" :aria-checked="ui.editor.series" @click="setSeries(true)">
            全部
          </button>
        </div>
        <span class="fam-faint">{{ ui.editor.series ? "改动对每一次都有效" : "这一次会变成单独的一条" }}</span>
      </div>

      <div class="form-grid">
        <span class="form-grid-label">类型</span>
        <div class="form-grid-control">
          <div class="segmented" role="radiogroup" aria-label="类型">
            <button
              v-for="option in KINDS"
              :key="option.value"
              type="button"
              class="segmented-item"
              role="radio"
              :class="{ active: draft.kind === option.value }"
              :aria-checked="draft.kind === option.value"
              @click="setKind(option.value)"
            >
              {{ option.label }}
            </button>
          </div>
          <span class="fam-faint">{{ draft.kind === "todo" ? "要有人勾掉才算完成" : "到时间就过去了" }}</span>
        </div>

        <label class="form-grid-label" for="fam-title">标题</label>
        <div class="form-grid-control">
          <input id="fam-title" ref="titleInput" v-model="draft.title" class="input fam-grow" :maxlength="MAX_TITLE" @keydown.enter.prevent="save" />
        </div>

        <span class="form-grid-label">{{ draft.kind === "event" ? "开始" : "日期" }}</span>
        <div class="form-grid-control">
          <input :value="draft.startDate" class="input fam-date" type="date" :aria-label="draft.kind === 'event' ? '开始日期' : '日期'" @input="setStartDate(($event.target as HTMLInputElement).value)" />
          <DateTimeInput v-if="draft.startDate && !draft.allDay" :model-value="draft.startTime" type="time" label="开始时间" class="fam-time" :disabled="readonly" @update:model-value="setStartTime" />
          <label v-if="draft.startDate" class="form-grid-check">
            <input type="checkbox" :checked="draft.allDay" @change="setAllDay(($event.target as HTMLInputElement).checked)" />{{ draft.kind === "event" ? "全天" : "不限时间" }}
          </label>
          <button v-if="draft.kind === 'todo' && draft.startDate" type="button" class="button ghost fam-sm" @click="setStartDate('')">清除日期</button>
        </div>

        <template v-if="draft.kind === 'event'">
          <span class="form-grid-label">结束</span>
          <div class="form-grid-control">
            <input v-model="endDate" class="input fam-date" type="date" :min="draft.startDate" aria-label="结束日期" />
            <DateTimeInput v-if="!draft.allDay" v-model="draft.endTime" type="time" label="结束时间" class="fam-time" :disabled="readonly" />
          </div>
        </template>

        <template v-if="draft.startDate && ui.editor.series">
          <label class="form-grid-label" for="fam-freq">重复</label>
          <div class="form-grid-control">
            <select id="fam-freq" v-model="draft.freq" class="input fam-select" @change="onFreq">
              <option v-for="option in FREQ_OPTIONS" :key="option.value" :value="option.value">{{ option.label }}</option>
            </select>
            <template v-if="draft.freq === 'weekly' || draft.freq === 'monthly'">
              <span class="fam-faint">每</span>
              <input v-model.number="draft.interval" class="input fam-num" type="number" min="1" max="12" aria-label="间隔" />
              <span class="fam-faint">{{ draft.freq === "weekly" ? "周" : "个月" }}</span>
            </template>
            <template v-if="draft.freq">
              <span class="fam-faint">到</span>
              <input v-model="draft.until" class="input fam-date" type="date" :min="draft.startDate" aria-label="重复的最后一天" />
              <span v-if="!draft.until" class="fam-faint">不填一直重复</span>
            </template>
            <div v-if="draft.freq === 'weekly'" class="fam-weekdays" role="group" aria-label="周几">
              <button
                v-for="(name, index) in WEEKDAY_NAMES"
                :key="name"
                type="button"
                class="fam-weekday"
                :class="{ 'is-on': draft.weekdays.includes(index + 1) }"
                :aria-pressed="draft.weekdays.includes(index + 1)"
                @click="toggleWeekday(index + 1)"
              >
                {{ name }}
              </button>
            </div>
            <p v-if="draft.freq" class="fam-faint fam-picker-hint">{{ repeatHint }}</p>
          </div>
        </template>

        <span class="form-grid-label">{{ draft.kind === "event" ? "参加的人" : "谁来做" }}</span>
        <div class="form-grid-control">
          <PeoplePicker :key="editorKey" v-model="draft.people" :kind="draft.kind" :dated="Boolean(draft.startDate) && draft.reminders.length > 0" :disabled="readonly" />
        </div>

        <template v-if="draft.startDate">
          <span class="form-grid-label">提醒</span>
          <div class="form-grid-control"><ReminderEditor v-model="draft.reminders" :all-day="draft.allDay" :disabled="readonly" /></div>
        </template>

        <template v-if="draft.kind === 'event'">
          <label class="form-grid-label" for="fam-location">地点</label>
          <div class="form-grid-control"><input id="fam-location" v-model="draft.location" class="input fam-grow" :maxlength="MAX_LOCATION" /></div>
        </template>

        <span class="form-grid-label">备注</span>
        <div class="form-grid-control">
          <button v-if="!noteOpen" type="button" class="button secondary fam-sm" :disabled="readonly" @click="noteOpen = true">添加备注</button>
          <div v-else class="fam-note">
            <MarkdownNoteEditor ref="noteEditor" v-model="draft.note" :readonly="readonly" :theme="isLightTheme ? 'light' : 'dark'" placeholder="支持 Markdown，可以写清单" />
          </div>
          <div v-if="conflict" class="fam-conflict" role="alert">
            <span><strong>{{ conflictName }}</strong> 刚改过备注，你的改动还没有保存。</span>
            <div class="fam-row">
              <button type="button" class="button secondary fam-sm" @click="useMine">用我的</button>
              <button type="button" class="button secondary fam-sm" @click="useTheirs">用对方的（先复制我的文字）</button>
            </div>
          </div>
        </div>
      </div>
      <p v-if="ui.editor.entry" class="fam-faint fam-meta">{{ metaText }}</p>
    </fieldset>
  </Modal>
</template>

<script setup lang="ts">
// 新增与编辑（v3.2.27）。重复的内容在顶部选“只改这一次 / 全部”，切换时保留已经改过的内容。
import { computed, defineAsyncComponent, nextTick, ref, watch } from "vue";
import DateTimeInput from "../../../../components/DateTimeInput.vue";
import Modal from "../../../../components/Modal.vue";
import type MarkdownNoteEditorType from "../../../../components/MarkdownNoteEditor.vue";
import { lunarPartsOf, lunarDayName, lunarMonthName } from "../../../../lunar";
import { copyText, isLightTheme } from "../../../sdk";
import {
  addDays,
  daysBetween,
  defaultReminders,
  draftError,
  draftOf,
  emptyDraft,
  fieldsOf,
  FREQ_OPTIONS,
  MAX_LOCATION,
  MAX_TITLE,
  momentText,
  ONCE,
  patchBetween,
  personLabel,
  ruleText,
  switchDraft,
  toDate,
  WEEKDAY_NAMES,
  weekdayOf,
  type EntryDraft
} from "../logic";
import { createEntry, errorText, newId, nowTime, personOf, readonly, splitEntry, today, updateEntry } from "../store";
import type { EntryKind, FamilyEntry } from "../types";
import { askRemove, conflictEntry, latest, toast, ui } from "../view";
import PeoplePicker from "./PeoplePicker.vue";
import ReminderEditor from "./ReminderEditor.vue";

const MarkdownNoteEditor = defineAsyncComponent(() => import("../../../../components/MarkdownNoteEditor.vue"));
const KINDS: Array<{ value: EntryKind; label: string }> = [
  { value: "event", label: "日程" },
  { value: "todo", label: "待办" }
];

const draft = ref<EntryDraft>(emptyDraft("event", ""));
/** 打开时的内容：保存时只提交与它不同的字段。 */
let base = draft.value;
let noteRev = 0;
/** 新内容的 ID 在打开时生成：失败后重试不会重复添加。 */
let freshId = "";
const editorKey = ref(0);
const saving = ref(false);
const error = ref("");
const noteOpen = ref(false);
const conflict = ref<FamilyEntry | null>(null);
const titleInput = ref<HTMLInputElement | null>(null);
const noteEditor = ref<InstanceType<typeof MarkdownNoteEditorType> | null>(null);

const title = computed(() => {
  if (!ui.editor.entry) return "添加到家庭日历";
  return readonly.value ? "查看（离线，不能修改）" : draft.value.kind === "event" ? "编辑日程" : "编辑待办";
});

const singleOf = (entry: FamilyEntry) => {
  const occurrence = ui.editor.occurrence;
  if (!entry.rule || occurrence === ONCE) return null;
  const span = entry.startDate && entry.endDate ? daysBetween(entry.startDate, entry.endDate) : 0;
  return { startDate: occurrence, endDate: addDays(occurrence, span) };
};
const load = (entry: FamilyEntry, series: boolean) => draftOf(entry, series ? null : singleOf(entry));

const clone = (value: EntryDraft): EntryDraft => JSON.parse(JSON.stringify(value)) as EntryDraft;

watch(
  () => ui.editor.open,
  async open => {
    if (!open) return;
    const { entry } = ui.editor;
    base = entry ? load(entry, ui.editor.series) : (ui.editor.draft ?? emptyDraft("event", today.value));
    draft.value = clone(base);
    noteRev = entry?.noteRev ?? 0;
    noteOpen.value = Boolean(base.note);
    freshId = newId();
    error.value = "";
    conflict.value = null;
    editorKey.value += 1;
    if (!entry) {
      await nextTick();
      titleInput.value?.focus();
    }
  },
  { immediate: true }
);

const setSeries = (series: boolean) => {
  const { entry } = ui.editor;
  if (!entry || series === ui.editor.series) return;
  noteEditor.value?.flush();
  const next = load(entry, series);
  draft.value = clone(switchDraft(base, draft.value, next));
  base = next;
  ui.editor.series = series;
};

// ---------- 字段联动 ----------

const resetReminders = () => {
  draft.value.reminders = defaultReminders(draft.value.kind, Boolean(draft.value.startDate), draft.value.allDay);
};

const setKind = (kind: EntryKind) => {
  const value = draft.value;
  if (value.kind === kind) return;
  // 提醒没有改过时，换成新类型的默认提醒。
  const untouched = String(value.reminders) === String(defaultReminders(value.kind, Boolean(value.startDate), value.allDay));
  value.kind = kind;
  if (kind === "event" && !value.startDate) value.startDate = today.value;
  if (untouched) resetReminders();
};

const setStartDate = (next: string) => {
  const value = draft.value;
  const before = value.startDate;
  value.startDate = next;
  if (before && next && value.endDate) value.endDate = addDays(value.endDate, daysBetween(before, next));
  // 每周重复只选了原来那天时，跟着新日期走。
  if (next && value.freq === "weekly" && before && String(value.weekdays) === String([weekdayOf(before)])) value.weekdays = [weekdayOf(next)];
  if (Boolean(before) !== Boolean(next)) {
    if (!next) Object.assign(value, { allDay: true, startTime: "", freq: "", until: "" });
    resetReminders();
  }
};

const minutesOf = (time: string) => Number(time.slice(0, 2)) * 60 + Number(time.slice(3, 5));
const timeOf = (minutes: number) => `${String(Math.floor(minutes / 60)).padStart(2, "0")}:${String(minutes % 60).padStart(2, "0")}`;

const setStartTime = (next: string) => {
  const value = draft.value;
  // 同一天内的日程：结束时间跟着移动，保持时长。
  const sameDay = !value.endDate || value.endDate === value.startDate;
  if (value.startTime && value.endTime && next && sameDay) {
    const end = minutesOf(next) + minutesOf(value.endTime) - minutesOf(value.startTime);
    value.endTime = end < 24 * 60 ? timeOf(end) : "23:59";
  }
  value.startTime = next;
};

const setAllDay = (allDay: boolean) => {
  const value = draft.value;
  value.allDay = allDay;
  if (!allDay && !value.startTime) {
    const hour = Math.min(22, Number(nowTime.value.slice(0, 2)) + 1);
    value.startTime = timeOf(hour * 60);
    if (value.kind === "event") value.endTime = timeOf((hour + 1) * 60);
  }
  resetReminders();
};

const endDate = computed({
  get: () => draft.value.endDate || draft.value.startDate,
  set: value => (draft.value.endDate = value === draft.value.startDate ? "" : value)
});

const onFreq = () => {
  const value = draft.value;
  value.interval = 1;
  value.weekdays = value.freq === "weekly" && value.startDate ? [weekdayOf(value.startDate)] : [];
  if (!value.freq) value.until = "";
};
const toggleWeekday = (day: number) => {
  const days = draft.value.weekdays;
  const next = days.includes(day) ? days.filter(item => item !== day) : [...days, day];
  if (next.length) draft.value.weekdays = next.sort((a, b) => a - b);
};

const repeatHint = computed(() => {
  const { rule, startDate } = fieldsOf(draft.value);
  const lunar = startDate && rule?.freq === "lunarYearly" ? lunarPartsOf(toDate(startDate)) : null;
  return ruleText(rule, startDate, lunar ? `${lunarMonthName(lunar.month, lunar.leap)}${lunarDayName(lunar.day)}` : "");
});

const metaText = computed(() => {
  const entry = ui.editor.entry;
  if (!entry) return "";
  const by = (id: string | null) => {
    const person = personOf(id);
    return person ? personLabel(person) : "已删除的账号";
  };
  const created = `${by(entry.createdBy)} ${momentText(entry.createdAt, today.value)} 添加`;
  return entry.updatedAt === entry.createdAt ? created : `${created} · ${by(entry.updatedBy)} ${momentText(entry.updatedAt, today.value)} 修改`;
});

// ---------- 保存 ----------

const close = () => {
  if (!saving.value) ui.editor.open = false;
};

const save = async () => {
  if (readonly.value) return close();
  if (saving.value || conflict.value) return;
  noteEditor.value?.flush();
  error.value = draftError(draft.value);
  if (error.value) return;
  const { entry, series, occurrence } = ui.editor;
  const fields = fieldsOf(draft.value);
  const patch = entry ? patchBetween(fieldsOf(base), fields) : null;
  if (patch && !Object.keys(patch).length) return close();
  if (patch && "note" in patch) patch.noteRev = noteRev;
  saving.value = true;
  try {
    if (!entry) await createEntry(freshId, fields);
    else if (!series && entry.rule) await splitEntry(entry.id, occurrence, freshId, patch!);
    else await updateEntry(entry.id, patch!);
    ui.editor.open = false;
    toast(entry ? "已保存" : "已添加");
  } catch (err) {
    conflict.value = conflictEntry(err);
    if (conflict.value) noteOpen.value = true;
    else error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};

const conflictName = computed(() => personOf(conflict.value?.updatedBy)?.name ?? "家人");
const useMine = () => {
  noteRev = conflict.value!.noteRev;
  conflict.value = null;
  void save();
};
const useTheirs = async () => {
  const theirs = conflict.value!;
  await copyText(draft.value.note);
  noteRev = theirs.noteRev;
  base = { ...base, note: theirs.note };
  draft.value.note = theirs.note;
  conflict.value = null;
  toast("已换成对方的备注，你的文字在剪贴板里");
};

const removeCurrent = () => {
  const { entry, occurrence } = ui.editor;
  if (!entry) return;
  const single = singleOf(entry);
  ui.editor.open = false;
  askRemove({
    entry: latest(entry),
    occurrence,
    startDate: single?.startDate ?? entry.startDate,
    endDate: single?.endDate ?? entry.endDate
  });
};
</script>
