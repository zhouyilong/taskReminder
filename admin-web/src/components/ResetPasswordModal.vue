<template>
  <Modal :open="Boolean(user)" :title="`重置密码 · ${user?.username ?? ''}`" size="sm" @close="emit('close')">
    <form id="reset-form" class="stack" @submit.prevent="submit">
      <p class="muted" style="margin: 0">提交后该账号的全部设备会立即下线，需要用新密码重新登录。</p>
      <label class="field">
        <span class="field-label">临时新密码</span>
        <span class="input-row">
          <input v-model="password" class="input mono" minlength="6" maxlength="128" autocomplete="new-password" required />
          <button class="btn" type="button" @click="password = generatePassword(16)">生成</button>
          <button class="btn" type="button" @click="copy">复制</button>
        </span>
      </label>
      <label class="check">
        <input v-model="mustChange" type="checkbox" />
        下次登录要求修改密码
      </label>
      <p v-if="error" class="notice is-danger">{{ error }}</p>
    </form>
    <template #footer>
      <button class="btn" type="button" @click="emit('close')">取消</button>
      <button class="btn btn-primary" type="submit" form="reset-form" :disabled="saving">重置密码</button>
    </template>
  </Modal>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import Modal from "./Modal.vue";
import { usersApi } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useToast } from "../composables/useToast";
import type { AdminUserSummary } from "../types";
import { generatePassword } from "../utils/device";

const props = defineProps<{ user: AdminUserSummary | null }>();
const emit = defineEmits<{ close: []; saved: [] }>();

const toast = useToast();
const password = ref("");
const mustChange = ref(true);
const saving = ref(false);
const error = ref("");

watch(
  () => props.user,
  (user) => {
    if (!user) return;
    password.value = generatePassword(16);
    mustChange.value = true;
    error.value = "";
  }
);

async function copy() {
  try {
    await navigator.clipboard.writeText(password.value);
    toast.success("已复制密码");
  } catch {
    toast.info("浏览器不允许访问剪贴板，请手动复制");
  }
}

async function submit() {
  if (!props.user) return;
  saving.value = true;
  error.value = "";
  try {
    await usersApi.resetPassword(props.user.id, password.value, mustChange.value);
    toast.success(`已重置 ${props.user.username} 的密码`);
    emit("saved");
    emit("close");
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    saving.value = false;
  }
}
</script>
