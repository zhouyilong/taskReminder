<template>
  <div class="fam-pane">
    <header class="fam-head">
      <h1 class="fam-title">待办</h1>
      <span class="fam-spacer"></span>
      <div class="segmented" role="radiogroup" aria-label="筛选">
        <button type="button" class="segmented-item" role="radio" :class="{ active: !ui.mineOnly }" :aria-checked="!ui.mineOnly" @click="setMineOnly(false)">全部</button>
        <button type="button" class="segmented-item" role="radio" :class="{ active: ui.mineOnly }" :aria-checked="ui.mineOnly" @click="setMineOnly(true)">与我有关</button>
      </div>
      <button type="button" class="button" :disabled="readonly" @click="openNew('todo')"><Ico :d="ICONS.plus" :size="14" />新建</button>
    </header>
    <QuickAdd class="fam-todo-add" />
    <div class="fam-scroll">
      <p v-if="!groups.length" class="table-empty fam-empty">{{ filtered ? "没有符合筛选的待办" : "没有待办。谁有空谁做的事，都可以写在这里" }}</p>
      <section v-for="group in groups" :key="group.key" class="fam-group">
        <h2 class="fam-group-title" :class="`is-${group.key}`">{{ group.label }} <span>{{ group.items.length }}</span></h2>
        <EntryRow
          v-for="item in group.items"
          :key="item.key"
          names
          :entry="item.entry"
          :occurrence="item.occurrence"
          :start-date="item.date"
          :end-date="item.date"
          :time="item.date ? whenText(item.entry, item.date, null, today) : ''"
          :overdue="item.overdue"
        />
      </section>
      <section v-if="done.length || older" class="fam-group">
        <h2 class="fam-group-title">最近完成 <span>{{ done.length }}</span></h2>
        <EntryRow
          v-for="item in done"
          :key="item.key"
          names
          :entry="item.entry"
          :occurrence="item.occurrence"
          :start-date="item.date"
          :end-date="item.date"
          :time="item.date ? whenText(item.entry, item.date, null, today) : ''"
          :done-at="item.done!.doneAt"
          :done-by="item.done!.doneBy"
        />
        <button v-if="older" type="button" class="fam-link fam-more" @click="limit += 50">显示更早完成的（{{ older }}）</button>
      </section>
    </div>
  </div>
</template>

<script setup lang="ts">
// 待办页（v3.2.27）：按逾期、今天、之后、没有日期分组；最近完成先显示 7 天内的，可继续展开。
import { computed, ref } from "vue";
import EntryRow from "../components/EntryRow.vue";
import Ico from "../components/Ico.vue";
import QuickAdd from "../components/QuickAdd.vue";
import { ICONS } from "../icons";
import { groupTodos, recentDone, reminderTargets, whenText } from "../logic";
import { board, entryOf, now, readonly, status, today, todos } from "../store";
import type { FamilyEntry } from "../types";
import { matchesPerson, openNew, setMineOnly, ui } from "../view";

const mine = (entry: FamilyEntry) =>
  reminderTargets(entry.people, board.value?.people ?? []).some(person => person.userId === status.value?.userId);
const filtered = computed(() => ui.mineOnly || Boolean(ui.person));
const shows = (entry: FamilyEntry | undefined) => Boolean(entry && matchesPerson(entry) && (!ui.mineOnly || mine(entry)));

const groups = computed(() => groupTodos(todos.value.filter(row => shows(entryOf(row.entryId))), entryOf, today.value));

const allDone = computed(() => (board.value ? recentDone(board.value, entryOf, "").filter(item => shows(item.entry)) : []));
const weekAgo = computed(() => new Date(now.value.getTime() - 7 * 86_400_000).toISOString());
/** 7 天之前的再多显示几条。 */
const limit = ref(0);
const recent = computed(() => allDone.value.filter(item => item.done!.doneAt! >= weekAgo.value).length);
const done = computed(() => allDone.value.slice(0, recent.value + limit.value));
const older = computed(() => allDone.value.length - done.value.length);
</script>
