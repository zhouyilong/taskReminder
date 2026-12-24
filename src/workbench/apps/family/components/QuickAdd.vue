<template>
  <form class="fam-quick" @submit.prevent="submit">
    <div class="fam-quick-line">
      <button type="button" class="fam-kind" :title="`归为${kindText}，点击切换`" :disabled="readonly" @click="kind = effectiveKind === 'todo' ? 'event' : 'todo'">{{ kindText }}</button>
      <input ref="input" v-model="text" class="input" :placeholder="placeholder" :aria-label="`快速添加${date ? `到 ${dayTitle(date)}` : ''}`" :disabled="readonly || saving" @keydown.esc="onEscape" />
      <button type="submit" class="button fam-icon-btn" aria-label="添加" title="添加" :disabled="readonly || saving || !parsed?.title"><Ico :d="ICONS.plus" :size="15" /></button>
    </div>
    <div v-if="parsed" class="fam-quick-hint">
      <span v-if="whenHint" class="chip is-task">{{ whenHint }}</span>
      <span v-if="repeatHint" class="chip is-recurring">{{ repeatHint }}</span>
      <button v-for="person in matched" :key="person.id" type="button" class="chip fam-quick-person" :title="`不关联${person.name}`" @click="dropped.push(person.id)">
        <span aria-hidden="true" class="fam-avatar is-mini" :class="`tone-${person.color}`">{{ person.name.slice(0, 1) }}</span>{{ person.name }}<Ico :d="ICONS.close" :size="10" />
      </button>
      <span v-if="parsed.warning" class="fam-warning">{{ parsed.warning }}</span>
      <button type="button" class="fam-link" @click="more">更多选项…</button>
    </div>
  </form>
</template>

<script setup lang="ts">
// 快速添加（v3.2.27）：识别出的时间、重复与家人显示在输入框下方，可以取消。
import { computed, ref, watch } from "vue";
import { lunarPartsOf, lunarDayName, lunarMonthName } from "../../../../lunar";
import { ICONS } from "../icons";
import { dayTitle, emptyDraft, ruleText, toDate, whenText, type EntryDraft } from "../logic";
import { parseFamilyInput } from "../quick";
import { board, createEntry, errorText, newId, now, personOf, readonly, today } from "../store";
import type { EntryKind } from "../types";
import { openNew, toast } from "../view";
import Ico from "./Ico.vue";

const props = defineProps<{ date?: string }>();
const text = ref("");
const kind = ref<EntryKind | null>(null);
const dropped = ref<string[]>([]);
const saving = ref(false);
const input = ref<HTMLInputElement | null>(null);
/** 失败后重试用同一个 ID，不会重复添加。 */
let id = newId();

const placeholder = computed(() => (props.date ? "下午3点 带小明看牙" : "倒垃圾、明天交电费…"));

const parsed = computed(() =>
  text.value.trim()
    ? parseFamilyInput(text.value, { people: board.value?.people ?? [], now: now.value, defaultDate: props.date, kind: kind.value })
    : null
);
const effectiveKind = computed<EntryKind>(() => parsed.value?.kind ?? kind.value ?? "todo");
const kindText = computed(() => (effectiveKind.value === "event" ? "日程" : "待办"));
const people = computed(() => (parsed.value?.people ?? []).filter(item => !dropped.value.includes(item)));
const matched = computed(() => people.value.flatMap(item => personOf(item) ?? []));
const whenHint = computed(() => (parsed.value ? whenText(parsed.value, parsed.value.startDate, parsed.value.endDate, today.value) : ""));
const repeatHint = computed(() => {
  const value = parsed.value;
  if (!value?.rule) return "";
  const lunar = value.startDate && value.rule.freq === "lunarYearly" ? lunarPartsOf(toDate(value.startDate)) : null;
  return ruleText(value.rule, value.startDate, lunar ? `${lunarMonthName(lunar.month, lunar.leap)}${lunarDayName(lunar.day)}` : "");
});

watch(text, value => {
  if (!value.trim()) {
    kind.value = null;
    dropped.value = [];
  }
});
const reset = () => {
  text.value = "";
  id = newId();
};
const onEscape = (event: KeyboardEvent) => {
  if (!text.value) return;
  event.stopPropagation();
  reset();
};

const fields = () => {
  const { warning: _, ...rest } = parsed.value!;
  return { ...rest, people: people.value, location: "", note: "" };
};

const submit = async () => {
  if (!parsed.value?.title || saving.value) return;
  saving.value = true;
  try {
    await createEntry(id, fields());
    const added = [`已添加${kindText.value}“${parsed.value?.title ?? ""}”`, whenHint.value].filter(Boolean).join(" · ");
    reset();
    toast(added);
  } catch (error) {
    toast(errorText(error), "error");
  } finally {
    saving.value = false;
  }
  setTimeout(() => input.value?.focus());
};

/** 把识别结果带到编辑框里继续填写。 */
const more = () => {
  const value = fields();
  const draft: EntryDraft = {
    ...emptyDraft(value.kind, value.startDate ?? ""),
    title: value.title,
    allDay: !value.startTime,
    startTime: value.startTime ?? "",
    endDate: value.endDate ?? "",
    endTime: value.endTime ?? "",
    freq: value.rule?.freq ?? "",
    interval: value.rule?.interval ?? 1,
    weekdays: value.rule?.weekdays ?? [],
    until: value.rule?.until ?? "",
    people: value.people,
    reminders: value.reminders
  };
  reset();
  openNew(draft.kind, "", draft);
};
</script>
