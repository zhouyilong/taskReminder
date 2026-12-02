<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">账号管理</h1>
        <p class="page-subtitle">不开放自助注册，由管理员创建账号并分配角色。</p>
      </div>
      <button v-if="auth.can(PERM.usersManage)" class="btn btn-primary" type="button" @click="openCreate">新建账号</button>
    </div>

    <section class="card card-body">
      <div class="toolbar">
        <input v-model="filters.q" class="input search" placeholder="搜索用户名或昵称" />
        <select v-model="filters.role" class="select">
          <option value="">全部角色</option>
          <option v-for="role in roles" :key="role.key" :value="role.key">{{ role.name }}</option>
        </select>
        <select v-model="filters.status" class="select">
          <option value="">全部状态</option>
          <option value="enabled">已启用</option>
          <option value="disabled">已禁用</option>
        </select>
        <span class="spacer" />
        <button class="btn" type="button" :disabled="loading" @click="reload">刷新</button>
      </div>

      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>账号</th>
              <th>角色</th>
              <th>状态</th>
              <th>最近登录</th>
              <th>在线设备</th>
              <th>数据（待办 / 循环 / 记录）</th>
              <th class="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="!items.length">
              <td colspan="7" class="table-empty">{{ loading ? "加载中…" : "没有符合条件的账号" }}</td>
            </tr>
            <tr v-for="user in items" :key="user.id">
              <td>
                <RouterLink :to="{ name: 'user-detail', params: { id: user.id } }" class="cell-title">{{ user.username }}</RouterLink>
                <span v-if="user.id === auth.user.value?.id" class="chip is-primary" style="margin-left: 6px">我</span>
                <div class="cell-muted">{{ user.nickname || "—" }}</div>
              </td>
              <td><span class="chip" :class="roleChip(user.roleKey)">{{ user.roleName || user.roleKey }}</span></td>
              <td>
                <span class="chip" :class="user.enabled ? 'is-success' : 'is-danger'">{{ user.enabled ? "启用" : "禁用" }}</span>
                <span v-if="user.mustChangePassword" class="chip is-warning" style="margin-left: 4px">待改密</span>
              </td>
              <td class="cell-time" :title="formatDateTime(user.lastLoginAt)">{{ formatRelative(user.lastLoginAt) }}</td>
              <td>{{ user.activeSessionCount }}</td>
              <td class="muted">{{ user.taskCount }} / {{ user.recurringCount }} / {{ user.recordCount }}</td>
              <td class="col-actions">
                <div class="btn-group" style="justify-content: flex-end">
                  <RouterLink
                    v-if="auth.can(PERM.dataView)"
                    class="btn btn-sm"
                    :to="{ name: 'data', query: { user: user.id } }"
                  >
                    数据
                  </RouterLink>
                  <template v-if="auth.can(PERM.usersManage) && canManage(user)">
                    <button class="btn btn-sm" type="button" @click="openEdit(user)">编辑</button>
                    <button v-if="user.id !== auth.user.value?.id" class="btn btn-sm" type="button" @click="openReset(user)">
                      重置密码
                    </button>
                  </template>
                  <button
                    v-if="auth.can(PERM.usersDelete) && canManage(user) && user.id !== auth.user.value?.id"
                    class="btn btn-sm btn-danger"
                    type="button"
                    @click="remove(user)"
                  >
                    删除
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />
    </section>

    <UserFormModal
      :open="formOpen"
      :user="editing"
      :roles="grantableRoles"
      @close="formOpen = false"
      @saved="onSaved"
    />
    <ResetPasswordModal :user="resetting" @close="resetting = null" @saved="reload" />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useRoute } from "vue-router";
import Pagination from "../components/Pagination.vue";
import UserFormModal from "../components/UserFormModal.vue";
import ResetPasswordModal from "../components/ResetPasswordModal.vue";
import { rolesApi, usersApi } from "../api/endpoints";
import { useAuth } from "../composables/useAuth";
import { useConfirm } from "../composables/useConfirm";
import { usePagedList } from "../composables/usePagedList";
import { useToast } from "../composables/useToast";
import type { AdminUserSummary, RoleSummary } from "../types";
import { formatDateTime, formatRelative } from "../utils/format";
import { isSubset, PERM } from "../utils/permissions";

const auth = useAuth();
const toast = useToast();
const { confirm } = useConfirm();
const roles = ref<RoleSummary[]>([]);
const formOpen = ref(false);
const editing = ref<AdminUserSummary | null>(null);
const resetting = ref<AdminUserSummary | null>(null);

const route = useRoute();
const { filters, items, total, page, pageSize, loading, reload } = usePagedList(usersApi.list, {
  q: "",
  role: typeof route.query.role === "string" ? route.query.role : "",
  status: ""
});

const myPermissions = computed(() => auth.user.value?.permissions ?? []);
const rolePermissions = (key: string) => roles.value.find((role) => role.key === key)?.permissions ?? [];
const grantableRoles = computed(() => roles.value.filter((role) => isSubset(role.permissions, myPermissions.value)));

/** 只能管理权限不超过自己的账号（与服务端规则一致）。 */
function canManage(user: AdminUserSummary) {
  return user.id === auth.user.value?.id || isSubset(rolePermissions(user.roleKey), myPermissions.value);
}

function roleChip(key: string) {
  if (key === "admin") return "is-violet";
  if (key === "user") return "";
  return "is-primary";
}

function openCreate() {
  editing.value = null;
  formOpen.value = true;
}

function openEdit(user: AdminUserSummary) {
  editing.value = user;
  formOpen.value = true;
}

function openReset(user: AdminUserSummary) {
  resetting.value = user;
}

function onSaved() {
  formOpen.value = false;
  void reload();
  void loadRoles();
}

async function remove(user: AdminUserSummary) {
  const ok = await confirm({
    title: "删除账号",
    message: `将永久删除账号「${user.username}」及其名下全部待办、便签、循环提醒与提醒记录，并下线其全部设备。此操作不可恢复。`,
    confirmText: "永久删除",
    danger: true,
    requireText: user.username
  });
  if (!ok) return;
  try {
    await usersApi.remove(user.id);
    toast.success(`已删除账号 ${user.username}`);
    await reload();
  } catch (error) {
    toast.error(error);
  }
}

async function loadRoles() {
  try {
    roles.value = await rolesApi.list();
  } catch (error) {
    toast.error(error);
  }
}

onMounted(() => {
  void loadRoles();
  void reload();
});
</script>
