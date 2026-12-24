<template>
  <div class="fam-pane">
    <header class="fam-head"><h1 class="fam-title">动态</h1><span class="fam-faint">保留一年</span></header>
    <div class="fam-scroll">
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <p v-else-if="!items.length" class="table-empty fam-empty">{{ loading ? "正在加载…" : "还没有动态" }}</p>
      <section v-for="group in groups" :key="group.day" class="fam-group">
        <h2 class="fam-group-title">{{ dayText(group.day, today) }}</h2>
        <component
          :is="openable(item) ? 'button' : 'div'"
          v-for="item in group.items"
          :key="item.id"
          class="fam-activity"
          v-bind="openable(item) ? { type: 'button' } : {}"
          @click="open(item)"
        >
          <span class="fam-activity-time">{{ hm(new Date(item.createdAt)) }}</span>
          <span class="fam-activity-text"><strong>{{ item.actorName }}</strong> {{ item.summary }}<template v-if="item.targetName"> “{{ item.targetName }}”</template></span>
        </component>
      </section>
      <button v-if="hasMore" type="button" class="button secondary fam-more" :disabled="loading" @click="more">{{ loading ? "正在加载…" : "加载更多" }}</button>
    </div>
  </div>
</template>

<script setup lang="ts">
// 动态页（v3.2.27）：谁在什么时候加了、改了、完成了什么。
import { computed, ref, watch } from "vue";
import { dayText, hm, ONCE, ymd } from "../logic";
import { board, entryOf, errorText, loadActivities, today } from "../store";
import type { FamilyActivity } from "../types";
import { openEntry } from "../view";

const items = ref<FamilyActivity[]>([]);
const hasMore = ref(false);
const loading = ref(false);
const error = ref("");
let request = 0;

const load = async (reset: boolean) => {
  const current = ++request;
  loading.value = true;
  try {
    const page = await loadActivities(reset ? undefined : items.value[items.value.length - 1]?.id);
    if (current !== request) return;
    error.value = "";
    if (reset) {
      // 只补上新的，已经展开的更早内容保留。
      const known = items.value.filter(item => item.id < (page.activities[page.activities.length - 1]?.id ?? 0));
      const connected = items.value.some(item => page.activities.some(fresh => fresh.id === item.id));
      items.value = connected ? [...page.activities, ...known] : page.activities;
      if (!connected || !known.length) hasMore.value = page.hasMore;
    } else {
      items.value = [...items.value, ...page.activities];
      hasMore.value = page.hasMore;
    }
  } catch (err) {
    if (current === request && !items.value.length) error.value = errorText(err);
  } finally {
    if (current === request) loading.value = false;
  }
};
const more = () => load(false);

watch(
  () => [board.value?.spaceId, board.value?.seq] as const,
  ([id], previous) => {
    if (id !== previous?.[0]) items.value = [];
    void load(true);
  },
  { immediate: true }
);

const groups = computed(() => {
  const result: Array<{ day: string; items: FamilyActivity[] }> = [];
  for (const item of items.value) {
    const day = ymd(new Date(item.createdAt));
    const last = result[result.length - 1];
    if (last?.day === day) last.items.push(item);
    else result.push({ day, items: [item] });
  }
  return result;
});

const openable = (item: FamilyActivity) => Boolean(item.targetId && entryOf(item.targetId));
const open = (item: FamilyActivity) => {
  const entry = item.targetId ? entryOf(item.targetId) : undefined;
  if (entry) openEntry({ entry, occurrence: entry.rule ? (entry.startDate ?? ONCE) : ONCE, startDate: entry.startDate, endDate: entry.endDate });
};
</script>
