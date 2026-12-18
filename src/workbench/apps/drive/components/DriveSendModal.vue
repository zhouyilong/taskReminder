<template>
  <Modal :open="true" :title="files.length > 1 ? `发送 ${files.length} 个文件到聊天` : '发送到聊天'" hide-footer @close="emit('close')">
    <div class="drv-target">
      <p class="drv-faint drv-ellipsis">{{ summary }}</p>
      <input v-model="keyword" class="input" placeholder="搜索会话" aria-label="搜索会话" />
      <div class="drv-target-list">
        <button
          v-for="item in visible"
          :key="item.id"
          type="button"
          class="drv-target-item"
          :class="{ 'is-active': item.id === targetId }"
          :aria-pressed="item.id === targetId"
          :disabled="busy"
          @click="targetId = item.id"
        >
          <span class="drv-name">{{ item.name }}</span>
          <span class="drv-faint">{{ kindLabel(item) }}</span>
        </button>
        <p v-if="!visible.length" class="drv-hint">{{ loading ? "正在加载…" : "没有匹配的会话" }}</p>
      </div>
      <p v-if="error" class="drv-error" role="alert">{{ error }}</p>
      <div class="drv-modal-actions">
        <span class="drv-spacer"></span>
        <button type="button" class="button secondary" @click="emit('close')">取消</button>
        <button type="button" class="button" :disabled="!target || busy" @click="send">
          {{ busy && files.length > 1 ? `正在发送 ${sent + 1} / ${files.length}` : target ? `发送给 ${target.name}` : "请选择会话" }}
        </button>
      </div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 把微盘里的文件发到某个会话：直接引用已有文件，不重新上传。传 `text` 时改为发一条文字消息（分享链接，v3.2.23）。
import { computed, onMounted, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { DEFAULT_FILE_LIMITS, matchesKeyword } from "../../../../chat";
import { drive } from "../../../sdk";
import type { ChatConversation } from "../../../../types";
import { isImageNode } from "../logic";
import { errorText, state } from "../store";
import type { DriveNode } from "../types";

const props = defineProps<{ nodes?: DriveNode[]; text?: string; initialId?: string | null }>();
const files = computed(() => props.nodes ?? []);
const summary = computed(() => props.text ?? files.value.map(node => node.name).join("、"));
const emit = defineEmits<{ close: []; done: [name: string] }>();

const conversations = ref<ChatConversation[]>([]);
const keyword = ref("");
const targetId = ref(props.initialId ?? "");
const loading = ref(true);
const busy = ref(false);
const sent = ref(0);
const error = ref("");

const kindLabel = (item: ChatConversation) => {
  if (item.kind === "direct") return "私聊";
  if (item.kind === "transfer") return "自己";
  return item.kind === "group" ? `${item.memberCount} 人` : "公共";
};
// 对方账号已删除的私聊不能发送。
const usable = computed(() => conversations.value.filter(item => item.kind !== "direct" || item.peer));
const visible = computed(() => usable.value.filter(item => matchesKeyword(keyword.value, item.name, item.peer?.username)));
const target = computed(() => usable.value.find(item => item.id === targetId.value));

// 重试时沿用同一个消息 ID，网络中断但其实已送达的不会重复发送。
let messageIds: string[] = [];
watch(
  targetId,
  () => {
    sent.value = 0;
    messageIds = props.text ? [crypto.randomUUID()] : files.value.map(() => crypto.randomUUID());
  },
  { immediate: true }
);

onMounted(async () => {
  try {
    conversations.value = await drive.conversations();
  } catch (caught) {
    error.value = errorText(caught);
  } finally {
    loading.value = false;
  }
});

const send = async () => {
  if (!target.value || busy.value) return;
  const { id, name } = target.value;
  const limits = state.status?.fileLimits ?? DEFAULT_FILE_LIMITS;
  busy.value = true;
  error.value = "";
  try {
    if (props.text) await drive.sendText(id, props.text, messageIds[0]);
    // 失败后重试从没发出去的那个接着发。
    for (; sent.value < files.value.length; sent.value += 1) {
      const node = files.value[sent.value];
      if (!node.file?.available) continue;
      const kind = isImageNode(node) && node.size <= limits.imageMaxBytes ? "image" : "file";
      await drive.sendFile(id, node.file, node.name, kind, messageIds[sent.value]);
    }
    emit("done", name);
    emit("close");
  } catch (caught) {
    error.value = props.text ? `发送失败：${errorText(caught)}` : `「${files.value[sent.value]?.name}」发送失败：${errorText(caught)}`;
  } finally {
    busy.value = false;
  }
};
</script>
