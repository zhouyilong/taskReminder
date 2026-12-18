<template>
  <div class="drv-root">
    <DriveGate>
      <aside class="drv-rail" aria-label="微盘列表">
        <input v-if="state.spaces.length > 8" v-model="keyword" class="input" placeholder="搜索会话" aria-label="搜索会话微盘" />
        <nav class="drv-spaces">
          <template v-for="space in visible" :key="space.key">
            <span v-if="space.key === firstShared" class="drv-rail-title">会话微盘</span>
            <button type="button" class="drv-space" :class="{ 'is-active': space.key === currentKey }" :title="space.name" @click="open(space.key)">
              <span v-if="space.key === PERSONAL_KEY" class="drv-space-icon tone-blue"><Ico :d="ICONS.user" :size="15" /></span>
              <ChatAvatar v-else class="is-small" :name="space.name" :avatar="space.avatar" :kind="space.conversationKind" />
              <span class="drv-name">{{ space.name }}</span>
              <span v-if="space.fileCount" class="drv-faint">{{ space.fileCount }}</span>
            </button>
          </template>
        </nav>
      </aside>
      <main class="drv-stage">
        <header class="drv-head">
          <h1 class="drv-title">{{ current?.name }}</h1>
          <span class="drv-faint">{{ hint }}</span>
        </header>
        <DriveBrowser v-if="current" :key="current.key" :space-key="current.key" @locate="locate" />
      </main>
    </DriveGate>
    <div v-if="toast" class="drv-toast" role="status">{{ toast }}</div>
  </div>
</template>

<script setup lang="ts">
// 微盘（v3.2.18）：我的微盘与各聊天会话的共享微盘，文件与聊天共用一份存储。只在云端模式可用。
import { computed, ref } from "vue";
import ChatAvatar from "../../../components/ChatAvatar.vue";
import "../../../chat.css";
import { matchesKeyword } from "../../../chat";
import { drive } from "../../sdk";
import { useNotice } from "./actions";
import { ICONS } from "./icons";
import { state } from "./store";
import { PERSONAL_KEY, type DriveSource } from "./types";
import DriveBrowser from "./components/DriveBrowser.vue";
import DriveGate from "./components/DriveGate.vue";
import Ico from "./components/Ico.vue";

const { toast, run } = useNotice();
const keyword = ref("");
const selectedKey = ref(drive.storage.get("space", PERSONAL_KEY));
const current = computed(() => state.spaces.find(space => space.key === selectedKey.value) ?? state.spaces[0]);
const currentKey = computed(() => current.value?.key ?? "");
const visible = computed(() => state.spaces.filter(space => matchesKeyword(keyword.value, space.name)));
const firstShared = computed(() => visible.value.find(space => space.key !== PERSONAL_KEY)?.key);
const hint = computed(() => {
  switch (current.value?.conversationKind) {
    case "direct":
      return "你和对方都能查看和管理";
    case "group":
      return "群成员都能查看和上传，群主可以管理全部文件";
    case "channel":
      return "所有账号都能查看和上传";
    case "transfer":
      return "文件传输助手的微盘，只有你自己能看到";
    default:
      return "只有你自己能看到";
  }
});

const open = (key: string) => {
  selectedKey.value = key;
  drive.storage.set("space", key);
};
const locate = (source: DriveSource) => void run(() => drive.locateMessage(source.conversationId, source.messageId));
</script>
