<template>
  <span class="chat-avatar" aria-hidden="true">
    <img v-if="url" class="chat-avatar-img" :src="url" alt="" draggable="false" />
    <template v-else>{{ text }}</template>
    <slot />
  </span>
</template>

<script setup lang="ts">
// 聊天头像（v3.2.16）：有图片时显示图片，没有或取不到时显示名称首字。
import { computed, ref, watch } from "vue";
import { avatarUrl } from "../avatarCache";
import { avatarText } from "../chat";

const props = defineProps<{ name: string; avatar?: string | null; channel?: boolean }>();
const text = computed(() => (props.channel ? "#" : avatarText(props.name)));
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
