<template>
  <div class="fam-row-item" :class="{ 'is-done': done }" @dblclick="openEntry(target)" @contextmenu.prevent="openMenu($event, target, done)">
    <input
      v-if="entry.kind === 'todo'"
      type="checkbox"
      class="check-round"
      :checked="done"
      :disabled="readonly || busy"
      :aria-label="`${done ? '取消完成' : '完成'}：${entry.title}`"
      @click.stop
      @change="toggle"
    />
    <span v-else class="fam-event-bar" :class="`tone-${peopleOf(entry)[0]?.color ?? 'slate'}`" aria-hidden="true"></span>
    <button type="button" class="fam-row-body" @click="openEntry(target)">
      <span class="fam-row-title">{{ entry.title }}<Ico v-if="entry.rule" :d="ICONS.repeat" :size="12" /><Ico v-if="entry.note" :d="ICONS.note" :size="12" /></span>
      <span class="fam-row-meta">
        <span v-if="time" :class="{ 'is-overdue': overdue }">{{ time }}</span>
        <span v-if="entry.location" class="fam-place"><Ico :d="ICONS.place" :size="12" />{{ entry.location }}</span>
        <span v-if="done && doneText">{{ doneText }}</span>
        <span v-if="missed">没有完成，已错过</span>
      </span>
    </button>
    <PeopleTags :entry="entry" :names="names" />
  </div>
</template>

<script setup lang="ts">
// 列表里的一行（当天内容、待办共用）：单击标题打开，右键出菜单。
import { computed, ref } from "vue";
import { ICONS } from "../icons";
import { momentText } from "../logic";
import { peopleOf, personOf, readonly, today } from "../store";
import type { FamilyEntry } from "../types";
import { openEntry, openMenu, toggleDone, type Target } from "../view";
import Ico from "./Ico.vue";
import PeopleTags from "./PeopleTags.vue";

const props = defineProps<{
  entry: FamilyEntry;
  occurrence: string;
  startDate: string | null;
  endDate: string | null;
  time: string;
  doneAt?: string | null;
  doneBy?: string | null;
  overdue?: boolean;
  missed?: boolean;
  names?: boolean;
}>();
const target = computed<Target>(() => ({ entry: props.entry, occurrence: props.occurrence, startDate: props.startDate, endDate: props.endDate }));
const done = computed(() => Boolean(props.doneAt));
const doneText = computed(() => `${personOf(props.doneBy)?.name ?? "家人"} ${momentText(props.doneAt ?? null, today.value)} 完成`);
const busy = ref(false);
const toggle = async (event: Event) => {
  const box = event.target as HTMLInputElement;
  busy.value = true;
  await toggleDone(target.value, box.checked);
  busy.value = false;
  // 失败时勾选状态恢复成实际的。
  box.checked = done.value;
};
</script>
