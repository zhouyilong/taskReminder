<template>
  <div class="drv-pane">
    <div class="drv-tools">
      <span class="drv-faint">删除的内容会保留一段时间（默认 30 天），到期后自动彻底删除；回收站同样占用空间。</span>
      <span class="drv-spacer"></span>
      <button v-if="manageable.length" type="button" class="button ghost drv-sm is-danger" @click="confirming = manageable.map(node => node.id)">清空</button>
    </div>
    <div class="drv-scroll">
      <p v-if="error" class="drv-hint drv-error" role="alert">
        {{ error }} <button type="button" class="button ghost drv-sm" @click="load">重试</button>
      </p>
      <p v-else-if="!nodes.length" class="drv-hint">{{ loading ? "正在加载…" : "回收站是空的" }}</p>
      <ul class="drv-list">
        <li v-for="node in nodes" :key="node.id" class="drv-row">
          <span class="drv-main is-static" :title="node.name">
            <FileThumb :name="node.name" :folder="node.kind === 'folder'" />
            <span class="drv-text">
              <span class="drv-name">{{ node.name }}</span>
              <span class="drv-faint drv-ellipsis">{{ formatFileSize(node.size) }} · {{ node.deletedByName }} 删除于 {{ formatListTime(node.deletedAt ?? null) }}</span>
            </span>
          </span>
          <template v-if="node.canManage">
            <button type="button" class="button secondary drv-sm" @click="run(() => restoreNodes(spaceKey, [node.id]), '已恢复')">恢复</button>
            <button type="button" class="button ghost drv-sm is-danger" @click="confirming = [node.id]">彻底删除</button>
          </template>
        </li>
      </ul>
    </div>
    <Modal :open="Boolean(confirming)" title="彻底删除" hide-footer @close="confirming = null">
      <p class="drv-confirm">彻底删除{{ confirming?.length === 1 ? "这一项" : `这 ${confirming?.length ?? 0} 项` }}后无法恢复，确定吗？</p>
      <div class="drv-modal-actions">
        <span class="drv-spacer"></span>
        <button type="button" class="button secondary" @click="confirming = null">取消</button>
        <button type="button" class="button is-danger" @click="purge">彻底删除</button>
      </div>
    </Modal>
    <div v-if="toast" class="drv-toast" role="status">{{ toast }}</div>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { formatFileSize, formatListTime } from "../../../../chat";
import { useNotice } from "../actions";
import { errorText, loadTrash, purgeNodes, restoreNodes, state } from "../store";
import type { DriveNode } from "../types";
import FileThumb from "./FileThumb.vue";

const props = defineProps<{ spaceKey: string }>();
const { toast, run } = useNotice();
const nodes = ref<DriveNode[]>([]);
const loading = ref(false);
const error = ref("");
const confirming = ref<string[] | null>(null);
const manageable = computed(() => nodes.value.filter(node => node.canManage));

let sequence = 0;
const load = async () => {
  const current = ++sequence;
  loading.value = true;
  error.value = "";
  try {
    const list = await loadTrash(props.spaceKey);
    if (current === sequence) nodes.value = list;
  } catch (caught) {
    if (current === sequence) error.value = `读取回收站失败：${errorText(caught)}`;
  } finally {
    if (current === sequence) loading.value = false;
  }
};
onMounted(load);
watch(() => state.revision, load);

const purge = () => {
  const ids = confirming.value ?? [];
  confirming.value = null;
  void run(() => purgeNodes(props.spaceKey, ids), "已彻底删除");
};
</script>
