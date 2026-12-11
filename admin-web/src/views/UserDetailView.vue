<template>
  <div>
    <div class="page-header">
      <div>
        <RouterLink :to="{ name: 'users' }" class="muted">← 返回账号列表</RouterLink>
        <h1 class="page-title" style="margin-top: 6px">
          {{ user?.username ?? "账号详情" }}
          <span v-if="user" class="chip" :class="user.enabled ? 'is-success' : 'is-danger'">{{ user.enabled ? "启用" : "禁用" }}</span>
        </h1>
        <p v-if="user" class="page-subtitle">{{ user.nickname || "未设置昵称" }} · {{ user.roleName || user.roleKey }}</p>
      </div>
      <div v-if="user" class="btn-group">
        <RouterLink v-if="auth.can(PERM.dataView)" class="btn" :to="{ name: 'data', query: { user: user.id } }">查看数据</RouterLink>
      </div>
    </div>

    <div v-if="user" class="detail-grid">
      <section class="card card-body">
        <h2 class="card-title">基本信息</h2>
        <dl class="kv">
          <dt>账号 ID</dt>
          <dd class="mono">{{ user.id }}</dd>
          <dt>角色</dt>
          <dd>{{ user.roleName }}（{{ user.roleKey }}）</dd>
          <dt>创建时间</dt>
          <dd>{{ formatDateTime(user.createdAt) }}</dd>
          <dt>最近登录</dt>
          <dd>{{ formatDateTime(user.lastLoginAt) }}</dd>
          <dt>首次改密</dt>
          <dd>{{ user.mustChangePassword ? "待修改" : "无需" }}</dd>
        </dl>
      </section>
      <section v-if="summary" class="card card-body">
        <h2 class="card-title">数据概况</h2>
        <dl class="kv">
          <dt>待办与便签</dt>
          <dd>{{ summary.taskCount }}（已完成 {{ summary.completedTaskCount }}）</dd>
          <dt>循环提醒</dt>
          <dd>{{ summary.recurringCount }}（已暂停 {{ summary.pausedRecurringCount }}）</dd>
          <dt>提醒记录</dt>
          <dd>{{ summary.recordCount }}</dd>
          <dt>回收站</dt>
          <dd>{{ summary.trashTaskCount + summary.trashRecurringCount + summary.trashRecordCount }} 条</dd>
          <dt>最近更新</dt>
          <dd>{{ formatBusinessTime(summary.lastUpdatedAt) }}</dd>
          <dt>同步序列号</dt>
          <dd class="mono">{{ summary.syncSeq }}</dd>
          <dt>物品收纳</dt>
          <dd>
            <span v-if="!summary.inventoryFamilies?.length" class="faint">未加入家庭</span>
            <span v-for="family in summary.inventoryFamilies ?? []" :key="family.spaceId" class="chip">
              {{ family.name }} · {{ family.role === "owner" ? "管理员" : "成员" }} · {{ family.memberCount }} 人
            </span>
          </dd>
        </dl>
      </section>
      <section v-else class="card card-body">
        <h2 class="card-title">数据概况</h2>
        <dl class="kv">
          <dt>待办与便签</dt>
          <dd>{{ user.taskCount }}</dd>
          <dt>循环提醒</dt>
          <dd>{{ user.recurringCount }}</dd>
          <dt>提醒记录</dt>
          <dd>{{ user.recordCount }}</dd>
        </dl>
      </section>
    </div>

    <section v-if="user && auth.can(PERM.sessionsManage)" class="card card-body" style="margin-top: 14px">
      <div class="toolbar">
        <h2 class="card-title" style="margin: 0">登录设备</h2>
        <span class="spacer" />
        <button class="btn btn-sm btn-danger" type="button" :disabled="!sessions.length" @click="revokeAll">全部下线</button>
      </div>
      <SessionList :sessions="sessions" :loading="sessionsLoading" @revoke="revoke" />
    </section>

    <section v-if="user && auth.can(PERM.auditView)" class="card card-body" style="margin-top: 14px">
      <div class="toolbar">
        <h2 class="card-title" style="margin: 0">与该账号相关的最近操作</h2>
        <span class="spacer" />
        <RouterLink :to="{ name: 'audit', query: { targetUserId: user.id } }">查看全部 →</RouterLink>
      </div>
      <AuditTable :items="logs" :loading="logsLoading" compact />
    </section>
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { useRoute } from "vue-router";
import AuditTable from "../components/AuditTable.vue";
import SessionList from "../components/SessionList.vue";
import { consoleApi, dataApi, usersApi } from "../api/endpoints";
import { useAuth } from "../composables/useAuth";
import { useConfirm } from "../composables/useConfirm";
import { useToast } from "../composables/useToast";
import type { AdminUserSummary, AuditLogEntry, SessionInfo, UserDataSummary } from "../types";
import { formatBusinessTime, formatDateTime } from "../utils/format";
import { PERM } from "../utils/permissions";

const route = useRoute();
const auth = useAuth();
const toast = useToast();
const { confirm } = useConfirm();
const user = ref<AdminUserSummary | null>(null);
const summary = ref<UserDataSummary | null>(null);
const sessions = ref<SessionInfo[]>([]);
const sessionsLoading = ref(false);
const logs = ref<AuditLogEntry[]>([]);
const logsLoading = ref(false);

const userId = () => String(route.params.id);

async function loadSessions() {
  sessionsLoading.value = true;
  try {
    sessions.value = await usersApi.sessions(userId());
  } catch (error) {
    toast.error(error);
  } finally {
    sessionsLoading.value = false;
  }
}

async function load() {
  try {
    user.value = await usersApi.get(userId());
  } catch (error) {
    toast.error(error);
    return;
  }
  if (auth.can(PERM.dataView)) {
    dataApi.summary(userId()).then((value) => (summary.value = value)).catch(() => (summary.value = null));
  }
  if (auth.can(PERM.sessionsManage)) void loadSessions();
  if (auth.can(PERM.auditView)) {
    logsLoading.value = true;
    consoleApi
      .auditLogs({ targetUserId: userId(), page: 1, pageSize: 20 })
      .then((result) => (logs.value = result.items))
      .catch((error) => toast.error(error))
      .finally(() => (logsLoading.value = false));
  }
}

async function revoke(session: SessionInfo) {
  const ok = await confirm({ title: "下线设备", message: `确定下线「${session.deviceName || session.deviceId}」？该设备需要重新登录。`, danger: true, confirmText: "下线" });
  if (!ok) return;
  try {
    await usersApi.revokeSession(userId(), session.id);
    toast.success("设备已下线");
    await loadSessions();
  } catch (error) {
    toast.error(error);
  }
}

async function revokeAll() {
  const ok = await confirm({ title: "全部下线", message: "确定下线该账号的全部设备？所有设备都需要重新登录。", danger: true, confirmText: "全部下线" });
  if (!ok) return;
  try {
    const { revoked } = await usersApi.revokeAllSessions(userId());
    toast.success(`已下线 ${revoked} 台设备`);
    await loadSessions();
  } catch (error) {
    toast.error(error);
  }
}

watch(() => route.params.id, () => route.name === "user-detail" && void load());
onMounted(load);
</script>

<style scoped>
.detail-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 14px;
}

.page-title {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
