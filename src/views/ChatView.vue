<template>
  <div class="tab-panel chat-panel">
    <div class="section-heading">
      <div class="section-title">聊天</div>
      <AppVersionBadge v-if="standalone" />
      <span v-if="unreadTotal" class="section-meta">{{ unreadTotal }} 条未读</span>
      <div class="chat-heading-actions">
        <button v-if="available" type="button" class="chat-icon-btn" title="聊天设置：新消息提醒、提示音与特效" aria-label="聊天设置" @click="settingsOpen = true">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.settings" /><circle cx="12" cy="12" r="3" /></svg>
        </button>
        <WindowPinButton v-if="standalone" icon-only />
        <button v-if="!standalone" type="button" class="chat-icon-btn chat-popout" title="在独立窗口打开聊天" aria-label="独立窗口" @click="popout">
          <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.popout" /></svg>
        </button>
      </div>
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
          <button type="button" class="chat-icon-btn chat-aside-toggle" title="展开会话列表（Ctrl+B）" aria-label="展开会话列表" @click="setAsideCollapsed(false)">
            <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.expand" /></svg>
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
              <ChatAvatar :name="item.name" :avatar="conversationAvatar(item)" :kind="item.kind">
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
              <button type="button" class="chat-icon-btn" title="发起私聊或新建群聊" aria-label="发起聊天" @click.stop="openStartMenu">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.plus" /></svg>
              </button>
            </div>
            <div class="chat-aside-bar">
              <div class="segmented">
                <button class="segmented-item" :class="{ active: section === 'sessions' }" type="button" @click="section = 'sessions'">会话</button>
                <button class="segmented-item" :class="{ active: section === 'contacts' }" type="button" @click="section = 'contacts'">联系人</button>
              </div>
              <button v-if="canFavorite" type="button" class="chat-icon-btn" title="我的收藏" aria-label="我的收藏" @click="favoritesOpen = true">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.star" /></svg>
              </button>
              <button type="button" class="chat-icon-btn chat-aside-toggle" title="收起会话列表（Ctrl+B）" aria-label="收起会话列表" @click="setAsideCollapsed(true)">
                <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="CHAT_ICONS.collapse" /></svg>
              </button>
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
              <ChatAvatar :name="item.name" :avatar="conversationAvatar(item)" :kind="item.kind">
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
    <ChatSettingsModal :open="settingsOpen" @close="settingsOpen = false" />
    <ShareOpenModal v-if="shareRequest" :initial-text="shareRequest" @close="shareRequest = null" />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { api } from "../api";
import AppVersionBadge from "../components/AppVersionBadge.vue";
import ChatAvatar from "../components/ChatAvatar.vue";
import ChatFavoritesModal from "../components/ChatFavoritesModal.vue";
import ChatSettingsModal from "../components/ChatSettingsModal.vue";
import ChatThread from "../components/ChatThread.vue";
import WindowPinButton from "../components/WindowPinButton.vue";
import { safeStorage } from "../safeStorage";
import { CHAT_ICONS } from "../chatIcons";
import { conversationPreview, displayName, formatListTime, formatUnread, matchesKeyword } from "../chat";
import { errorMessage } from "../format";
import { VIEW_SHORTCUT_EVENT, type ShortcutAction } from "../keyboard";
import { useContextMenu } from "../composables/useContextMenu";
import { useChat } from "../composables/useChat";
import { useCloud } from "../composables/useCloud";
import { useNow } from "../composables/useNow";
import type { ChatConversation } from "../types";
import { shareRequest } from "../workbench/apps/drive/opener";

defineProps<{ standalone?: boolean }>();
const ShareOpenModal = defineAsyncComponent(() => import("../workbench/apps/drive/components/ShareOpenModal.vue"));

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
  createGroupOpen,
  load,
  openConversation,
  setViewVisible,
  openDirect,
  canAvatar,
  myAvatar,
  editMyAvatar,
  conversationAvatar,
  canFavorite,
  canPinConversation,
  favoritesOpen,
  setPinned,
  setMuted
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

// v3.2.22：“发起私聊 / 新建群聊”收进搜索框旁的“+”菜单。
const openStartMenu = (event: MouseEvent) => {
  showContextMenu(event, [
    { label: "发起私聊", action: () => void startDirect() },
    // 建群需要连接（与原来的按钮一致）。
    ...(online.value ? [{ label: "新建群聊", action: () => (createGroupOpen.value = true) }] : [])
  ]);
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

// 聊天设置（v3.2.19）：新消息提醒、提示音与特效都集中在这里。
const settingsOpen = ref(false);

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
    ...(item.kind === "transfer"
      ? []
      : [{ label: item.muted ? "取消免打扰" : "免打扰", action: () => run(setMuted(item.id, !item.muted)) }])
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
