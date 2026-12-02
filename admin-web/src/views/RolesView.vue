<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">角色管理</h1>
        <p class="page-subtitle">角色是权限点的组合；系统角色「超级管理员」「普通用户」不可修改。</p>
      </div>
      <button v-if="canManage" class="btn btn-primary" type="button" @click="openCreate">新建角色</button>
    </div>

    <section class="card card-body">
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>角色</th>
              <th>类型</th>
              <th>权限</th>
              <th>账号数</th>
              <th>更新时间</th>
              <th class="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="!roles.length">
              <td colspan="6" class="table-empty">{{ loading ? "加载中…" : "暂无角色" }}</td>
            </tr>
            <tr v-for="role in roles" :key="role.key">
              <td>
                <div class="cell-title">{{ role.name }}</div>
                <div class="cell-muted"><code>{{ role.key }}</code> {{ role.description }}</div>
              </td>
              <td><span class="chip" :class="role.isSystem ? 'is-violet' : 'is-primary'">{{ role.isSystem ? "系统" : "自定义" }}</span></td>
              <td>
                <div class="chips">
                  <span v-if="role.key === 'admin'" class="chip is-violet">全部权限</span>
                  <span v-else-if="!role.permissions.length" class="faint">无后台权限</span>
                  <template v-else>
                    <span v-for="perm in role.permissions" :key="perm" class="chip">{{ permName(perm) }}</span>
                  </template>
                </div>
              </td>
              <td>
                <RouterLink :to="{ name: 'users', query: { role: role.key } }">{{ role.userCount }}</RouterLink>
              </td>
              <td class="cell-time">{{ formatDateTime(role.updatedAt) }}</td>
              <td class="col-actions">
                <div v-if="canManage && !role.isSystem && editable(role)" class="btn-group" style="justify-content: flex-end">
                  <button class="btn btn-sm" type="button" @click="openEdit(role)">编辑</button>
                  <button class="btn btn-sm btn-danger" type="button" @click="remove(role)">删除</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <Modal :open="formOpen" :title="editing ? `编辑角色 · ${editing.name}` : '新建角色'" size="lg" @close="formOpen = false">
      <form id="role-form" class="stack" @submit.prevent="submit">
        <div class="form-grid">
          <label class="field">
            <span class="field-label">角色标识</span>
            <input v-model="draft.key" class="input mono" :disabled="Boolean(editing)" placeholder="如 support" required />
            <span class="field-hint">创建后不可修改；小写字母开头，可含数字、_、-</span>
          </label>
          <label class="field">
            <span class="field-label">角色名称</span>
            <input v-model="draft.name" class="input" maxlength="64" required />
          </label>
          <label class="field span-2">
            <span class="field-label">说明</span>
            <input v-model="draft.description" class="input" maxlength="255" />
          </label>
        </div>
        <div>
          <div class="field-label" style="margin-bottom: 8px">权限点（勾选后自动补齐依赖的权限）</div>
          <PermissionMatrix v-model="draft.permissions" :definitions="definitions" :grantable="myPermissions" />
        </div>
        <p v-if="error" class="notice is-danger">{{ error }}</p>
      </form>
      <template #footer>
        <button class="btn" type="button" @click="formOpen = false">取消</button>
        <button class="btn btn-primary" type="submit" form="role-form" :disabled="saving">保存</button>
      </template>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import Modal from "../components/Modal.vue";
import PermissionMatrix from "../components/PermissionMatrix.vue";
import { consoleApi, rolesApi } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useAuth } from "../composables/useAuth";
import { useConfirm } from "../composables/useConfirm";
import { useToast } from "../composables/useToast";
import type { PermissionInfo, RoleSummary } from "../types";
import { formatDateTime } from "../utils/format";
import { isSubset, PERM, validateRoleKey } from "../utils/permissions";

const auth = useAuth();
const toast = useToast();
const { confirm } = useConfirm();
const roles = ref<RoleSummary[]>([]);
const definitions = ref<PermissionInfo[]>([]);
const loading = ref(false);
const formOpen = ref(false);
const editing = ref<RoleSummary | null>(null);
const saving = ref(false);
const error = ref("");
const draft = reactive({ key: "", name: "", description: "", permissions: [] as string[] });

const canManage = computed(() => auth.can(PERM.rolesManage));
const myPermissions = computed(() => auth.user.value?.permissions ?? []);

const permName = (key: string) => definitions.value.find((d) => d.key === key)?.name ?? key;
const editable = (role: RoleSummary) => isSubset(role.permissions, myPermissions.value);

async function load() {
  loading.value = true;
  try {
    [roles.value, definitions.value] = await Promise.all([rolesApi.list(), consoleApi.permissions()]);
  } catch (e) {
    toast.error(e);
  } finally {
    loading.value = false;
  }
}

function openCreate() {
  editing.value = null;
  Object.assign(draft, { key: "", name: "", description: "", permissions: [PERM.consoleAccess] });
  error.value = "";
  formOpen.value = true;
}

function openEdit(role: RoleSummary) {
  editing.value = role;
  Object.assign(draft, { key: role.key, name: role.name, description: role.description, permissions: [...role.permissions] });
  error.value = "";
  formOpen.value = true;
}

async function submit() {
  error.value = "";
  if (!editing.value) {
    const invalid = validateRoleKey(draft.key);
    if (invalid) {
      error.value = invalid;
      return;
    }
  }
  saving.value = true;
  try {
    if (editing.value) {
      await rolesApi.update(editing.value.key, {
        name: draft.name,
        description: draft.description,
        permissions: draft.permissions
      });
      toast.success("角色已更新，权限立即生效");
    } else {
      await rolesApi.create({ ...draft, key: draft.key.trim() });
      toast.success("角色已创建");
    }
    formOpen.value = false;
    await load();
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    saving.value = false;
  }
}

async function remove(role: RoleSummary) {
  if (role.userCount > 0) {
    toast.info(`仍有 ${role.userCount} 个账号使用该角色，请先在账号管理中改派`);
    return;
  }
  const ok = await confirm({ title: "删除角色", message: `确定删除角色「${role.name}」？`, danger: true, confirmText: "删除" });
  if (!ok) return;
  try {
    await rolesApi.remove(role.key);
    toast.success("角色已删除");
    await load();
  } catch (e) {
    toast.error(e);
  }
}

onMounted(load);
</script>
