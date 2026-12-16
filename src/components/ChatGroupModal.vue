<template>
  <Modal :open="Boolean(groupInfoId)" title="群设置" hide-footer @close="close">
    <template v-if="detail">
      <div v-if="canAvatar" class="chat-group-head">
        <ChatAvatar :name="detail.conversation.name" :avatar="groupAvatar" />
        <button v-if="isOwner" class="button secondary" type="button" @click="editAvatar">{{ groupAvatar ? "更换群头像" : "上传群头像" }}</button>
        <span v-else class="cell-muted">群主可以更换群头像</span>
      </div>
      <div class="form-row compact">
        <span class="form-row-label">群名称</span>
        <input
          v-if="isOwner"
          v-model="name"
          class="input chat-group-name"
          :maxlength="MAX_GROUP_NAME_CHARS"
          aria-label="群名称"
        />
        <span v-else>{{ detail.conversation.name }}</span>
        <button v-if="isOwner" class="button secondary" type="button" :disabled="busy || !nameChanged" @click="rename">保存</button>
      </div>

      <div class="chat-section-title">成员（{{ detail.members.length }}）</div>
      <ul class="chat-member-list">
        <li v-for="member in detail.members" :key="member.userId" class="chat-member">
          <ChatAvatar class="is-small" :name="displayName(member)" :avatar="member.avatar">
            <span class="chat-dot is-corner" :class="{ 'is-online': member.online }"></span>
          </ChatAvatar>
          <span class="chat-picker-name">{{ displayName(member) }}</span>
          <span class="cell-muted">@{{ member.username }}</span>
          <span v-if="member.role === 'owner'" class="chip">群主</span>
          <span v-if="!member.enabled" class="chip is-warning">已停用</span>
          <button
            v-if="isOwner && member.userId !== currentUserId"
            class="chat-action is-danger"
            type="button"
            :disabled="busy"
            @click="remove(member)"
          >
            移出
          </button>
        </li>
      </ul>

      <template v-if="isOwner">
        <div class="chat-section-title">邀请新成员</div>
        <ChatContactPicker v-model="invitees" :people="candidates" />
        <div class="form-row compact">
          <button class="button secondary" type="button" :disabled="busy || !invitees.length" @click="invite">邀请入群</button>
        </div>
      </template>
    </template>
    <div v-else-if="!error" class="chat-hint">正在加载…</div>
    <p v-if="error" class="chat-error" role="alert">{{ error }}</p>

    <div class="chat-modal-footer">
      <button v-if="detail" class="button danger" type="button" :disabled="busy" @click="isOwner ? dissolve() : leave()">
        {{ isOwner ? "解散群聊" : "退出群聊" }}
      </button>
      <button class="button secondary" type="button" @click="close">关闭</button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import ChatAvatar from "./ChatAvatar.vue";
import ChatContactPicker from "./ChatContactPicker.vue";
import Modal from "./Modal.vue";
import { displayName, MAX_GROUP_NAME_CHARS } from "../chat";
import { errorMessage } from "../format";
import { useChat } from "../composables/useChat";
import { useDialogs } from "../composables/useDialogs";
import type { ChatMember } from "../types";

const {
  groupInfoId,
  details,
  contacts,
  conversations,
  currentUserId,
  canAvatar,
  avatarTarget,
  loadDetail,
  renameGroup,
  addMembers,
  removeMember,
  leaveGroup,
  dissolveGroup,
  canDrive
} = useChat();
const { confirmAction } = useDialogs();

const name = ref("");
const invitees = ref<string[]>([]);
const error = ref("");
const busy = ref(false);

const detail = computed(() => (groupInfoId.value ? details[groupInfoId.value] : undefined));
const isOwner = computed(() => detail.value?.conversation.myRole === "owner");
// 会话列表随事件更新，比详情里的快照新。
const groupAvatar = computed(() => conversations.value.find(item => item.id === groupInfoId.value)?.avatar);
const editAvatar = () => {
  if (detail.value) avatarTarget.value = { conversationId: detail.value.conversation.id, name: detail.value.conversation.name };
};
const candidates = computed(() => {
  const members = new Set(detail.value?.members.map(item => item.userId));
  return contacts.value.filter(item => !members.has(item.id));
});
const nameChanged = computed(() => Boolean(name.value.trim()) && name.value.trim() !== detail.value?.conversation.name);

const close = () => {
  groupInfoId.value = null;
};

/** 执行一次群操作，失败原因显示在弹窗内。 */
const run = async (task: () => Promise<void>) => {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    await task();
  } catch (caught) {
    error.value = errorMessage(caught);
  } finally {
    busy.value = false;
  }
};

watch(groupInfoId, id => {
  name.value = "";
  invitees.value = [];
  error.value = "";
  if (!id) return;
  name.value = details[id]?.conversation.name ?? "";
  void run(() => loadDetail(id));
});

watch(
  () => detail.value?.conversation.name,
  value => {
    if (value) name.value = value;
  }
);

const rename = () => {
  const id = groupInfoId.value;
  if (id) void run(() => renameGroup(id, name.value.trim()));
};

const invite = () => {
  const id = groupInfoId.value;
  if (!id) return;
  void run(async () => {
    await addMembers(id, invitees.value);
    invitees.value = [];
  });
};

const remove = (member: ChatMember) => {
  const id = groupInfoId.value;
  if (!id) return;
  confirmAction({
    title: "移出成员",
    message: `确定将“${displayName(member)}”移出群聊吗？`,
    action: () => run(() => removeMember(id, member.userId))
  });
};

const leave = () => {
  const id = groupInfoId.value;
  if (!id) return;
  confirmAction({
    title: "退出群聊",
    message: "退出后将看不到这个群聊的消息，确定退出吗？",
    action: () => run(() => leaveGroup(id))
  });
};

const dissolve = () => {
  const id = groupInfoId.value;
  if (!id) return;
  confirmAction({
    title: "解散群聊",
    message: `解散后所有成员都无法再查看这个群聊${canDrive.value ? "，群微盘里的文件也会一起删除且无法恢复" : ""}，确定解散吗？`,
    action: () => run(() => dissolveGroup(id))
  });
};
</script>
