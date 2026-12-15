<template>
  <Modal :open="Boolean(source)" title="转发消息" hide-footer @close="emit('close')">
    <p class="chat-forward-summary">{{ source?.content }}</p>
    <input v-model="query" class="input" placeholder="搜索会话" aria-label="搜索转发会话" />
    <div class="chat-forward-list">
      <button
        v-for="target in recipients"
        :key="target.id"
        class="chat-item"
        type="button"
        :class="{ active: target.id === recipientId }"
        @click="recipientId = target.id"
      >
        <ChatAvatar class="is-small" :name="target.name" :avatar="conversationAvatar(target)" :channel="target.kind === 'channel'" />
        <span class="chat-item-name">{{ target.name }}</span>
      </button>
      <div v-if="!recipients.length" class="chat-hint">没有可转发的会话</div>
    </div>
    <div class="chat-modal-footer">
      <button type="button" class="button secondary" @click="emit('close')">取消</button>
      <button type="button" class="button" :disabled="!recipient" @click="submit">
        {{ recipient ? "转发给 " + recipient.name : "请选择会话" }}
      </button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 选择转发到哪个会话：会话里的消息与收藏共用。
import { computed, ref, watch } from "vue";
import Modal from "./Modal.vue";
import ChatAvatar from "./ChatAvatar.vue";
import { matchesKeyword } from "../chat";
import { useChat, type ForwardSource } from "../composables/useChat";

const props = defineProps<{ source: ForwardSource | null; excludeId?: string }>();
const emit = defineEmits<{ close: []; done: [] }>();

const { conversations, conversationAvatar, forward } = useChat();
const query = ref("");
const recipientId = ref("");
watch(
  () => props.source,
  () => {
    query.value = "";
    recipientId.value = "";
  }
);

const recipients = computed(() =>
  conversations.value.filter(
    item =>
      item.id !== props.excludeId &&
      (item.kind !== "direct" || item.peer) &&
      matchesKeyword(query.value, item.name, item.peer?.username)
  )
);
const recipient = computed(() => recipients.value.find(item => item.id === recipientId.value));

const submit = () => {
  if (!props.source || !recipient.value) return;
  forward(recipient.value.id, props.source);
  emit("close");
  emit("done");
};
</script>
