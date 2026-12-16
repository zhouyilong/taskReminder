<template>
  <Modal :open="true" title="从微盘选择" size="wide" hide-footer @close="emit('close')">
    <DriveGate>
      <div class="drv-picker">
        <select v-model="key" class="input" aria-label="选择微盘">
          <option v-for="space in state.spaces" :key="space.key" :value="space.key">{{ space.name }}（{{ space.fileCount }}）</option>
        </select>
        <DriveBrowser :key="key" v-model:picked="picked" :space-key="key" picking compact />
        <div class="drv-modal-actions">
          <span class="drv-faint">{{ picked.length ? `已选 ${picked.length} 个文件` : "点击文件选中，可多选" }}</span>
          <span class="drv-spacer"></span>
          <button type="button" class="button secondary" @click="emit('close')">取消</button>
          <button type="button" class="button" :disabled="!picked.length" @click="confirm">添加到草稿</button>
        </div>
      </div>
    </DriveGate>
  </Modal>
</template>

<script setup lang="ts">
// 聊天输入框“从微盘选择”：选中的文件作为待发送附件放进草稿。
import { ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { state } from "../store";
import { PERSONAL_KEY, type DriveNode } from "../types";
import DriveBrowser from "./DriveBrowser.vue";
import DriveGate from "./DriveGate.vue";

const props = defineProps<{ conversationId: string }>();
const emit = defineEmits<{ close: []; pick: [key: string, nodes: DriveNode[]] }>();

// 本会话微盘里有文件就从它开始，否则打开我的微盘。
const key = ref(PERSONAL_KEY);
const picked = ref<DriveNode[]>([]);
let decided = false;
watch(
  () => [state.phase, state.spaces] as const,
  ([phase, spaces]) => {
    if (decided || phase !== "ready") return;
    decided = true;
    if (spaces.some(space => space.key === props.conversationId && space.fileCount)) key.value = props.conversationId;
  },
  { immediate: true }
);
watch(key, () => (picked.value = []));

const confirm = () => {
  emit("pick", key.value, picked.value);
  emit("close");
};
</script>
