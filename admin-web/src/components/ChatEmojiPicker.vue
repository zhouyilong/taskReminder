<template>
  <div class="emoji-picker" role="dialog" aria-label="选择表情" @mousedown.stop>
    <div class="emoji-tabs" role="tablist">
      <button
        v-for="tab in tabs"
        :key="tab.key"
        type="button"
        role="tab"
        class="emoji-tab"
        :class="{ 'is-active': tab.key === current }"
        :aria-selected="tab.key === current"
        @click="current = tab.key"
      >
        {{ tab.label }}
      </button>
    </div>
    <div class="emoji-grid">
      <button v-for="emoji in visible" :key="emoji" type="button" class="emoji" :title="emoji" @click="pick(emoji)">
        {{ emoji }}
      </button>
      <span v-if="!visible.length" class="muted emoji-empty">还没有最近使用的表情</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { safeLocalStorage } from "../utils/device";
import { EMOJI_CATEGORIES, parseRecentEmojis, pushRecentEmoji } from "../utils/emoji";

const emit = defineEmits<{ select: [emoji: string] }>();

const RECENT_KEY = "taskReminderAdmin.recentEmojis";
const storage = safeLocalStorage();
const recent = ref<string[]>(parseRecentEmojis(storage?.getItem(RECENT_KEY) ?? null));
const tabs = computed(() => [{ key: "recent", label: "最近" }, ...EMOJI_CATEGORIES.map(({ key, label }) => ({ key, label }))]);
const current = ref(recent.value.length ? "recent" : EMOJI_CATEGORIES[0].key);
const visible = computed(() =>
  current.value === "recent" ? recent.value : (EMOJI_CATEGORIES.find((item) => item.key === current.value)?.emojis ?? [])
);

function pick(emoji: string) {
  recent.value = pushRecentEmoji(recent.value, emoji);
  try {
    storage?.setItem(RECENT_KEY, JSON.stringify(recent.value));
  } catch {
    // 存储不可用时只在本页记住
  }
  emit("select", emoji);
}
</script>

<style scoped>
.emoji-picker {
  position: absolute;
  left: 0;
  bottom: calc(100% + 6px);
  z-index: 30;
  width: 340px;
  max-width: calc(100vw - 48px);
  overflow: hidden;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-elevated);
  box-shadow: var(--shadow-float);
}

.emoji-tabs {
  display: flex;
  gap: 2px;
  padding: 6px 6px 0;
  overflow-x: auto;
  border-bottom: 1px solid var(--border);
}

.emoji-tab {
  flex-shrink: 0;
  padding: 4px 9px 6px;
  border: none;
  border-bottom: 2px solid transparent;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-size: var(--font-meta);
  cursor: pointer;
}

.emoji-tab.is-active {
  border-bottom-color: var(--primary);
  color: var(--primary-text);
}

.emoji-grid {
  display: grid;
  grid-template-columns: repeat(9, 1fr);
  gap: 2px;
  max-height: 220px;
  padding: 6px;
  overflow-y: auto;
}

.emoji {
  height: 32px;
  border: none;
  border-radius: 6px;
  background: transparent;
  font-size: 20px;
  line-height: 1;
  cursor: pointer;
}

.emoji:hover {
  background: var(--bg-hover);
}

.emoji-empty {
  grid-column: 1 / -1;
  padding: 16px 0;
  text-align: center;
  font-size: var(--font-meta);
}
</style>
