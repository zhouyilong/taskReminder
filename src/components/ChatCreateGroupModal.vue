<template>
  <Modal :open="createGroupOpen" title="新建群聊" @close="createGroupOpen = false" @confirm="submit">
    <div class="form-row">
      <input
        v-model="name"
        class="input chat-group-name"
        :maxlength="MAX_GROUP_NAME_CHARS"
        placeholder="群名称"
        aria-label="群名称"
        @keydown.enter="submit"
      />
    </div>
    <ChatContactPicker v-model="memberIds" :people="contacts" />
    <p v-if="error" class="chat-error" role="alert">{{ error }}</p>
  </Modal>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import ChatContactPicker from "./ChatContactPicker.vue";
import Modal from "./Modal.vue";
import { MAX_GROUP_MEMBERS, MAX_GROUP_NAME_CHARS } from "../chat";
import { errorMessage } from "../format";
import { useChat } from "../composables/useChat";

const { createGroupOpen, contacts, createGroup } = useChat();

const name = ref("");
const memberIds = ref<string[]>([]);
const error = ref("");
const saving = ref(false);

watch(createGroupOpen, open => {
  if (!open) return;
  name.value = "";
  memberIds.value = [];
  error.value = "";
});

const submit = async () => {
  if (saving.value) return;
  if (!name.value.trim()) {
    error.value = "请输入群名称";
    return;
  }
  if (memberIds.value.length + 1 > MAX_GROUP_MEMBERS) {
    error.value = `群聊最多 ${MAX_GROUP_MEMBERS} 人`;
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    await createGroup(name.value.trim(), memberIds.value);
    createGroupOpen.value = false;
  } catch (caught) {
    error.value = errorMessage(caught);
  } finally {
    saving.value = false;
  }
};
</script>
