<template>
  <div class="app standalone-chat">
    <ChatView v-if="ready" standalone />
    <template v-else>
      <header class="standalone-chat-bar">
        <AppVersionBadge />
      </header>
      <div class="table-empty">请先在主窗口登录云端账号</div>
    </template>
    <ChatCreateGroupModal />
    <ChatGroupModal />
    <AvatarEditModal />
    <ContextMenu />
    <TaskEditModal v-if="taskEditor.open" />
    <ConfirmModal />
    <UpdateDialogs />
  </div>
</template>

<script setup lang="ts">
import { computed, defineAsyncComponent, nextTick, watch } from "vue";
import { emit } from "@tauri-apps/api/event";
import AppVersionBadge from "./components/AppVersionBadge.vue";
import ChatView from "./views/ChatView.vue";
import ChatCreateGroupModal from "./components/ChatCreateGroupModal.vue";
import ChatGroupModal from "./components/ChatGroupModal.vue";
import AvatarEditModal from "./components/AvatarEditModal.vue";
import ContextMenu from "./components/ContextMenu.vue";
import ConfirmModal from "./components/ConfirmModal.vue";
import UpdateDialogs from "./components/UpdateDialogs.vue";
import { useChat } from "./composables/useChat";
import { useCloud } from "./composables/useCloud";
import { useAppData } from "./composables/useAppData";
import { useDialogs } from "./composables/useDialogs";
import { closeTopModal } from "./modalStack";
import { resolveShortcut, VIEW_SHORTCUT_EVENT } from "./keyboard";
import "./chat.css";

const TaskEditModal = defineAsyncComponent(() => import("./components/TaskEditModal.vue"));
const { taskEditor } = useDialogs();
const { cloudStatus } = useCloud();
const ready = computed(() => cloudStatus.value?.mode === "cloud" && cloudStatus.value.loggedIn && !cloudStatus.value.mustChangePassword);
const { initializeChat, openConversation, conversations, loading } = useChat();
const { dataVersion } = useAppData();
watch(dataVersion, () => void emit("data-updated"));

window.addEventListener("keydown", event => {
  const action = resolveShortcut(event);
  if (action?.type === "escape") {
    event.preventDefault();
    if (!closeTopModal()) window.dispatchEvent(new CustomEvent(VIEW_SHORTCUT_EVENT, { detail: action }));
  } else if (action?.type === "search") {
    event.preventDefault();
    window.dispatchEvent(new CustomEvent(VIEW_SHORTCUT_EVENT, { detail: action }));
    void nextTick(() =>
      document.querySelector<HTMLInputElement>(".chat-search-panel input, .chat-aside-full input")?.focus()
    );
  }
});

void initializeChat();
const target = (window as Window & { __CHAT_TARGET__?: string }).__CHAT_TARGET__;
if (target && ready.value) {
  const stop = watch(loading, busy => {
    if (busy) return;
    stop();
    if (conversations.value.some(item => item.id === target)) void openConversation(target);
  });
}
</script>

<style scoped>
.standalone-chat-bar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  padding: 10px 16px 0;
}
</style>
