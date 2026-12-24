<template>
  <div class="fam-picker" role="group" aria-label="相关的人">
    <button
      v-for="person in options"
      :key="person.id"
      type="button"
      class="fam-person-chip"
      :class="{ 'is-on': model.includes(person.id) }"
      :aria-pressed="model.includes(person.id)"
      :disabled="disabled"
      @click="toggle(person.id)"
    >
      <span aria-hidden="true" class="fam-avatar" :class="`tone-${person.color}`">{{ person.name.slice(0, 1) }}</span>{{ personLabel(person) }}
    </button>
    <p class="fam-faint fam-picker-hint">{{ hint }}</p>
  </div>
</template>

<script setup lang="ts">
// 选择相关的人（可多选）。下面写明会提醒谁：只有孩子等没有账号的家人时提醒全家。
import { computed } from "vue";
import { isActive, personLabel, reminderTargets } from "../logic";
import { board } from "../store";
import type { EntryKind } from "../types";

const props = defineProps<{ kind: EntryKind; dated: boolean; disabled?: boolean }>();
const model = defineModel<string[]>({ required: true });

const people = computed(() => board.value?.people ?? []);
// 已退出的人只在原来就选了他时显示，可以取消。
const initial = new Set(model.value);
const options = computed(() => people.value.filter(person => isActive(person) || initial.has(person.id)));

const toggle = (id: string) => {
  model.value = model.value.includes(id) ? model.value.filter(item => item !== id) : [...model.value, id];
};

const hint = computed(() => {
  const who = reminderTargets(model.value, people.value).map(person => person.name).join("、");
  const lead = model.value.length ? "" : props.kind === "todo" ? "不选就是谁都可以做。" : "";
  return props.dated ? `${lead}会提醒：${who}` : `${lead}没有日期，不提醒`;
});
</script>
