<template>
  <aside class="sidebar" :class="{ collapsed: isSidebarCollapsed }">
    <div class="sidebar-header">
      <span class="sidebar-title" v-if="!isSidebarCollapsed">菜单</span>
      <button
        class="sidebar-toggle"
        type="button"
        :title="isSidebarCollapsed ? '展开菜单' : '收起菜单'"
        @click="toggleSidebar"
      >
        <svg viewBox="0 0 24 24" aria-hidden="true">
          <path d="M14.5 6L8.5 12L14.5 18" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" />
        </svg>
      </button>
    </div>
    <div class="sidebar-scroll">
      <section v-for="group in groups" :key="group.key" class="sidebar-group" :class="{ folded: group.folded }">
        <button
          class="sidebar-group-title"
          type="button"
          :aria-expanded="!group.folded"
          :disabled="group.locked"
          :title="group.locked ? '当前页面所在的分组' : group.folded ? '展开分组' : '折叠分组'"
          @click="toggleGroup(group.key)"
        >
          <svg class="sidebar-group-arrow" viewBox="0 0 24 24" aria-hidden="true">
            <path d="M9 6l6 6-6 6" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
          </svg>
          <span class="sidebar-group-label">{{ group.label }}</span>
          <span v-if="group.folded && group.badge" class="sidebar-group-badge">{{ group.badge }}</span>
        </button>
        <div v-show="!group.folded" class="sidebar-group-items">
          <button
            v-for="tab in group.tabs"
            :key="tab.key"
            class="tab-button"
            :class="{ active: activeTab === tab.key }"
            :title="isSidebarCollapsed ? tab.label : undefined"
            @click="activeTab = tab.key"
          >
            <span class="tab-icon" v-html="tab.icon"></span>
            <span class="tab-text">{{ tab.label }}</span>
            <span v-if="tab.badge" class="tab-badge">{{ tab.badge }}</span>
          </button>
        </div>
      </section>
      <span class="sidebar-spacer" aria-hidden="true"></span>
      <button
        v-for="tab in footer"
        :key="tab.key"
        class="tab-button"
        :class="{ active: activeTab === tab.key }"
        :title="isSidebarCollapsed ? tab.label : undefined"
        @click="activeTab = tab.key"
      >
        <span class="tab-icon" v-html="tab.icon"></span>
        <span class="tab-text">{{ tab.label }}</span>
        <span v-if="tab.badge" class="tab-badge">{{ tab.badge }}</span>
      </button>
    </div>
  </aside>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import {
  NAV_FOOTER,
  NAV_GROUPS,
  isGroupFolded,
  parseCollapsedGroups,
  type NavGroupKey,
  type TabKey,
} from "../navigation";
import { safeStorage } from "../safeStorage";
import { formatUnread } from "../chat";
import { useAppData } from "../composables/useAppData";
import { useChat } from "../composables/useChat";
import { useCloud } from "../composables/useCloud";
import { useUiPrefs } from "../composables/useUiPrefs";
import { useFocus } from "../composables/useFocus";
import { formatTimer } from "../focus";

const activeTab = defineModel<TabKey>({ required: true });

const { tasks, activeRecurringCount } = useAppData();
const { isSidebarCollapsed, toggleSidebar } = useUiPrefs();
const { isCloudMode } = useCloud();
const { unreadTotal } = useChat();
const { status: focusStatus, remaining, elapsed } = useFocus();

// 计时中在“专注”页签上显示剩余（或已计）时间。
const focusBadge = computed(() =>
  focusStatus.value === "running" ? formatTimer(remaining.value ?? elapsed.value) : 0
);

const icon = (body: string) =>
  `<svg viewBox="0 0 24 24" aria-hidden="true" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">${body}</svg>`;

const ICONS: Record<TabKey, string> = {
  today: icon('<rect x="4" y="5" width="16" height="15" rx="2.5" /><path d="M4 9.5h16M8.5 3v4M15.5 3v4" /><circle cx="12" cy="14.5" r="2" />'),
  calendar: icon('<rect x="4" y="5" width="16" height="15" rx="2.5" /><path d="M4 9.5h16M8.5 3v4M15.5 3v4" /><path d="M8 13.5h.01M12 13.5h.01M16 13.5h.01M8 17h.01M12 17h.01" stroke-width="2.4" />'),
  tasks: icon('<path d="M6 7h12M6 12h12M6 17h8" />'),
  completed: icon('<path d="M6 12l4 4 8-8" />'),
  recurring: icon('<path d="M4 12a8 8 0 0 1 13.6-5.6" /><path d="M20 6v5h-5" /><path d="M20 12a8 8 0 0 1-13.6 5.6" /><path d="M4 18v-5h5" />'),
  stickies: icon('<path d="M5 4.5h14v9.5l-5 5H5z" /><path d="M14 19v-5h5" /><path d="M8.5 9h7M8.5 12.5h4" />'),
  records: icon('<rect x="5" y="4" width="14" height="16" rx="2" ry="2" /><path d="M8 9h8M8 13h8M8 17h6" />'),
  stats: icon('<path d="M4 20h16" /><path d="M7 16v-5M12 16V7M17 16v-8" />'),
  chat: icon('<path d="M5 5h14a1.5 1.5 0 0 1 1.5 1.5v8A1.5 1.5 0 0 1 19 16h-7l-4.5 3.5V16H5a1.5 1.5 0 0 1-1.5-1.5v-8A1.5 1.5 0 0 1 5 5z" /><path d="M8 9.5h8M8 12.5h5" />'),
  quadrant: icon('<rect x="4" y="4" width="7" height="7" rx="1.5" /><rect x="13" y="4" width="7" height="7" rx="1.5" /><rect x="4" y="13" width="7" height="7" rx="1.5" /><rect x="13" y="13" width="7" height="7" rx="1.5" />'),
  focus: icon('<circle cx="12" cy="13" r="7" /><path d="M12 9.5V13l2.5 1.5" /><path d="M10 3h4M12 3v3" />'),
  workbench: icon('<rect x="4" y="4" width="6.5" height="6.5" rx="1.8" /><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.8" /><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.8" /><path d="M16.75 13.5v6.5M13.5 16.75H20" />'),
  trash: icon('<path d="M4.5 7h15" /><path d="M9.5 7V5h5v2" /><path d="M6.5 7l1 12.5h9l1-12.5" /><path d="M10.5 11v5M13.5 11v5" />'),
};

interface NavTab {
  key: TabKey;
  label: string;
  badge: number | string;
  icon: string;
}

const tabInfo = computed<Record<TabKey, Omit<NavTab, "key" | "icon">>>(() => ({
  today: { label: "今天", badge: 0 },
  calendar: { label: "日历", badge: 0 },
  tasks: { label: "待办事项", badge: tasks.value.length },
  quadrant: { label: "四象限", badge: 0 },
  focus: { label: "专注", badge: focusBadge.value },
  workbench: { label: "工作台", badge: 0 },
  completed: { label: "已办事项", badge: 0 },
  recurring: { label: "循环提醒", badge: activeRecurringCount.value },
  stickies: { label: "便签", badge: 0 },
  records: { label: "提醒记录", badge: 0 },
  chat: { label: "聊天", badge: formatUnread(unreadTotal.value) },
  stats: { label: "统计", badge: 0 },
  trash: { label: "回收站", badge: 0 },
}));

// 聊天依赖云端账号，本地模式不显示入口。
const toTabs = (keys: TabKey[]): NavTab[] =>
  keys
    .filter(key => key !== "chat" || isCloudMode.value)
    .map(key => ({ key, ...tabInfo.value[key], icon: ICONS[key] }));

// 分组折叠状态存在本机（v3.2.6）。
const COLLAPSED_GROUPS_KEY = "sidebarCollapsedGroups";
const collapsedGroups = ref<NavGroupKey[]>(parseCollapsedGroups(safeStorage.getItem(COLLAPSED_GROUPS_KEY)));

const toggleGroup = (key: NavGroupKey) => {
  const next = collapsedGroups.value.includes(key)
    ? collapsedGroups.value.filter(item => item !== key)
    : [...collapsedGroups.value, key];
  collapsedGroups.value = next;
  safeStorage.setItem(COLLAPSED_GROUPS_KEY, next.join(","));
};

// 折叠后的组只把“需要留意”的徽标（聊天未读、计时中的专注）提到组标题上；待办数量等统计不上浮。
const BUBBLE_TABS: TabKey[] = ["chat", "focus"];
const groupBadge = (items: NavTab[]): number | string =>
  BUBBLE_TABS.map(key => items.find(item => item.key === key)?.badge).find(Boolean) ?? 0;

const groups = computed(() =>
  NAV_GROUPS.map(group => {
    const items = toTabs(group.tabs);
    // 收起侧边栏时只显示图标，组一律展开，避免找不到入口。
    const folded = !isSidebarCollapsed.value && isGroupFolded(group.key, collapsedGroups.value, activeTab.value);
    return {
      key: group.key,
      label: group.label,
      tabs: items,
      folded,
      locked: items.some(item => item.key === activeTab.value),
      badge: groupBadge(items),
    };
  }).filter(group => group.tabs.length > 0)
);

const footer = computed(() => toTabs(NAV_FOOTER));
</script>
