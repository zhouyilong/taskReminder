<template>
  <div class="auth-page">
    <form class="card auth-card" @submit.prevent="submit">
      <h1 class="auth-title">请修改初始密码</h1>
      <p class="muted">管理员为你设置了临时密码，修改后才能继续使用后台。其他设备将被下线。</p>
      <label class="field">
        <span class="field-label">当前密码</span>
        <input v-model="current" class="input" type="password" autocomplete="current-password" required />
      </label>
      <label class="field">
        <span class="field-label">新密码</span>
        <input v-model="next" class="input" type="password" autocomplete="new-password" minlength="6" maxlength="128" required />
      </label>
      <label class="field">
        <span class="field-label">确认新密码</span>
        <input v-model="confirm" class="input" type="password" autocomplete="new-password" required />
      </label>
      <p v-if="error" class="notice is-danger">{{ error }}</p>
      <div class="btn-group">
        <button class="btn btn-primary" type="submit" :disabled="submitting">保存并继续</button>
        <button class="btn" type="button" @click="signOut">退出登录</button>
      </div>
    </form>
  </div>
</template>

<script setup lang="ts">
import { ref } from "vue";
import { useRouter } from "vue-router";
import { authApi } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useAuth } from "../composables/useAuth";
import { useToast } from "../composables/useToast";

const auth = useAuth();
const router = useRouter();
const toast = useToast();
const current = ref("");
const next = ref("");
const confirm = ref("");
const error = ref("");
const submitting = ref(false);

async function submit() {
  error.value = "";
  if (next.value !== confirm.value) {
    error.value = "两次输入的新密码不一致";
    return;
  }
  if (next.value === current.value) {
    error.value = "新密码不能与当前密码相同";
    return;
  }
  submitting.value = true;
  try {
    auth.setUser(await authApi.changePassword(current.value, next.value));
    toast.success("密码已修改");
    await router.replace({ name: "overview" });
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    submitting.value = false;
  }
}

async function signOut() {
  await auth.logout();
  await router.replace({ name: "login" });
}
</script>

<style scoped>
.auth-page {
  display: flex;
  align-items: center;
  justify-content: center;
  min-height: 100vh;
  padding: 24px 16px;
}

.auth-card {
  display: flex;
  flex-direction: column;
  gap: 14px;
  width: min(420px, 100%);
  padding: 28px;
}

.auth-title {
  margin: 0;
  color: var(--text-title);
  font-size: 18px;
}

.auth-card p {
  margin: 0;
}
</style>
