<template>
  <div class="tab-panel chat-panel">
    <div class="section-heading">
      <div class="section-title">聊天</div>
      <span v-if="unreadTotal" class="section-meta">{{ unreadTotal }} 条未读</span>
      <div v-if="available" class="chat-preferences">
        <label>
          <input type="checkbox" :checked="preferences.notificationEnabled" @change="toggle('notificationEnabled')" />
          <span title="复用提醒弹窗，在屏幕右下角合并显示新消息；是否同时发系统通知跟随提醒设置">新消息弹窗提醒</span>
        </label>
        <label>
          <input type="checkbox" :checked="preferences.soundEnabled" @change="toggle('soundEnabled')" />
          新消息提示音
        </label>
      </div>
      <button v-if="!standalone" type="button" class="button secondary chat-popout" title="在独立窗口打开聊天" @click="popout">
        <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14 4h6v6M20 4l-9 9M10 5H5v14h14v-5" /></svg>
        独立窗口
      </button>
    </div>

    <div v-if="!online" class="chat-banner" role="status">云端连接中断，正在重连；消息仍可发送，失败的会在恢复后自动重发</div>

    <div v-if="available !== true" class="table-card chat-placeholder">
      <div class="table-empty">
        <template v-if="available === false">
          <span class="table-empty-title">聊天不可用</span>
          <span class="table-empty-hint">当前云端服务未开启聊天，或服务端版本较旧</span>
          <button class="button secondary" type="button" :disabled="loading" @click="load">重新检查</button>
        </template>
        <template v-else-if="loadError">
          <span class="table-empty-title">聊天加载失败</span>
          <span class="table-empty-hint">{{ loadError }}</span>
          <button class="button secondary" type="button" :disabled="loading" @click="load">重试</button>
        </template>
        <span v-else class="table-empty-title">正在连接聊天服务…</span>
      </div>
    </div>

    <div v-else class="chat-layout" :class="{ 'has-active': Boolean(activeConversation) }">
      <aside class="chat-aside">
        <div class="chat-aside-top">
          <div class="search-field">
            <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="6.5" /><path d="M16 16l4 4" /></svg>
            <input
              ref="searchInput"
              v-model="keyword"
              class="input"
              data-shortcut="search"
              :placeholder="section === 'sessions' ? '搜索会话' : '搜索联系人'"
              aria-label="搜索会话或联系人"
            />
          </div>
          <div class="chat-aside-actions">
            <button class="button secondary" type="button" :disabled="!online" @click="createGroupOpen = true">新建群聊</button>
            <button class="button secondary" type="button" @click="startDirect">发起私聊</button>
          </div>
          <div class="segmented">
            <button class="segmented-item" :class="{ active: section === 'sessions' }" type="button" @click="section = 'sessions'">会话</button>
            <button class="segmented-item" :class="{ active: section === 'contacts' }" type="button" @click="section = 'contacts'">联系人</button>
          </div>
        </div>

        <div v-if="section === 'sessions'" class="chat-list">
          <button
            v-for="item in visibleConversations"
            :key="item.id"
            class="chat-item"
            :class="{ active: item.id === activeId }"
            type="button"
            @click="openConversation(item.id)"
          >
            <span class="chat-avatar" aria-hidden="true">
              {{ item.kind === "channel" ? "#" : avatarText(item.name) }}
              <span v-if="item.kind === 'direct'" class="chat-dot is-corner" :class="{ 'is-online': item.peer?.online }"></span>
            </span>
            <span class="chat-item-body">
              <span class="chat-item-line">
                <span class="chat-item-name">{{ item.name }}</span>
                <span class="chat-item-time">{{ formatListTime(item.lastMessageAt, now) }}</span>
              </span>
              <span class="chat-item-line">
                <span v-if="item.id !== activeId && (drafts[item.id]?.trim() || staged[item.id]?.length)" class="chat-item-preview">
                  <strong class="chat-draft-label">[草稿]</strong>
                  {{ drafts[item.id]?.trim() || staged[item.id]?.[0]?.name }}
                </span>
                <span v-else class="chat-item-preview">{{ conversationPreview(item, currentUserId) }}</span>
                <span v-if="item.muted" class="chat-item-muted">免打扰</span>
                <span v-if="item.unreadCount" class="chat-unread" :class="{ 'is-muted': item.muted }">{{ formatUnread(item.unreadCount) }}</span>
              </span>
            </span>
          </button>
          <div v-if="!visibleConversations.length" class="chat-hint">{{ keyword ? "没有匹配的会话" : "还没有会话" }}</div>
        </div>

        <div v-else class="chat-list">
          <button
            v-for="person in visibleContacts"
            :key="person.id"
            class="chat-item"
            type="button"
            :disabled="!online"
            @click="chatWith(person.id)"
          >
            <span class="chat-avatar" aria-hidden="true">
              {{ avatarText(displayName(person)) }}
              <span class="chat-dot is-corner" :class="{ 'is-online': person.online }"></span>
            </span>
            <span class="chat-item-body">
              <span class="chat-item-name">{{ displayName(person) }}</span>
              <span class="chat-item-preview">@{{ person.username }} · {{ person.online ? "在线" : "离线" }}</span>
            </span>
          </button>
          <div v-if="!visibleContacts.length" class="chat-hint">{{ keyword ? "没有匹配的联系人" : "还没有其他账号" }}</div>
        </div>
      </aside>

      <section class="chat-main">
        <ChatThread v-if="activeConversation" ref="threadRef" :key="activeConversation.id" :conversation="activeConversation" />
        <div v-else class="table-empty chat-main-empty">
          <span class="table-empty-title">{{ notice || "选择一个会话开始聊天" }}</span>
          <span class="table-empty-hint">也可以从联系人发起私聊</span>
        </div>
      </section>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../api";
import ChatThread from "../components/ChatThread.vue";
import { avatarText, conversationPreview, displayName, formatListTime, formatUnread, matchesKeyword } from "../chat";
import { errorMessage } from "../format";
import { VIEW_SHORTCUT_EVENT, type ShortcutAction } from "../keyboard";
import { useContextMenu } from "../composables/useContextMenu";
import { useChat } from "../composables/useChat";
import { useNow } from "../composables/useNow";
import type { ChatPreferences } from "../types";

defineProps<{ standalone?: boolean }>();

const {
  available,
  drafts,
  staged,
  loading,
  loadError,
  notice,
  online,
  currentUserId,
  conversations,
  contacts,
  activeId,
  activeConversation,
  unreadTotal,
  threads,
  preferences,
  createGroupOpen,
  load,
  openConversation,
  setViewVisible,
  openDirect,
  savePreferences
} = useChat();

const popout = async () => {
  try {
    await api.openStandalone(null, activeId.value);
  } catch (error) {
    alert(`打开独立窗口失败：${errorMessage(error)}`);
  }
};

const now = useNow();
const keyword = ref("");
const section = ref<"sessions" | "contacts">("sessions");
const searchInput = ref<HTMLInputElement | null>(null);

const visibleConversations = computed(() =>
  conversations.value.filter(item =>
    matchesKeyword(keyword.value, item.name, item.peer?.username, conversationPreview(item, currentUserId.value))
  )
);
// 在线的联系人排在前面。
const visibleContacts = computed(() =>
  contacts.value
    .filter(person => matchesKeyword(keyword.value, person.nickname, person.username))
    .sort((a, b) => Number(b.online) - Number(a.online) || a.username.localeCompare(b.username))
);

const startDirect = async () => {
  section.value = "contacts";
  await nextTick();
  searchInput.value?.focus();
};

const chatWith = async (userId: string) => {
  try {
    await openDirect(userId);
    section.value = "sessions";
    keyword.value = "";
  } catch (error) {
    alert(`发起私聊失败：${errorMessage(error)}`);
  }
};

const toggle = async (key: keyof ChatPreferences) => {
  try {
    await savePreferences({ ...preferences.value, [key]: !preferences.value[key] });
  } catch (error) {
    alert(`保存聊天提醒设置失败：${errorMessage(error)}`);
  }
};

// v3.2.6：聊天页按 Esc 先收起会话里的浮层（表情、引用、搜索、图片预览），都没有时隐藏主窗口到托盘。
const threadRef = ref<InstanceType<typeof ChatThread> | null>(null);
const { contextMenu, hideContextMenu } = useContextMenu();
const handleViewShortcut = (event: Event) => {
  const action = (event as CustomEvent<ShortcutAction>).detail;
  if (action?.type !== "escape") return;
  if (contextMenu.visible) {
    hideContextMenu();
    return;
  }
  if (threadRef.value?.handleEscape()) return;
  try {
    void getCurrentWindow().hide();
  } catch (error) {
    console.warn("[chat] 隐藏主窗口失败", error);
  }
};

onMounted(() => {
  window.addEventListener(VIEW_SHORTCUT_EVENT, handleViewShortcut);
  setViewVisible(true);
  // 离开页面期间缓存可能已被丢弃，回来时补上当前会话。
  if (activeId.value && !threads[activeId.value]?.loaded) void openConversation(activeId.value);
  if (available.value === null && !loading.value) void load();
});

onBeforeUnmount(() => {
  window.removeEventListener(VIEW_SHORTCUT_EVENT, handleViewShortcut);
  setViewVisible(false);
});
</script>
