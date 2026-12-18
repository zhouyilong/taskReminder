<template>
  <div class="chat-search-panel" role="dialog" aria-label="历史消息搜索" @keydown.esc.stop="emit('close')">
    <div class="chat-search-head">
      <div class="search-field chat-search-field">
        <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
        <input
          ref="input"
          v-model="keyword"
          class="input"
          maxlength="100"
          placeholder="搜索聊天记录，多个关键字用空格分隔"
          aria-label="搜索聊天记录"
        />
      </div>
      <button class="chat-icon-btn" type="button" title="关闭搜索（Esc）" aria-label="关闭" @click="emit('close')">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.close" /></svg>
      </button>
    </div>

    <div class="chat-search-results">
      <div v-if="!keyword.trim()" class="chat-hint">输入关键字搜索本会话的全部历史消息</div>
      <div v-else-if="loading && !results.length" class="chat-hint">正在搜索…</div>
      <div v-else-if="error" class="chat-hint chat-error" role="alert">{{ error }}</div>
      <div v-else-if="searched && !results.length" class="chat-hint">没有找到相关消息</div>
      <button
        v-for="item in results"
        :key="item.id"
        class="chat-search-item"
        type="button"
        :title="'定位到这条消息'"
        @click="emit('jump', item.id)"
      >
        <span class="chat-search-meta">
          <strong>{{ item.senderId === currentUserId ? "我" : item.senderName }}</strong>
          <span class="cell-muted">{{ formatDividerTime(item.createdAt, now) }}</span>
        </span>
        <span class="chat-search-text">
          <template v-for="(part, index) in highlightParts(searchSnippet(item.content, query), query)" :key="index">
            <mark v-if="part.match" class="chat-search-mark">{{ part.text }}</mark>
            <template v-else>{{ part.text }}</template>
          </template>
        </span>
      </button>
      <div v-if="hasMore" class="chat-load-more">
        <button class="button ghost" type="button" :disabled="loading" @click="loadMore">
          {{ loading ? "正在加载…" : "加载更早的结果" }}
        </button>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
import { CHAT_ICONS } from "../chatIcons";
import { nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { formatDividerTime, highlightParts, SEARCH_PAGE, searchSnippet } from "../chat";
import { errorMessage } from "../format";
import type { ChatMessage } from "../types";

const props = defineProps<{ conversationId: string; currentUserId: string }>();
const emit = defineEmits<{ (e: "close"): void; (e: "jump", messageId: number): void }>();

const input = ref<HTMLInputElement | null>(null);
const keyword = ref("");
/** 结果对应的关键字（输入框可能已经又改了）。 */
const query = ref("");
const results = ref<ChatMessage[]>([]);
const hasMore = ref(false);
const loading = ref(false);
const searched = ref(false);
const error = ref("");
const now = new Date();
let timer: ReturnType<typeof setTimeout> | null = null;
let sequence = 0;

const run = async (append: boolean) => {
  const text = append ? query.value : keyword.value.trim();
  if (!text) return;
  const seq = ++sequence;
  loading.value = true;
  error.value = "";
  try {
    const beforeId = append ? results.value[results.value.length - 1]?.id : undefined;
    const page = await api.chatSearchMessages(props.conversationId, text, { beforeId, limit: SEARCH_PAGE });
    if (seq !== sequence) return;
    query.value = text;
    results.value = append ? [...results.value, ...page.messages] : page.messages;
    hasMore.value = page.hasMore;
    searched.value = true;
  } catch (err) {
    if (seq === sequence) error.value = errorMessage(err);
  } finally {
    if (seq === sequence) loading.value = false;
  }
};

const loadMore = () => void run(true);

watch(keyword, value => {
  if (timer) clearTimeout(timer);
  if (!value.trim()) {
    sequence += 1;
    results.value = [];
    hasMore.value = false;
    searched.value = false;
    loading.value = false;
    error.value = "";
    return;
  }
  timer = setTimeout(() => {
    timer = null;
    void run(false);
  }, 300);
});

onMounted(() => void nextTick(() => input.value?.focus()));
onBeforeUnmount(() => {
  if (timer) clearTimeout(timer);
  sequence += 1;
});
</script>
