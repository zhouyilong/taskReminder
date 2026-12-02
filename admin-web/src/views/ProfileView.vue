<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">个人中心</h1>
        <p class="page-subtitle">{{ user?.username }} · {{ user?.roleName }}</p>
      </div>
    </div>

    <div class="profile-grid">
      <section class="card card-body">
        <h2 class="card-title">基本资料</h2>
        <form class="stack" @submit.prevent="saveNickname">
          <label class="field">
            <span class="field-label">昵称</span>
            <input v-model="nickname" class="input" maxlength="64" />
          </label>
          <div><button class="btn btn-primary" type="submit" :disabled="savingProfile">保存</button></div>
        </form>
      </section>
      <section class="card card-body">
        <h2 class="card-title">修改密码</h2>
        <form class="stack" @submit.prevent="changePassword">
          <label class="field">
            <span class="field-label">当前密码</span>
            <input v-model="pw.current" class="input" type="password" autocomplete="current-password" required />
          </label>
          <label class="field">
            <span class="field-label">新密码</span>
            <input v-model="pw.next" class="input" type="password" autocomplete="new-password" minlength="6" maxlength="128" required />
          </label>
          <label class="field">
            <span class="field-label">确认新密码</span>
            <input v-model="pw.confirm" class="input" type="password" autocomplete="new-password" required />
          </label>
          <p class="faint" style="margin: 0">修改后其他设备会被下线，当前会话保持登录。</p>
          <div><button class="btn btn-primary" type="submit" :disabled="savingPassword">修改密码</button></div>
        </form>
      </section>
    </div>

    <section class="card card-body" style="margin-top: 14px">
      <div class="toolbar">
        <h2 class="card-title" style="margin: 0">我的登录设备</h2>
        <span class="spacer" />
        <button class="btn btn-sm" type="button" @click="loadSessions">刷新</button>
      </div>
      <SessionList :sessions="sessions" :loading="sessionsLoading" @revoke="revoke" />
    </section>
  </div>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import SessionList from "../components/SessionList.vue";
import { authApi } from "../api/endpoints";
import { useAuth } from "../composables/useAuth";
import { useConfirm } from "../composables/useConfirm";
import { useToast } from "../composables/useToast";
import type { SessionInfo } from "../types";

const auth = useAuth();
const toast = useToast();
const { confirm } = useConfirm();
const user = auth.user;
const nickname = ref(user.value?.nickname ?? "");
const savingProfile = ref(false);
const savingPassword = ref(false);
const pw = reactive({ current: "", next: "", confirm: "" });
const sessions = ref<SessionInfo[]>([]);
const sessionsLoading = ref(false);

async function saveNickname() {
  savingProfile.value = true;
  try {
    auth.setUser(await authApi.updateProfile(nickname.value.trim()));
    toast.success("昵称已保存");
  } catch (e) {
    toast.error(e);
  } finally {
    savingProfile.value = false;
  }
}

async function changePassword() {
  if (pw.next !== pw.confirm) {
    toast.info("两次输入的新密码不一致");
    return;
  }
  savingPassword.value = true;
  try {
    auth.setUser(await authApi.changePassword(pw.current, pw.next));
    Object.assign(pw, { current: "", next: "", confirm: "" });
    toast.success("密码已修改，其他设备已下线");
    await loadSessions();
  } catch (e) {
    toast.error(e);
  } finally {
    savingPassword.value = false;
  }
}

async function loadSessions() {
  sessionsLoading.value = true;
  try {
    sessions.value = await authApi.sessions();
  } catch (e) {
    toast.error(e);
  } finally {
    sessionsLoading.value = false;
  }
}

async function revoke(session: SessionInfo) {
  const ok = await confirm({ title: "下线设备", message: `确定下线「${session.deviceName || session.deviceId}」？`, danger: true, confirmText: "下线" });
  if (!ok) return;
  try {
    await authApi.revokeSession(session.id);
    toast.success("设备已下线");
    await loadSessions();
  } catch (e) {
    toast.error(e);
  }
}

onMounted(loadSessions);
</script>

<style scoped>
.profile-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(300px, 1fr));
  gap: 14px;
}
</style>
