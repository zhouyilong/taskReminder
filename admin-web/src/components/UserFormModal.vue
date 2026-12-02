<template>
  <Modal :open="open" :title="user ? `编辑账号 · ${user.username}` : '新建账号'" @close="emit('close')">
    <form id="user-form" class="form-grid" @submit.prevent="submit">
      <label class="field">
        <span class="field-label">用户名</span>
        <input
          v-model="draft.username"
          class="input"
          :disabled="Boolean(user)"
          placeholder="2-64 位字母、数字、_ - ."
          autocomplete="off"
          required
        />
      </label>
      <label class="field">
        <span class="field-label">昵称</span>
        <input v-model="draft.nickname" class="input" maxlength="64" autocomplete="off" />
      </label>
      <label class="field">
        <span class="field-label">角色</span>
        <select v-model="draft.roleKey" class="select" :disabled="isSelf">
          <option v-if="user && !roles.some((r) => r.key === user!.roleKey)" :value="user.roleKey">
            {{ user.roleName || user.roleKey }}
          </option>
          <option v-for="role in roles" :key="role.key" :value="role.key">{{ role.name }}（{{ role.key }}）</option>
        </select>
        <span v-if="isSelf" class="field-hint">不能修改自己的角色</span>
        <span v-else class="field-hint">只能分配不超过你自身权限的角色</span>
      </label>
      <label v-if="user" class="field">
        <span class="field-label">状态</span>
        <select v-model="draft.enabled" class="select" :disabled="isSelf">
          <option :value="true">启用</option>
          <option :value="false">禁用（立即下线全部设备）</option>
        </select>
      </label>
      <template v-if="!user">
        <label class="field span-2">
          <span class="field-label">初始密码</span>
          <span class="input-row">
            <input v-model="draft.password" class="input mono" minlength="6" maxlength="128" autocomplete="new-password" required />
            <button class="btn" type="button" @click="generate">随机生成</button>
            <button class="btn" type="button" :disabled="!draft.password" @click="copy">复制</button>
          </span>
        </label>
        <label class="check span-2">
          <input v-model="draft.mustChangePassword" type="checkbox" />
          首次登录要求修改密码
        </label>
      </template>
    </form>
    <p v-if="error" class="notice is-danger" style="margin-top: 14px">{{ error }}</p>
    <template #footer>
      <button class="btn" type="button" @click="emit('close')">取消</button>
      <button class="btn btn-primary" type="submit" form="user-form" :disabled="saving">{{ saving ? "保存中…" : "保存" }}</button>
    </template>
  </Modal>
</template>

<script setup lang="ts">
import { computed, reactive, ref, watch } from "vue";
import Modal from "./Modal.vue";
import { usersApi } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useAuth } from "../composables/useAuth";
import { useToast } from "../composables/useToast";
import type { AdminUserSummary, RoleSummary } from "../types";
import { generatePassword } from "../utils/device";

const props = defineProps<{ open: boolean; user: AdminUserSummary | null; roles: RoleSummary[] }>();
const emit = defineEmits<{ close: []; saved: [AdminUserSummary] }>();

const auth = useAuth();
const toast = useToast();
const saving = ref(false);
const error = ref("");
const draft = reactive({
  username: "",
  nickname: "",
  roleKey: "user",
  enabled: true,
  password: "",
  mustChangePassword: true
});

const isSelf = computed(() => props.user?.id === auth.user.value?.id);

watch(
  () => props.open,
  (open) => {
    if (!open) return;
    error.value = "";
    draft.username = props.user?.username ?? "";
    draft.nickname = props.user?.nickname ?? "";
    draft.roleKey = props.user?.roleKey ?? "user";
    draft.enabled = props.user?.enabled ?? true;
    draft.password = props.user ? "" : generatePassword(16);
    draft.mustChangePassword = true;
  }
);

function generate() {
  draft.password = generatePassword(16);
}

async function copy() {
  try {
    await navigator.clipboard.writeText(draft.password);
    toast.success("已复制密码");
  } catch {
    toast.info("浏览器不允许访问剪贴板，请手动复制");
  }
}

async function submit() {
  error.value = "";
  saving.value = true;
  try {
    let saved: AdminUserSummary;
    if (props.user) {
      const body: { nickname?: string; roleKey?: string; enabled?: boolean } = {};
      if (draft.nickname !== props.user.nickname) body.nickname = draft.nickname;
      if (draft.roleKey !== props.user.roleKey) body.roleKey = draft.roleKey;
      if (draft.enabled !== props.user.enabled) body.enabled = draft.enabled;
      saved = await usersApi.update(props.user.id, body);
      toast.success("账号已更新");
    } else {
      saved = await usersApi.create({
        username: draft.username.trim(),
        nickname: draft.nickname.trim(),
        roleKey: draft.roleKey,
        password: draft.password,
        mustChangePassword: draft.mustChangePassword
      });
      toast.success(`已创建账号 ${saved.username}，请把初始密码告知对方`);
    }
    emit("saved", saved);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    saving.value = false;
  }
}
</script>
