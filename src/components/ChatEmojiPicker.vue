<template>
  <div class="chat-emoji-picker" role="dialog" aria-label="选择表情" @mousedown.stop>
    <div class="chat-emoji-tabs" role="tablist">
      <button
        v-for="tab in tabs"
        :key="tab.key"
        type="button"
        role="tab"
        class="chat-emoji-tab"
        :class="{ active: tab.key === current }"
        :aria-selected="tab.key === current"
        @click="current = tab.key"
      >
        {{ tab.label }}
      </button>
    </div>
    <div class="chat-emoji-grid">
      <button
        v-for="emoji in visible"
        :key="emoji"
        type="button"
        class="chat-emoji"
        :title="emoji"
        @click="pick(emoji)"
      >
        {{ emoji }}
      </button>
      <span v-if="!visible.length" class="cell-muted chat-emoji-empty">还没有最近使用的表情</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { EMOJI_CATEGORIES, parseRecentEmojis, pushRecentEmoji } from "../emoji";
import { safeStorage } from "../safeStorage";

const emit = defineEmits<{ select: [emoji: string] }>();

const RECENT_KEY = "chatRecentEmojis";
const recent = ref<string[]>(parseRecentEmojis(safeStorage.getItem(RECENT_KEY)));
const tabs = computed(() => [{ key: "recent", label: "最近" }, ...EMOJI_CATEGORIES.map(({ key, label }) => ({ key, label }))]);
const current = ref(recent.value.length ? "recent" : EMOJI_CATEGORIES[0].key);
const visible = computed(() =>
  current.value === "recent" ? recent.value : EMOJI_CATEGORIES.find(item => item.key === current.value)?.emojis ?? []
);

const pick = (emoji: string) => {
  recent.value = pushRecentEmoji(recent.value, emoji);
  safeStorage.setItem(RECENT_KEY, JSON.stringify(recent.value));
  emit("select", emoji);
};
</script>
