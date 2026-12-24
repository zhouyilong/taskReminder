<template>
  <span v-if="shown.length" class="fam-avatars" :title="shown.map(personLabel).join('、')">
    <span v-for="person in shown.slice(0, 3)" :key="person.id" class="fam-avatar" :class="[`tone-${person.color}`, { 'is-left': !isActive(person) }]">
      {{ person.name.slice(0, 1) }}
    </span>
    <span v-if="shown.length > 3" class="fam-faint">+{{ shown.length - 3 }}</span>
    <span v-if="names" class="fam-avatar-names">{{ shown.map(personLabel).join("、") }}</span>
  </span>
  <span v-else-if="names" class="fam-faint">谁都可以</span>
</template>

<script setup lang="ts">
// 相关的人：最多三个头像，`names` 时后面写出名称。
import { computed } from "vue";
import { isActive, personLabel } from "../logic";
import { peopleOf } from "../store";
import type { FamilyEntry } from "../types";

const props = defineProps<{ entry: Pick<FamilyEntry, "people">; names?: boolean }>();
const shown = computed(() => peopleOf(props.entry));
</script>
