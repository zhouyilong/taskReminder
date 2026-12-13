<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">你好，{{ auth.user.value?.nickname || auth.user.value?.username }}</h1>
        <p class="page-subtitle">当前角色：{{ auth.user.value?.roleName }}</p>
      </div>
      <button class="btn" type="button" :disabled="loading" @click="load">刷新</button>
    </div>

    <p v-if="overview && !overview.dataAccessEnabled" class="notice" style="margin-bottom: 16px">
      服务端已关闭后台业务数据访问（ADMIN_DATA_ACCESS_ENABLED=false），数据维护功能不可用。
    </p>

    <div v-if="overview" class="stat-grid">
      <div class="card stat">
        <span class="stat-label">账号</span>
        <span class="stat-value">{{ overview.userCount }}</span>
        <span class="stat-meta">启用 {{ overview.enabledUserCount }} · 禁用 {{ overview.disabledUserCount }} · 超级管理员 {{ overview.adminCount }}</span>
      </div>
      <div class="card stat">
        <span class="stat-label">7 日活跃账号</span>
        <span class="stat-value">{{ overview.activeUsers7d }}</span>
        <span class="stat-meta">在线设备 {{ overview.onlineSessionCount }}</span>
      </div>
      <div class="card stat">
        <span class="stat-label">待办与便签</span>
        <span class="stat-value">{{ overview.taskCount }}</span>
        <span class="stat-meta">不含回收站</span>
      </div>
      <div class="card stat">
        <span class="stat-label">循环提醒</span>
        <span class="stat-value">{{ overview.recurringCount }}</span>
        <span class="stat-meta">提醒记录 {{ overview.recordCount }}</span>
      </div>
      <div v-if="overview.inventory" class="card stat">
        <span class="stat-label">物品收纳</span>
        <span class="stat-value">{{ overview.inventory.items }}</span>
        <span class="stat-meta">
          家庭 {{ overview.inventory.familySpaces }} · 个人空间 {{ overview.inventory.personalSpaces }} · 照片 {{ overview.inventory.photoFiles }} 张（{{ formatBytes(overview.inventory.photoBytes) }}）
        </span>
      </div>
      <div v-if="overview.reading" class="card stat">
        <span class="stat-label">阅读成长</span>
        <span class="stat-value">{{ overview.reading.logs }}</span>
        <span class="stat-meta">
          阅读记录 · 读者 {{ overview.reading.readers }}（代管 {{ overview.reading.managedReaders }}）· 计划 {{ overview.reading.plans }} · 封面 {{ overview.reading.coverFiles }} 张（{{ formatBytes(overview.reading.coverBytes) }}）
        </span>
      </div>
    </div>

    <div v-if="overview" class="overview-grid">
      <section class="card card-body">
        <h2 class="card-title">服务信息</h2>
        <dl class="kv">
          <dt>服务版本</dt>
          <dd>{{ overview.serverVersion }}</dd>
          <dt>同步协议</dt>
          <dd>{{ overview.schemaVersion }}</dd>
          <dt>运行时长</dt>
          <dd>{{ formatDuration(overview.uptimeSeconds) }}（{{ formatDateTime(overview.startedAt) }} 启动）</dd>
          <dt>业务时区</dt>
          <dd>{{ overview.businessTimezone }}</dd>
          <dt>数据访问</dt>
          <dd>
            <span class="chip" :class="overview.dataAccessEnabled ? 'is-success' : 'is-warning'">
              {{ overview.dataAccessEnabled ? "已开启" : "已关闭" }}
            </span>
          </dd>
          <dt>接口地址</dt>
          <dd class="mono">{{ apiBase }}</dd>
        </dl>
      </section>
      <section class="card card-body">
        <h2 class="card-title">最新已发布版本</h2>
        <p v-if="!overview.latestReleases.length" class="faint">暂无已发布的更新包</p>
        <ul v-else class="release-list">
          <li v-for="release in overview.latestReleases" :key="release.platform">
            <span class="chip is-primary">v{{ release.version }}</span>
            <span class="mono muted">{{ release.platform }}</span>
            <span class="cell-time">{{ formatDateTime(release.publishedAt) }}</span>
          </li>
        </ul>
        <RouterLink v-if="auth.can(PERM.releasesManage)" :to="{ name: 'releases' }">管理更新包 →</RouterLink>
      </section>
      <section class="card card-body">
        <h2 class="card-title">我的权限</h2>
        <div class="chips">
          <span v-for="perm in permissionNames" :key="perm" class="chip">{{ perm }}</span>
        </div>
      </section>
    </div>
    <p v-else-if="loading" class="faint">加载中…</p>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { consoleApi } from "../api/endpoints";
import { API_BASE } from "../api/client";
import { useAuth } from "../composables/useAuth";
import { useToast } from "../composables/useToast";
import type { AdminOverview, PermissionInfo } from "../types";
import { formatBytes, formatDateTime, formatDuration } from "../utils/format";
import { PERM } from "../utils/permissions";

const auth = useAuth();
const toast = useToast();
const overview = ref<AdminOverview | null>(null);
const definitions = ref<PermissionInfo[]>([]);
const loading = ref(false);
const apiBase = API_BASE;

const permissionNames = computed(() =>
  (auth.user.value?.permissions ?? []).map((key) => definitions.value.find((d) => d.key === key)?.name ?? key)
);

async function load() {
  loading.value = true;
  try {
    const [data, defs] = await Promise.all([consoleApi.overview(), consoleApi.permissions()]);
    overview.value = data;
    definitions.value = defs;
  } catch (error) {
    toast.error(error);
  } finally {
    loading.value = false;
  }
}

onMounted(load);
</script>

<style scoped>
.stat-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
  gap: 14px;
  margin-bottom: 16px;
}

.stat {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 16px 18px;
}

.stat-label {
  color: var(--text-muted);
  font-size: var(--font-meta);
  font-weight: var(--weight-semibold);
}

.stat-value {
  color: var(--text-title);
  font-size: 28px;
  font-weight: var(--weight-bold);
  line-height: 1.2;
}

.stat-meta {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.overview-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 14px;
}

.release-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  margin: 0 0 12px;
  padding: 0;
  list-style: none;
}

.release-list li {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}
</style>
