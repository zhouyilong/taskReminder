<template>
  <div class="rd-pane">
    <div class="rd-section-head">
      <div class="segmented" role="tablist" aria-label="书架筛选">
        <button
          v-for="item in FILTERS"
          :key="item.key"
          type="button"
          role="tab"
          class="segmented-item"
          :class="{ active: filter === item.key }"
          :aria-selected="filter === item.key"
          @click="filter = item.key"
        >
          {{ item.label }} <span class="rd-faint">{{ counts[item.key] }}</span>
        </button>
      </div>
      <span class="rd-spacer"></span>
      <div class="search-field rd-shelf-search">
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
        <input v-model="query" class="input" placeholder="书名或作者" aria-label="搜索书架" />
      </div>
      <button type="button" class="button rd-sm" :disabled="readonly" @click="openBook(null, filter === 'all' ? 'want' : filter)">加入书架</button>
    </div>
    <div v-if="books.length" class="rd-shelf">
      <button
        v-for="book in books"
        :key="book.id"
        type="button"
        class="rd-shelf-item"
        :disabled="readonly"
        @click="openBook(book)"
        @contextmenu.prevent="menu($event, book)"
      >
        <BookCover :book="book" />
        <span class="rd-shelf-title">{{ book.title }}</span>
        <span class="rd-faint rd-shelf-meta">
          {{ STATUS_LABELS[book.status] }}<template v-if="book.rating"> · {{ "★".repeat(book.rating) }}</template>
        </span>
      </button>
    </div>
    <div v-else class="rd-empty">
      <p>{{ query ? "没有找到" : "书架上还没有书" }}</p>
      <p v-if="!query" class="rd-faint">把想读、在读的书加进来，做计划时直接选。</p>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { useContextMenu } from "../../../sdk";
import BookCover from "../components/BookCover.vue";
import { STATUS_LABELS, statusOrder } from "../logic";
import { readonly, write } from "../store";
import type { BookStatus, ReadingBook } from "../types";
import { askConfirm, derived, openBook, openLog, run } from "../view";

type Filter = "all" | BookStatus;
const FILTERS: Array<{ key: Filter; label: string }> = [
  { key: "all", label: "全部" },
  { key: "reading", label: "在读" },
  { key: "want", label: "想读" },
  { key: "finished", label: "读完" },
  { key: "abandoned", label: "放弃" }
];
const filter = ref<Filter>("all");
const query = ref("");

const counts = computed(() => {
  const result: Record<Filter, number> = { all: 0, reading: 0, want: 0, finished: 0, abandoned: 0 };
  for (const book of derived.books.value) {
    result.all += 1;
    result[book.status] += 1;
  }
  return result;
});

const books = computed(() => {
  const keyword = query.value.trim().toLowerCase();
  return derived.books.value
    .filter(book => filter.value === "all" || book.status === filter.value)
    .filter(book => !keyword || book.title.toLowerCase().includes(keyword) || book.author.toLowerCase().includes(keyword))
    .sort((a, b) => statusOrder[a.status] - statusOrder[b.status] || b.updatedAt.localeCompare(a.updatedAt));
});

const { showContextMenu } = useContextMenu();
const setStatus = (book: ReadingBook, status: BookStatus) =>
  run(() => write("PATCH", `books/${book.id}`, { status }), `已标记为${STATUS_LABELS[status]}`);

const menu = (event: MouseEvent, book: ReadingBook) => {
  if (readonly.value) return;
  const items = [
    { label: "记录阅读", action: () => openLog({ bookId: book.id }) },
    { label: "编辑", action: () => openBook(book) },
    ...(["reading", "finished", "want", "abandoned"] as BookStatus[])
      .filter(status => status !== book.status)
      .map(status => ({ label: `标记为${STATUS_LABELS[status]}`, action: () => void setStatus(book, status) })),
    {
      label: "删除",
      danger: true,
      action: async () => {
        if (await askConfirm("删除书", `从书架删除《${book.title}》？阅读记录会保留书名。`)) {
          await run(() => write("DELETE", `books/${book.id}`), "已删除");
        }
      }
    }
  ];
  showContextMenu(event, items);
};
</script>
