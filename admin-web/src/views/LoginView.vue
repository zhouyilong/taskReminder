<template>
  <div class="auth-page">
    <div class="card auth-card">
      <div class="auth-brand">
        <span class="brand-mark"><Icon name="check" :size="22" /></span>
        <div>
          <h1 class="auth-title">任务提醒管理后台</h1>
          <p class="muted">使用拥有后台权限的云端账号登录</p>
        </div>
      </div>

      <div v-if="qrSupported" class="tabs auth-tabs" role="tablist" aria-label="登录方式">
        <button
          class="tab"
          :class="{ 'is-active': method === 'qr' }"
          type="button"
          role="tab"
          :aria-selected="method === 'qr'"
          @click="method = 'qr'"
        >
          扫码登录
        </button>
        <button
          class="tab"
          :class="{ 'is-active': method === 'password' }"
          type="button"
          role="tab"
          :aria-selected="method === 'password'"
          @click="method = 'password'"
        >
          账号密码
        </button>
      </div>

      <p v-if="checking" class="muted auth-loading" role="status">正在加载…</p>

      <template v-else-if="method === 'qr'">
        <QrLoginPanel ref="qrPanel" @authorized="finishQr" />
        <p class="faint auth-foot">用已登录的任务提醒手机 App 扫码，在手机上确认后自动登录。</p>
      </template>

      <form v-else class="auth-form" @submit.prevent="submit">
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
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import { errorMessage } from "../api/client";
import { authApi } from "../api/endpoints";
import Icon from "../components/Icon.vue";
import QrLoginPanel from "../components/QrLoginPanel.vue";
import { useAuth } from "../composables/useAuth";
import type { AuthTokenResponse } from "../types";
import { supportsQrLogin } from "../utils/qrLogin";

const auth = useAuth();
const router = useRouter();
const route = useRoute();
const username = ref("");
const password = ref("");
const error = ref("");
const submitting = ref(false);

// 登录方式（v3.2.7）：服务端在健康接口声明 `auth.qr` 时才显示“扫码登录”；
// v3.2.15 起支持时默认扫码，每次打开登录页都从扫码开始（不记住上次的选择）。
const method = ref<"password" | "qr">("password");
const qrSupported = ref(false);
const checking = ref(true);
const qrPanel = ref<InstanceType<typeof QrLoginPanel> | null>(null);

onMounted(async () => {
  try {
    qrSupported.value = supportsQrLogin(await authApi.health());
  } catch {
    qrSupported.value = false;
  }
  if (qrSupported.value) method.value = "qr";
  checking.value = false;
});

async function enter() {
  const redirect = typeof route.query.redirect === "string" ? route.query.redirect : "/";
  await router.replace(auth.user.value?.mustChangePassword ? { name: "change-password" } : redirect);
}

async function submit() {
  error.value = "";
  submitting.value = true;
  try {
    await auth.login(username.value, password.value);
    password.value = "";
    await enter();
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    submitting.value = false;
  }
}

async function finishQr(response: AuthTokenResponse) {
  try {
    await auth.loginWithTokens(response);
    await enter();
  } catch (e) {
    qrPanel.value?.fail(errorMessage(e));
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

.auth-form {
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.auth-tabs {
  margin-bottom: 0;
}

.auth-tabs .tab {
  flex: 1;
}

.auth-loading {
  margin: 0;
  padding: 48px 0;
  text-align: center;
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
