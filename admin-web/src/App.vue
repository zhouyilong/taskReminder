<template>
  <RouterView v-if="bare" />
  <div v-else class="shell" :class="{ 'is-collapsed': collapsed, 'is-nav-open': navOpen }">
    <aside class="sidebar">
      <div class="brand">
        <span class="brand-mark"><Icon name="check" :size="18" /></span>
        <span class="brand-text">任务提醒<small>管理后台</small></span>
      </div>
      <nav class="nav">
        <RouterLink
          v-for="item in navItems"
          :key="item.name"
          :to="{ name: item.name }"
          class="nav-item"
          :class="{ 'is-active': isActive(item.name) }"
          :title="item.label"
          @click="navOpen = false"
        >
          <span class="nav-icon"><Icon :name="item.icon" /></span>
          <span class="nav-label">{{ item.label }}</span>
        </RouterLink>
      </nav>
      <button class="nav-item collapse-toggle" type="button" @click="toggleCollapsed">
        <span class="nav-icon"><Icon :name="collapsed ? 'expand' : 'collapse'" /></span>
        <span class="nav-label">收起菜单</span>
      </button>
    </aside>
    <div class="nav-mask" @click="navOpen = false" />

    <div class="main">
      <header class="topbar">
        <button class="btn btn-ghost btn-icon nav-trigger" type="button" aria-label="菜单" @click="navOpen = !navOpen"><Icon name="menu" /></button>
        <div class="topbar-title">{{ route.meta.title }}</div>
        <div class="topbar-actions">
          <button class="btn btn-ghost btn-sm" type="button" :title="`主题：${themeLabel}`" @click="cycle">
            <Icon :name="themeIcon" :size="16" /> <span class="hide-narrow">{{ themeLabel }}</span>
          </button>
          <RouterLink :to="{ name: 'profile' }" class="account">
            <span class="avatar">{{ initial }}</span>
            <span class="account-text hide-narrow">
              <span class="account-name">{{ user?.nickname || user?.username }}</span>
              <span class="account-role">{{ user?.roleName }}</span>
            </span>
          </RouterLink>
          <button class="btn btn-sm" type="button" title="退出登录" @click="signOut">
            <Icon name="logout" :size="15" /><span class="hide-narrow">退出</span>
          </button>
        </div>
      </header>
      <main class="content">
        <RouterView />
      </main>
    </div>
  </div>
  <ConfirmHost />
  <ToastHost />
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import ConfirmHost from "./components/ConfirmHost.vue";
import Icon from "./components/Icon.vue";
import ToastHost from "./components/ToastHost.vue";
import { useAuth } from "./composables/useAuth";
import { useTheme } from "./composables/useTheme";
import { useToast } from "./composables/useToast";
import { NAV_ITEMS } from "./navigation";
import { safeLocalStorage } from "./utils/device";

const COLLAPSED_KEY = "taskReminderAdmin.sidebarCollapsed";

const route = useRoute();
const router = useRouter();
const auth = useAuth();
const toast = useToast();
const { mode, cycle } = useTheme();
const user = auth.user;

const collapsed = ref(safeLocalStorage()?.getItem(COLLAPSED_KEY) === "1");
const navOpen = ref(false);

const bare = computed(() => Boolean(route.meta.public) || route.name === "change-password" || !auth.loggedIn.value);
const navItems = computed(() => NAV_ITEMS.filter((item) => auth.can(item.permission)));
const initial = computed(() => (user.value?.nickname || user.value?.username || "?").slice(0, 1).toUpperCase());
const themeLabel = computed(() => ({ system: "跟随系统", light: "浅色", dark: "深色" })[mode.value]);
const themeIcon = computed(() => ({ system: "system", light: "sun", dark: "moon" })[mode.value]);

function isActive(name: string) {
  return route.name === name || (name === "users" && route.name === "user-detail");
}

function toggleCollapsed() {
  collapsed.value = !collapsed.value;
  safeLocalStorage()?.setItem(COLLAPSED_KEY, collapsed.value ? "1" : "0");
}

async function signOut() {
  await auth.logout();
  await router.replace({ name: "login" });
}

auth.onUnauthorized(() => {
  toast.info("登录已失效，请重新登录");
  void router.replace({ name: "login", query: { redirect: route.fullPath } });
});
</script>

<style scoped>
.shell {
  --sidebar-width: 216px;
  display: flex;
  min-height: 100vh;
}

.shell.is-collapsed {
  --sidebar-width: 64px;
}

.sidebar {
  position: sticky;
  top: 0;
  display: flex;
  flex-direction: column;
  flex: 0 0 var(--sidebar-width);
  width: var(--sidebar-width);
  height: 100vh;
  min-height: 100%;
  padding: 14px 10px;
  background: var(--bg-base);
  border-right: 1px solid var(--border);
  transition: width 0.18s, flex-basis 0.18s;
  overflow: hidden;
}

.brand {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 4px 6px 18px;
  white-space: nowrap;
}

.brand-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 32px;
  height: 32px;
  border-radius: 10px;
  background: var(--primary-gradient);
  color: var(--text-on-primary);
  font-weight: var(--weight-bold);
}

.brand-text {
  display: flex;
  flex-direction: column;
  color: var(--text-title);
  font-weight: var(--weight-bold);
  line-height: 1.2;
}

.brand-text small {
  color: var(--text-faint);
  font-size: var(--font-meta);
  font-weight: var(--weight-regular);
}

.nav {
  display: flex;
  flex-direction: column;
  gap: 2px;
  flex: 1;
}

.nav-item {
  display: flex;
  align-items: center;
  gap: 10px;
  height: 36px;
  padding: 0 10px;
  border: none;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  font-weight: var(--weight-semibold);
  text-decoration: none;
  white-space: nowrap;
  cursor: pointer;
}

.nav-item:hover {
  background: var(--bg-hover);
  color: var(--text-base);
  text-decoration: none;
}

.nav-item.is-active {
  background: var(--primary-soft);
  color: var(--primary-text);
}

.nav-icon {
  display: inline-flex;
  justify-content: center;
  flex: 0 0 22px;
}

.is-collapsed .nav-label,
.is-collapsed .brand-text {
  display: none;
}

.collapse-toggle {
  margin-top: 8px;
}

.main {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-width: 0;
}

.topbar {
  position: sticky;
  top: 0;
  z-index: 10;
  display: flex;
  align-items: center;
  gap: 12px;
  height: 56px;
  padding: 0 20px;
  background: var(--bg-base);
  border-bottom: 1px solid var(--border);
}

.topbar-title {
  color: var(--text-title);
  font-weight: var(--weight-bold);
}

.topbar-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-left: auto;
}

.account {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 4px 8px;
  border-radius: var(--radius-xs);
  color: var(--text-base);
}

.account:hover {
  background: var(--bg-hover);
  text-decoration: none;
}

.avatar {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 28px;
  height: 28px;
  border-radius: 50%;
  background: var(--primary-soft);
  color: var(--primary-text);
  font-weight: var(--weight-bold);
}

.account-text {
  display: flex;
  flex-direction: column;
  line-height: 1.2;
}

.account-name {
  font-weight: var(--weight-semibold);
}

.account-role {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.content {
  flex: 1;
  padding: 22px 24px 40px;
  min-width: 0;
}

.nav-trigger,
.nav-mask {
  display: none;
}

@media (max-width: 980px) {
  .sidebar {
    position: fixed;
    left: 0;
    z-index: 40;
    width: 216px;
    transform: translateX(-100%);
    transition: transform 0.2s;
    box-shadow: var(--shadow-float);
  }

  .is-collapsed .nav-label,
  .is-collapsed .brand-text {
    display: initial;
  }

  .is-nav-open .sidebar {
    transform: none;
  }

  .is-nav-open .nav-mask {
    display: block;
    position: fixed;
    inset: 0;
    z-index: 30;
    background: var(--bg-overlay);
  }

  .collapse-toggle {
    display: none;
  }

  .nav-trigger {
    display: inline-flex;
  }

  .content {
    padding: 16px 14px 32px;
  }

  .topbar {
    padding: 0 12px;
  }
}

@media (max-width: 600px) {
  .hide-narrow {
    display: none;
  }
}
</style>
