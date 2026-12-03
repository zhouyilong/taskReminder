<template>
  <div class="chat-picker">
    <input v-model="keyword" class="input" type="search" placeholder="搜索联系人" aria-label="搜索联系人" />
    <div class="chat-picker-list">
      <label v-for="person in visible" :key="person.id" class="chat-picker-item">
        <input v-model="selected" type="checkbox" :value="person.id" />
        <span class="chat-dot" :class="{ 'is-online': person.online }"></span>
        <span class="chat-picker-name">{{ displayName(person) }}</span>
        <span class="cell-muted">@{{ person.username }}</span>
      </label>
      <div v-if="!visible.length" class="chat-hint">{{ people.length ? "没有匹配的联系人" : "没有可选择的联系人" }}</div>
    </div>
    <span class="cell-muted">已选择 {{ selected.length }} 人</span>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { displayName, matchesKeyword } from "../chat";
import type { ChatContact } from "../types";

const props = defineProps<{ people: ChatContact[] }>();
const selected = defineModel<string[]>({ required: true });
const keyword = ref("");
const visible = computed(() =>
  props.people.filter(person => matchesKeyword(keyword.value, person.nickname, person.username))
);
</script>
