<template>
  <div class="inv-reminder">
    <slot name="lead" />
    <button type="button" class="inv-reminder-main" @click="openDetail(entry.item.id)">
      <ItemCover :item="entry.item" class="inv-reminder-cover" :icon-size="16" />
      <span class="inv-reminder-text">
        <strong>{{ entry.item.name }}</strong>
        <span>{{ subtitle }}</span>
      </span>
    </button>
    <span class="chip" :class="tone">{{ reminderState(entry) }}</span>
    <slot name="actions" />
    <button v-if="!hideTodo" type="button" class="button secondary inv-sm" :class="{ 'is-done': done }" @click="addTodo(entry)">
      {{ done ? "已在待办" : "加入待办" }}
    </button>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { reminderState, type ReminderEntry } from "../logic";
import { addTodo, categoryName, locationPath, openDetail, todoKey, ui } from "../view";
import ItemCover from "./ItemCover.vue";

const props = withDefaults(defineProps<{ entry: ReminderEntry; hideTodo?: boolean }>(), { hideTodo: false });

const done = computed(() => ui.todoDone.includes(todoKey(props.entry)));

const subtitle = computed(() => {
  const { entry } = props;
  if (entry.kind === "lent") {
    return `借给 ${entry.item.lentTo ?? ""}${entry.item.lentDue ? ` · 应还 ${entry.item.lentDue}` : ""}`;
  }
  if (entry.kind === "lowstock") {
    return `${locationPath(entry.item.locationId)} · 少于等于 ${entry.item.minQuantity} 提醒`;
  }
  return `${categoryName(entry.item.categoryId)} · ${locationPath(entry.item.locationId)}`;
});

const tone = computed(() => {
  const days = props.entry.days ?? 0;
  if (props.entry.kind === "lowstock") return "is-warning";
  if (props.entry.kind === "warranty") return "is-primary";
  if (props.entry.kind === "lent") return days < 0 ? "is-danger" : "is-violet";
  return days < 0 ? "is-danger" : "is-warning";
});
</script>
