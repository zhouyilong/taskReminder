<template>
  <div class="auth-page">
    <form class="card auth-card" @submit.prevent="submit">
      <div class="auth-brand">
        <span class="brand-mark"><Icon name="check" :size="22" /></span>
        <div>
          <h1 class="auth-title">任务提醒管理后台</h1>
          <p class="muted">使用拥有后台权限的云端账号登录</p>
        </div>
      </div>
      <label class="field">
        <span class="field-label">用户名</span>
        <input v-model="username" class="input" autocomplete="username" required autofocus />
      </label>
      <label class="field">
        <span class="field-label">密码</span>
        <input v-model="password" class="input" type="password" autocomplete="current-password" required />
      </label>
      <p v-if="error" class="notice is-danger">{{ error }}</p>
      <button class="btn btn-primary auth-submit" type="submit" :disabled="submitting">
        {{ submitting ? "登录中…" : "登录" }}
      </button>
      <p class="faint auth-foot">关闭浏览器标签页后需要重新登录。</p>
    </form>
  </div>
</template>

<script setup lang="ts">
import { ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { errorMessage } from "../api/client";
import Icon from "../components/Icon.vue";
import { useAuth } from "../composables/useAuth";

const auth = useAuth();
const router = useRouter();
const route = useRoute();
const username = ref("");
const password = ref("");
const error = ref("");
const submitting = ref(false);

async function submit() {
  error.value = "";
  submitting.value = true;
  try {
    await auth.login(username.value, password.value);
    password.value = "";
    const redirect = typeof route.query.redirect === "string" ? route.query.redirect : "/";
    await router.replace(auth.user.value?.mustChangePassword ? { name: "change-password" } : redirect);
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    submitting.value = false;
  }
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
  width: min(400px, 100%);
  padding: 28px;
}

.auth-brand {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-bottom: 6px;
}

.brand-mark {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  flex: 0 0 40px;
  height: 40px;
  border-radius: 12px;
  background: var(--primary-gradient);
  color: var(--text-on-primary);
  font-size: 18px;
  font-weight: var(--weight-bold);
}

.auth-title {
  margin: 0;
  color: var(--text-title);
  font-size: 18px;
}

.auth-brand p {
  margin: 2px 0 0;
}

.auth-submit {
  height: 38px;
}

.auth-foot {
  margin: 0;
  text-align: center;
  font-size: var(--font-meta);
}
</style>
