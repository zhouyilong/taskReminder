<template>
  <div ref="root" class="inv-switcher">
    <button
      type="button"
      class="inv-switcher-btn"
      :aria-expanded="open"
      aria-haspopup="menu"
      :title="space ? `当前：${space.name}` : '选择空间'"
      @click="open = !open"
    >
      <span v-if="space?.kind === 'family'" class="inv-avatars">
        <span v-for="member in members.slice(0, 3)" :key="member.userId" class="inv-avatar" :class="`tone-${avatarColor(member.userId)}`">
          {{ avatarText(memberName(member)) }}
        </span>
      </span>
      <span v-else class="inv-space-icon tone-slate"><Ico :d="UI_ICONS.user" :size="15" /></span>
      <span class="inv-switcher-text">
        <strong>{{ space?.name ?? "物品收纳" }}</strong>
        <span>{{ space ? (space.kind === "family" ? `家庭 · ${space.memberCount} 位成员` : "个人 · 仅自己可见") : "" }}</span>
      </span>
      <Ico :d="open ? 'M18 15l-6-6-6 6' : UI_ICONS.chevronDown" :size="14" />
      <span v-if="state.invites.length" class="inv-dot" :aria-label="`${state.invites.length} 个待处理邀请`"></span>
    </button>

    <div v-if="open" class="inv-menu inv-switcher-menu" role="menu">
      <div v-for="invite in state.invites" :key="invite.id" class="inv-invite-card">
        <span class="inv-invite-label">待处理邀请</span>
        <span>
          <strong>{{ invite.inviterName }}</strong> 邀请你加入家庭 <strong>「{{ invite.spaceName }}」</strong>（{{ invite.memberCount }} 位成员）
        </span>
        <span class="inv-faint">加入后你在该空间添加的物品，所有成员都能看到</span>
        <div class="inv-row-actions">
          <button type="button" class="button inv-sm" :disabled="busy" @click="accept(invite.id)">同意加入</button>
          <button type="button" class="button secondary inv-sm" :disabled="busy" @click="decline(invite.id)">拒绝</button>
        </div>
      </div>
      <span class="inv-menu-label">我的空间</span>
      <button
        v-for="item in state.spaces"
        :key="item.id"
        type="button"
        role="menuitemradio"
        class="inv-menu-space"
        :class="{ 'is-active': item.id === state.currentId }"
        :aria-checked="item.id === state.currentId"
        @click="choose(item.id)"
      >
        <span class="inv-space-icon" :class="item.kind === 'family' ? 'tone-amber' : 'tone-slate'">
          <Ico :d="item.kind === 'family' ? UI_ICONS.home : UI_ICONS.user" :size="15" />
        </span>
        <span class="inv-switcher-text">
          <strong>{{ item.name }}</strong>
          <span>{{ describe(item) }}</span>
        </span>
        <Ico v-if="item.id === state.currentId" :d="UI_ICONS.check" :size="15" />
      </button>
      <div class="inv-menu-sep"></div>
      <button type="button" role="menuitem" class="inv-menu-item is-primary" :disabled="readonly" @click="create">
        <Ico :d="UI_ICONS.plus" />创建家庭
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref } from "vue";
import { UI_ICONS } from "../icons";
import { avatarColor, avatarText, memberName } from "../logic";
import { useInventoryStore } from "../store";
import { run, ui } from "../view";
import type { InventorySpace } from "../types";
import Ico from "./Ico.vue";

const store = useInventoryStore();
const { state, readonly } = store;
const space = store.space;
const members = store.members;
const open = ref(false);
const busy = ref(false);
const root = ref<HTMLElement | null>(null);

const describe = (item: InventorySpace) =>
  item.kind === "family"
    ? `家庭 · ${item.memberCount} 人 · ${item.myRole === "owner" ? "管理员" : "成员"}`
    : `个人 · 仅自己可见 · ${item.itemCount} 件`;

const choose = (id: string) => {
  open.value = false;
  if (id !== state.currentId) {
    ui.detailId = "";
    ui.selection = [];
    void store.openSpace(id);
  }
};

const create = () => {
  open.value = false;
  ui.createFamily = true;
};

const accept = async (id: string) => {
  busy.value = true;
  if (await run(() => store.acceptInvite(id), "已加入家庭")) open.value = false;
  busy.value = false;
};

const decline = async (id: string) => {
  busy.value = true;
  await run(() => store.declineInvite(id), "已拒绝邀请");
  busy.value = false;
};

const onDocument = (event: MouseEvent) => {
  if (open.value && root.value && !root.value.contains(event.target as Node)) open.value = false;
};

onMounted(() => document.addEventListener("mousedown", onDocument));
onBeforeUnmount(() => document.removeEventListener("mousedown", onDocument));
</script>
