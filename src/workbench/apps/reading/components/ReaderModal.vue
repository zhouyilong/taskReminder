<template>
  <Modal :open="ui.reader.open" title="添加读者" hide-footer @close="close">
    <div class="rd-form">
      <div class="rd-choice" role="radiogroup" aria-label="读者类型">
        <button type="button" role="radio" class="rd-choice-item" :class="{ 'is-active': mode === 'managed' }" :aria-checked="mode === 'managed'" @click="mode = 'managed'">
          <strong>添加孩子或家人</strong>
          <span class="rd-faint">对方没有账号：由你建档、做计划、帮他打卡，之后可以邀请家人一起管理</span>
        </button>
        <button type="button" role="radio" class="rd-choice-item" :class="{ 'is-active': mode === 'account' }" :aria-checked="mode === 'account'" @click="mode = 'account'">
          <strong>为有账号的人制定计划</strong>
          <span class="rd-faint">对方同意后，你可以给他建计划、看进度，由他自己打卡</span>
        </button>
      </div>

      <form v-if="mode === 'managed'" class="rd-form" @submit.prevent="createManaged">
        <div class="rd-form-row">
          <label class="wba-field">
            <span class="wba-label">昵称 *</span>
            <input ref="nameInput" v-model="name" class="input" maxlength="20" placeholder="如：朵朵" />
          </label>
          <label class="wba-field rd-narrow">
            <span class="wba-label">出生年份</span>
            <input v-model.number="birthYear" class="input" type="number" :min="1900" :max="thisYear" placeholder="可不填" />
          </label>
        </div>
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
              @click="color = tone"
            ></button>
          </div>
        </div>
        <p v-if="error" class="wba-status is-error">{{ error }}</p>
        <div class="rd-form-actions">
          <span class="rd-spacer"></span>
          <button type="button" class="button secondary" @click="close">取消</button>
          <button type="submit" class="button" :disabled="saving">添加</button>
        </div>
      </form>

      <div v-else class="rd-form">
        <label class="wba-field">
          <span class="wba-label">搜索账号或昵称</span>
          <input v-model="query" class="input" placeholder="至少 2 个字" @input="search" />
        </label>
        <ul class="rd-user-list">
          <li v-if="query.trim().length >= 2 && !users.length && !searching" class="rd-faint">没有找到</li>
          <li v-for="user in users" :key="user.id">
            <span class="rd-avatar tone-slate">{{ (user.nickname || user.username).slice(0, 1) }}</span>
            <span class="rd-user-name">{{ user.nickname || user.username }} <span class="rd-faint">@{{ user.username }}</span></span>
            <span v-if="user.manager" class="rd-faint">已在为对方制定计划</span>
            <span v-else-if="user.invited" class="rd-faint">等待对方同意</span>
            <button v-else type="button" class="button rd-sm" :disabled="saving" @click="requestFor(user)">发送请求</button>
          </li>
        </ul>
        <p v-if="error" class="wba-status is-error">{{ error }}</p>
        <div class="rd-form-actions">
          <span class="rd-spacer"></span>
          <button type="button" class="button secondary" @click="close">关闭</button>
        </div>
      </div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { newId, READER_COLORS } from "../logic";
import { createReader, errorText, requestPlanFor, searchUsers } from "../store";
import type { ReadingUser } from "../types";
import { toast, ui } from "../view";

const thisYear = new Date().getFullYear();
const mode = ref<"managed" | "account">("managed");
const name = ref("");
const birthYear = ref<number | "">("");
const color = ref<string>("rose");
const query = ref("");
const users = ref<ReadingUser[]>([]);
const searching = ref(false);
const error = ref("");
const saving = ref(false);
const nameInput = ref<HTMLInputElement | null>(null);

watch(
  () => ui.reader.open,
  open => {
    if (!open) return;
    mode.value = "managed";
    name.value = "";
    birthYear.value = "";
    color.value = READER_COLORS[Math.floor(Math.random() * READER_COLORS.length)];
    query.value = "";
    users.value = [];
    error.value = "";
    void nextTick(() => nameInput.value?.focus());
  }
);

const close = () => (ui.reader.open = false);

const createManaged = async () => {
  if (!name.value.trim()) {
    error.value = "请填写昵称";
    return;
  }
  const year = birthYear.value === "" ? null : Number(birthYear.value);
  saving.value = true;
  error.value = "";
  try {
    await createReader({ id: newId(), name: name.value.trim(), color: color.value, birthYear: year });
    toast(`已添加读者「${name.value.trim()}」`);
    close();
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};

let timer: ReturnType<typeof setTimeout> | null = null;
const search = () => {
  if (timer) clearTimeout(timer);
  const keyword = query.value.trim();
  if (keyword.length < 2) {
    users.value = [];
    return;
  }
  timer = setTimeout(async () => {
    searching.value = true;
    try {
      users.value = await searchUsers(keyword);
    } catch (err) {
      error.value = errorText(err);
    } finally {
      searching.value = false;
    }
  }, 250);
};

const requestFor = async (user: ReadingUser) => {
  saving.value = true;
  error.value = "";
  try {
    await requestPlanFor(user.id);
    user.invited = true;
    toast(`已向 ${user.nickname || user.username} 发送请求，对方同意后出现在读者列表里`);
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
