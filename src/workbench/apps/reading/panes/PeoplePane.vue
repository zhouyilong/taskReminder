<template>
  <div class="rd-pane">
    <section v-if="reader" class="rd-section">
      <div class="rd-section-head"><h2>读者信息</h2></div>
      <form class="rd-reader-form" @submit.prevent="saveReader">
        <label class="wba-field">
          <span class="wba-label">名称</span>
          <input v-model="name" class="input" maxlength="20" :disabled="!isOwner || readonly" />
        </label>
        <label v-if="reader.kind === 'managed'" class="wba-field rd-narrow">
          <span class="wba-label">出生年份</span>
          <input v-model.number="birthYear" class="input" type="number" :disabled="!isOwner || readonly" placeholder="可不填" />
        </label>
        <div class="wba-field">
          <span class="wba-label">颜色</span>
          <div class="rd-colors">
            <button
              v-for="tone in READER_COLORS"
              :key="tone"
              type="button"
              class="rd-color"
              :class="[`tone-${tone}`, { 'is-active': color === tone }]"
              :aria-label="tone"
              :disabled="!isOwner || readonly"
              @click="color = tone"
            ></button>
          </div>
        </div>
        <div v-if="isOwner" class="rd-form-actions">
          <button type="submit" class="button secondary rd-sm" :disabled="readonly || !dirty">保存</button>
        </div>
      </form>
    </section>

    <section class="rd-section">
      <div class="rd-section-head">
        <h2>{{ reader?.kind === "self" ? "谁在帮我制定计划" : "管理人" }}</h2>
      </div>
      <p class="rd-faint">
        <template v-if="reader?.kind === 'self'">
          共同管理人可以给你建计划、加书、看进度和帮你记录。你也可以邀请家人、老师帮你制定计划。
        </template>
        <template v-else>所有人与共同管理人都能做计划、帮{{ reader?.name }}记录阅读、看统计；只有所有人能邀请或移除管理人、删除读者。</template>
      </p>
      <ul class="rd-user-list">
        <li v-for="manager in managers" :key="manager.userId">
          <span class="rd-avatar tone-slate">{{ displayName(manager).slice(0, 1) }}</span>
          <span class="rd-user-name">
            {{ displayName(manager) }}<template v-if="manager.userId === myId">（我）</template>
            <span class="rd-faint">@{{ manager.username }}</span>
          </span>
          <span class="chip">{{ manager.role === "owner" ? "所有人" : "共同管理人" }}</span>
          <button
            v-if="manager.role !== 'owner' && (isOwner || manager.userId === myId) && !readonly"
            type="button"
            class="button ghost rd-sm is-danger"
            @click="remove(manager.userId, displayName(manager))"
          >
            {{ manager.userId === myId ? "退出" : "移除" }}
          </button>
        </li>
      </ul>
      <template v-if="pending.length">
        <div class="rd-section-head rd-mt"><h3>等待对方同意</h3></div>
        <ul class="rd-user-list">
          <li v-for="invite in pending" :key="invite.id">
            <span class="rd-avatar tone-slate">{{ inviteName(invite).slice(0, 1) }}</span>
            <span class="rd-user-name">
              {{ inviteName(invite) }}
              <span class="rd-faint">{{ invite.kind === "plan_for" ? "请求为你制定计划" : "已邀请共同管理" }}</span>
            </span>
            <button v-if="canCancel(invite)" type="button" class="button ghost rd-sm" :disabled="readonly" @click="cancel(invite.id)">撤回</button>
          </li>
        </ul>
      </template>
      <div v-if="isOwner && !readonly" class="rd-invite">
        <div class="rd-section-head rd-mt"><h3>{{ reader?.kind === "self" ? "邀请别人帮我制定计划" : "邀请家人一起管理" }}</h3></div>
        <input v-model="query" class="input" placeholder="搜索账号或昵称（至少 2 个字）" @input="search" />
        <ul class="rd-user-list">
          <li v-for="user in users" :key="user.id">
            <span class="rd-avatar tone-slate">{{ (user.nickname || user.username).slice(0, 1) }}</span>
            <span class="rd-user-name">{{ user.nickname || user.username }} <span class="rd-faint">@{{ user.username }}</span></span>
            <span v-if="user.manager" class="rd-faint">已是管理人</span>
            <span v-else-if="user.invited" class="rd-faint">已邀请</span>
            <button v-else type="button" class="button rd-sm" @click="invite(user)">邀请</button>
          </li>
        </ul>
      </div>
    </section>

    <section v-if="reader?.kind === 'managed' && isOwner" class="rd-section rd-danger-zone">
      <div class="rd-section-head"><h2>删除读者</h2></div>
      <p class="rd-faint">删除「{{ reader.name }}」以及他的全部书、计划和阅读记录，共同管理人也会看不到，无法恢复。</p>
      <button type="button" class="button ghost is-danger rd-sm" :disabled="readonly" @click="removeReader">删除读者</button>
    </section>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { READER_COLORS } from "../logic";
import {
  cancelInvite,
  current,
  deleteReader,
  errorText,
  inviteManagers,
  isOwner,
  myId,
  readonly,
  removeManager,
  searchUsers,
  snapshot,
  updateReader
} from "../store";
import type { ReadingInvite, ReadingManager, ReadingUser } from "../types";
import { askConfirm, run, toast } from "../view";

const reader = computed(() => current.value);
const managers = computed(() => snapshot.value?.managers ?? []);
const pending = computed(() => snapshot.value?.invites ?? []);
const name = ref("");
const color = ref("green");
const birthYear = ref<number | "">("");
const query = ref("");
const users = ref<ReadingUser[]>([]);

watch(
  reader,
  value => {
    name.value = value?.name ?? "";
    color.value = value?.color ?? "green";
    birthYear.value = value?.birthYear ?? "";
  },
  { immediate: true }
);

const dirty = computed(
  () =>
    !!reader.value &&
    (name.value.trim() !== reader.value.name ||
      color.value !== reader.value.color ||
      (birthYear.value === "" ? null : Number(birthYear.value)) !== reader.value.birthYear)
);

const displayName = (manager: ReadingManager) => manager.nickname.trim() || manager.username;
const inviteName = (invite: ReadingInvite) => (invite.kind === "plan_for" ? invite.fromName : invite.toName);
const canCancel = (invite: ReadingInvite) => invite.fromUserId === myId.value || (invite.kind === "manage" && isOwner.value);

const saveReader = () => {
  if (!reader.value) return;
  const id = reader.value.id;
  const body: Record<string, unknown> = { name: name.value.trim(), color: color.value };
  if (reader.value.kind === "managed") body.birthYear = birthYear.value === "" ? null : Number(birthYear.value);
  void run(() => updateReader(id, body), "已保存");
};

let timer: ReturnType<typeof setTimeout> | null = null;
const search = () => {
  if (timer) clearTimeout(timer);
  const keyword = query.value.trim();
  if (keyword.length < 2 || !reader.value) {
    users.value = [];
    return;
  }
  const id = reader.value.id;
  timer = setTimeout(async () => {
    try {
      users.value = await searchUsers(keyword, id);
    } catch (err) {
      toast(errorText(err), "error");
    }
  }, 250);
};

const invite = async (user: ReadingUser) => {
  if (!reader.value) return;
  const id = reader.value.id;
  if (await run(() => inviteManagers(id, [user.id]), `已邀请 ${user.nickname || user.username}，对方同意后生效`)) {
    user.invited = true;
  }
};

const cancel = (id: string) => void run(() => cancelInvite(id), "已撤回");

const remove = async (userId: string, label: string) => {
  if (!reader.value) return;
  const leaving = userId === myId.value;
  const ok = await askConfirm(
    leaving ? "不再管理" : "移除共同管理人",
    leaving ? `不再管理「${reader.value.name}」？之后看不到他的计划和记录。` : `移除共同管理人 ${label}？`
  );
  if (!ok) return;
  const id = reader.value.id;
  await run(() => removeManager(id, userId), leaving ? "已退出" : "已移除");
};

const removeReader = async () => {
  if (!reader.value) return;
  const target = reader.value;
  if (!(await askConfirm("删除读者", `删除「${target.name}」及其全部书、计划和阅读记录？此操作无法恢复。`))) return;
  await run(() => deleteReader(target.id), `已删除读者「${target.name}」`);
};
</script>
