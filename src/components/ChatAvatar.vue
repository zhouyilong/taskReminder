<template>
  <span class="chat-avatar" :class="{ 'is-transfer': kind === 'transfer' }" aria-hidden="true">
    <svg v-if="kind === 'transfer'" class="chat-avatar-icon" viewBox="0 0 24 24"><path :d="TRANSFER_ICON" /></svg>
    <img v-else-if="url" class="chat-avatar-img" :src="url" alt="" draggable="false" />
    <template v-else>{{ text }}</template>
    <slot />
  </span>
</template>

<script setup lang="ts">
// 聊天头像（v3.2.16）：有图片时显示图片，没有或取不到时显示名称首字。
import { computed, ref, watch } from "vue";
import { avatarUrl } from "../avatarCache";
import { avatarText } from "../chat";
import type { ChatConversationKind } from "../types";

/** 文件传输助手（v3.2.21）：文件与来回两个箭头。 */
const TRANSFER_ICON =
  "M14 3.5H7.5a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2h9a2 2 0 0 0 2-2V8zM14 3.5V8h4.5M9 12.2h6l-1.8-1.8M15 15.8H9l1.8 1.8";

/** `kind` 为会话类型，显示个人头像时不用传。 */
const props = defineProps<{ name: string; avatar?: string | null; kind?: ChatConversationKind | null }>();
const text = computed(() => (props.kind === "channel" ? "#" : avatarText(props.name)));
const url = ref("");

watch(
  () => props.avatar,
  async sha256 => {
    if (!sha256) {
      url.value = "";
      return;
    }
    try {
      const result = await avatarUrl(sha256);
      if (props.avatar === sha256) url.value = result;
    } catch (error) {
      console.warn("[chat] 加载头像失败", error);
      if (props.avatar === sha256) url.value = "";
    }
  },
  { immediate: true }
);
</script>
