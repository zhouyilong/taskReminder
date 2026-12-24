<template>
  <div
    class="fam-pill"
    :class="[`tone-${color}`, { 'is-todo': item.entry.kind === 'todo', 'is-done': done, 'is-faint': item.row.missed, 'is-continued': item.index > 0 }]"
    :title="tip"
    @pointerdown="$emit('grab', $event)"
    @click="onClick"
    @dblclick.stop="openEntry(target)"
    @contextmenu.prevent.stop="openMenu($event, target, done)"
  >
    <span v-if="item.time" class="calendar-pill-time">{{ item.time }}</span>
    <span class="calendar-pill-title">{{ item.entry.title }}</span>
    <PeopleTags :entry="item.entry" />
  </div>
</template>

<script setup lang="ts">
// 日历格子里的一条：左侧色条为第一位相关的人的颜色。
import { computed } from "vue";
import { drag } from "../drag";
import { personLabel, whenText, type DayItem } from "../logic";
import { peopleOf, today } from "../store";
import { openEntry, openMenu, type Target } from "../view";
import PeopleTags from "./PeopleTags.vue";

const props = defineProps<{ item: DayItem }>();
defineEmits<{ grab: [event: PointerEvent] }>();

const done = computed(() => Boolean(props.item.row.doneAt));
const color = computed(() => peopleOf(props.item.entry)[0]?.color ?? "slate");
const target = computed<Target>(() => ({
  entry: props.item.entry,
  occurrence: props.item.row.occurrence,
  startDate: props.item.row.startDate,
  endDate: props.item.row.endDate
}));
const tip = computed(() => {
  const { entry, row } = props.item;
  return [
    entry.title,
    whenText(entry, row.startDate, row.endDate, today.value),
    entry.location,
    peopleOf(entry).map(personLabel).join("、"),
    row.missed ? "没有完成，已错过" : ""
  ]
    .filter(Boolean)
    .join("\n");
});
// 拖动结束时的点击不算选中那天。
const onClick = (event: MouseEvent) => {
  if (drag.suppressClick) event.stopPropagation();
};
</script>
