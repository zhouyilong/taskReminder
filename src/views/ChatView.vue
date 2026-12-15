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
        <label>
          <input type="checkbox" :checked="effectsEnabled" @change="setEffectsEnabled(!effectsEnabled)" />
          <span title="消息里提到“下雪”等词时播放动画，只影响本机">聊天特效</span>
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

    <div v-else class="chat-layout" :class="{ 'has-active': Boolean(activeConversation), 'is-aside-collapsed': asideCollapsed }">
      <aside class="chat-aside" :class="{ 'is-collapsed': asideCollapsed }">
        <!-- v3.2.15：收起后只留会话头像窄栏（未读数为角标），宽度不足时（单栏布局）不生效。 -->
        <div class="chat-rail">
          <button type="button" class="chat-aside-toggle" title="展开会话列表（Ctrl+B）" aria-label="展开会话列表" @click="setAsideCollapsed(false)">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h16v14H4zM9 5v14M13 10l2 2-2 2" /></svg>
          </button>
          <div class="chat-rail-list">
            <button
              v-for="item in conversations"
              :key="item.id"
              class="chat-rail-item"
              :class="{ active: item.id === activeId, 'is-pinned': item.pinnedAt }"
              type="button"
              :title="item.unreadCount ? `${item.name}（${formatUnread(item.unreadCount)} 条未读）` : item.name"
              :aria-label="item.name"
              @click="openConversation(item.id)"
              @contextmenu.prevent.stop="openItemMenu($event, item)"
            >
              <ChatAvatar :name="item.name" :avatar="conversationAvatar(item)" :channel="item.kind === 'channel'">
                <span v-if="item.kind === 'direct'" class="chat-dot is-corner" :class="{ 'is-online': item.peer?.online }"></span>
                <span v-if="item.unreadCount" class="chat-unread is-corner" :class="{ 'is-muted': item.muted }">{{ formatUnread(item.unreadCount) }}</span>
              </ChatAvatar>
            </button>
          </div>
        </div>

        <div class="chat-aside-full">
          <div class="chat-aside-top">
            <div class="chat-aside-search">
              <button v-if="canAvatar" type="button" class="chat-me" title="我的头像，点击更换" aria-label="更换我的头像" @click="editMyAvatar">
                <ChatAvatar class="is-small" :name="myName" :avatar="myAvatar" />
              </button>
              <button type="button" class="chat-aside-toggle" title="收起会话列表（Ctrl+B）" aria-label="收起会话列表" @click="setAsideCollapsed(true)">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 5h16v14H4zM9 5v14M15 10l-2 2 2 2" /></svg>
              </button>
              <button v-if="canFavorite" type="button" class="chat-aside-toggle" title="我的收藏" aria-label="我的收藏" @click="favoritesOpen = true">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 4l2.4 5 5.6.8-4 3.9.9 5.5-4.9-2.6-4.9 2.6.9-5.5-4-3.9 5.6-.8z" /></svg>
              </button>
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
              :class="{ active: item.id === activeId, 'is-pinned': item.pinnedAt }"
              type="button"
              @click="openConversation(item.id)"
              @contextmenu.prevent.stop="openItemMenu($event, item)"
            >
              <ChatAvatar :name="item.name" :avatar="conversationAvatar(item)" :channel="item.kind === 'channel'">
                <span v-if="item.kind === 'direct'" class="chat-dot is-corner" :class="{ 'is-online': item.peer?.online }"></span>
              </ChatAvatar>
              <span class="chat-item-body">
                <span class="chat-item-line">
                  <span class="chat-item-name">{{ item.name }}</span>
                  <svg v-if="item.pinnedAt" class="chat-item-pin" viewBox="0 0 24 24" role="img" aria-label="已置顶"><path d="M9 4h6l-1 6 3.5 3.5h-11L10 10zM12 13.5V20" /></svg>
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
              <ChatAvatar :name="displayName(person)" :avatar="person.avatar">
                <span class="chat-dot is-corner" :class="{ 'is-online': person.online }"></span>
              </ChatAvatar>
              <span class="chat-item-body">
                <span class="chat-item-name">{{ displayName(person) }}</span>
                <span class="chat-item-preview">@{{ person.username }} · {{ person.online ? "在线" : "离线" }}</span>
              </span>
            </button>
            <div v-if="!visibleContacts.length" class="chat-hint">{{ keyword ? "没有匹配的联系人" : "还没有其他账号" }}</div>
          </div>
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
    <ChatFavoritesModal v-if="canFavorite" />
  </div>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../api";
import ChatAvatar from "../components/ChatAvatar.vue";
import ChatFavoritesModal from "../components/ChatFavoritesModal.vue";
import ChatThread from "../components/ChatThread.vue";
import { safeStorage } from "../safeStorage";
import { conversationPreview, displayName, formatListTime, formatUnread, matchesKeyword } from "../chat";
import { errorMessage } from "../format";
import { VIEW_SHORTCUT_EVENT, type ShortcutAction } from "../keyboard";
import { useContextMenu } from "../composables/useContextMenu";
import { useChat } from "../composables/useChat";
import { useCloud } from "../composables/useCloud";
import { useNow } from "../composables/useNow";
import type { ChatConversation, ChatPreferences } from "../types";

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
  savePreferences,
  canAvatar,
  myAvatar,
  editMyAvatar,
  conversationAvatar,
  canFavorite,
  canPinConversation,
  favoritesOpen,
  setPinned,
  setMuted,
  effectsEnabled,
  setEffectsEnabled
} = useChat();
const { cloudStatus } = useCloud();
const myName = computed(() => cloudStatus.value?.nickname || cloudStatus.value?.username || "我");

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

// v3.2.15：左栏收起（本机记忆，主窗口与独立聊天窗口共用；另一个窗口改了也跟着变）。
const ASIDE_KEY = "chatAsideCollapsed";
const asideCollapsed = ref(safeStorage.getItem(ASIDE_KEY) === "1");
const setAsideCollapsed = (value: boolean) => {
  asideCollapsed.value = value;
  safeStorage.setItem(ASIDE_KEY, value ? "1" : "0");
};
const handleStorage = (event: StorageEvent) => {
  if (event.key === ASIDE_KEY) asideCollapsed.value = event.newValue === "1";
};
// Ctrl+B 切换；只在聊天页有效（不放进全局快捷键，避免和编辑器的加粗冲突）。
const handleKeydown = (event: KeyboardEvent) => {
  if (!(event.ctrlKey || event.metaKey) || event.altKey || event.shiftKey || event.isComposing) return;
  if (event.key.toLowerCase() !== "b" || available.value !== true) return;
  const target = event.target as HTMLElement | null;
  if (target?.closest?.('[contenteditable=""], [contenteditable="true"], .modal')) return;
  event.preventDefault();
  setAsideCollapsed(!asideCollapsed.value);
};

// v3.2.6：聊天页按 Esc 先收起会话里的浮层（表情、引用、搜索、图片预览），都没有时隐藏主窗口到托盘。
const threadRef = ref<InstanceType<typeof ChatThread> | null>(null);
const { contextMenu, showContextMenu, hideContextMenu } = useContextMenu();

// v3.2.17：会话列表右键：置顶（只对自己）与免打扰。
const openItemMenu = (event: MouseEvent, item: ChatConversation) => {
  if (!online.value) return;
  const run = (task: Promise<unknown>) => void task.catch(error => alert(`设置失败：${errorMessage(error)}`));
  showContextMenu(event, [
    ...(canPinConversation.value
      ? [{ label: item.pinnedAt ? "取消置顶" : "置顶", action: () => run(setPinned(item.id, !item.pinnedAt)) }]
      : []),
    { label: item.muted ? "取消免打扰" : "免打扰", action: () => run(setMuted(item.id, !item.muted)) }
  ]);
};
const handleViewShortcut = (event: Event) => {
  const action = (event as CustomEvent<ShortcutAction>).detail;
  // Ctrl+F：收起时先展开，搜索框才能聚焦（v3.2.15）。
  if (action?.type === "search") {
    if (asideCollapsed.value) setAsideCollapsed(false);
    return;
  }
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
  window.addEventListener("keydown", handleKeydown);
  window.addEventListener("storage", handleStorage);
  setViewVisible(true);
  // 离开页面期间缓存可能已被丢弃，回来时补上当前会话。
  if (activeId.value && !threads[activeId.value]?.loaded) void openConversation(activeId.value);
  if (available.value === null && !loading.value) void load();
});

onBeforeUnmount(() => {
  window.removeEventListener(VIEW_SHORTCUT_EVENT, handleViewShortcut);
  window.removeEventListener("keydown", handleKeydown);
  window.removeEventListener("storage", handleStorage);
  setViewVisible(false);
});
</script>
