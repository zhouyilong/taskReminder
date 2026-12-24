<template>
  <section v-if="items.length || notice" class="attention-panel" aria-label="需要关注">
    <div class="attention-head">
      <span class="attention-title">需要关注</span>
      <span v-if="items.length" class="attention-count">{{ items.length }}</span>
      <span v-if="staleSince" class="attention-meta">离线，显示 {{ formatDateTime(staleText) }} 同步的内容</span>
      <span v-if="notice" class="attention-notice" role="status">{{ notice }}</span>
    </div>
    <ul class="attention-list">
      <li v-for="item in shown" :key="item.key" class="attention-row" @contextmenu.prevent.stop="openMenu($event, item)">
        <button type="button" class="attention-main" :title="`${appName(item)} · ${item.title}`" @click="open(item)">
          <AppIcon v-if="appMap.get(item.app)" :icon="appMap.get(item.app)!.icon" :color="appMap.get(item.app)!.color" :size="24" />
          <span class="attention-text">{{ item.title }}</span>
          <span v-if="item.note" class="attention-note">{{ item.note }}</span>
          <span class="status-pill attention-status" :class="TONE_CLASS[item.tone]">{{ item.status }}</span>
        </button>
        <button v-if="canAddTodo(item)" type="button" class="button ghost attention-todo" :disabled="adding === item.key" @click="add(item)">
          加入待办
        </button>
      </li>
    </ul>
    <button v-if="items.length > ATTENTION_LIMIT" type="button" class="attention-more" :aria-expanded="expanded" @click="expanded = !expanded">
      {{ expanded ? "收起" : `还有 ${items.length - ATTENTION_LIMIT} 条` }}
    </button>
  </section>
</template>

<script setup lang="ts">
// “今天”页“需要关注”（v3.2.26）：物品管理、阅读成长与家庭日历里今天该处理的事；没有内容时整块不显示。
import { computed, onBeforeUnmount, ref } from "vue";
import AppIcon from "./workbench/AppIcon.vue";
import { errorMessage, formatDateTime, toLocalDateTimeString } from "../format";
import { useAttention } from "../composables/useAttention";
import { useContextMenu } from "../composables/useContextMenu";
import { useNavigation } from "../composables/useNavigation";
import { useWorkbench } from "../composables/useWorkbench";
import { ATTENTION_LIMIT, type AttentionItem, type AttentionTone } from "../workbench/attention";

const TONE_CLASS: Record<AttentionTone, string> = {
  danger: "action-overdue",
  warning: "action-snoozed",
  info: "action-upcoming"
};

const { items, staleSince, canAddTodo, addTodo, ignore } = useAttention();
const { appMap, openApp } = useWorkbench();
const { showContextMenu } = useContextMenu();
const { navigateTo } = useNavigation();

const expanded = ref(false);
const adding = ref("");
const notice = ref("");
let noticeTimer: ReturnType<typeof setTimeout> | undefined;

const shown = computed(() => (expanded.value ? items.value : items.value.slice(0, ATTENTION_LIMIT)));
const staleText = computed(() => toLocalDateTimeString(new Date(staleSince.value)));
const appName = (item: AttentionItem) => appMap.value.get(item.app)?.name ?? "";

const open = async (item: AttentionItem) => {
  if (item.dismissOnOpen) ignore(item);
  if ((await openApp(item.app, item.target ?? undefined)) === "tab") navigateTo("workbench");
};

const add = async (item: AttentionItem) => {
  adding.value = item.key;
  try {
    const result = await addTodo(item);
    if (!result) return;
    // 这一行随即消失，说明去了哪里。
    notice.value = `已加入待办 · 截止 ${formatDateTime(result.dueAt)}`;
    clearTimeout(noticeTimer);
    noticeTimer = setTimeout(() => (notice.value = ""), 5000);
  } catch (error) {
    alert(`加入待办失败：${errorMessage(error)}`);
  } finally {
    adding.value = "";
  }
};

const openMenu = (event: MouseEvent, item: AttentionItem) =>
  showContextMenu(event, [
    { label: `打开${appName(item)}`, action: () => void open(item) },
    ...(canAddTodo(item) ? [{ label: "加入待办", action: () => void add(item) }] : []),
    { label: "不再显示这条", action: () => ignore(item) }
  ]);

onBeforeUnmount(() => clearTimeout(noticeTimer));
</script>

<style scoped>
.attention-panel {
  flex-shrink: 0;
  margin-bottom: 14px;
  padding: 10px 8px 8px;
  border: 1px solid var(--card-border);
  border-radius: var(--radius);
  background: var(--bg-surface);
  box-shadow: var(--shadow-soft);
}

.attention-head {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 0 12px 6px;
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.attention-title {
  color: var(--text-title);
  font-weight: var(--weight-semibold);
}

.attention-count {
  min-width: 20px;
  padding: 0 6px;
  border-radius: var(--radius-chip);
  background: var(--bg-muted);
  color: var(--text-muted);
  font-size: var(--font-caption);
  line-height: 18px;
  text-align: center;
}

.attention-meta,
.attention-notice {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attention-notice {
  margin-left: auto;
  color: var(--success-text);
}

/* 展开后条目很多时在自己里面滚动，时间线始终看得见。 */
.attention-list {
  max-height: min(300px, 30vh);
  margin: 0;
  padding: 0;
  overflow-y: auto;
  list-style: none;
}

.attention-row {
  display: flex;
  align-items: center;
  gap: 4px;
  border-radius: var(--radius-sm);
}

.attention-row:hover {
  background: var(--bg-hover);
}

.attention-main {
  display: flex;
  flex: 1;
  min-width: 0;
  align-items: center;
  gap: 10px;
  padding: 6px 12px;
  border: 0;
  border-radius: var(--radius-sm);
  background: none;
  color: var(--text-title);
  font: inherit;
  font-size: var(--font-body);
  text-align: left;
  cursor: pointer;
}

.attention-text {
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attention-note {
  flex-shrink: 1;
  min-width: 0;
  max-width: 30%;
  overflow: hidden;
  color: var(--text-muted);
  font-size: var(--font-meta);
  text-overflow: ellipsis;
  white-space: nowrap;
}

.attention-status {
  flex-shrink: 0;
  margin-left: auto;
}

.attention-todo {
  flex-shrink: 0;
  height: var(--control-height-sm);
  margin-right: 8px;
  padding: 0 10px;
  font-size: var(--font-meta);
}

.attention-more {
  margin: 4px 0 0 12px;
  padding: 2px 0;
  border: 0;
  background: none;
  color: var(--primary-text);
  font: inherit;
  font-size: var(--font-meta);
  cursor: pointer;
}
</style>
