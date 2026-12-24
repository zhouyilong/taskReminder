<template>
  <Modal :open="ui.trash" title="最近删除" hide-footer @close="ui.trash = false">
    <div class="fam-form">
      <p class="fam-faint">删除后保留 30 天，恢复时会带回原来的完成情况。</p>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <p v-else-if="loading" class="fam-faint">正在加载…</p>
      <p v-else-if="!entries.length" class="fam-faint">没有最近删除的内容</p>
      <div v-for="entry in entries" :key="entry.id" class="fam-trash-row">
        <span class="fam-trash-text">
          <strong>{{ entry.title }}</strong>
          <span class="fam-faint">
            {{ entry.kind === "event" ? "日程" : "待办" }}<template v-if="entry.startDate"> · {{ whenText(entry, entry.startDate, entry.endDate, today) }}</template>
            · {{ momentText(entry.deletedAt, today) }}由{{ personOf(entry.updatedBy)?.name ?? "家人" }}删除
          </span>
        </span>
        <button type="button" class="button secondary fam-sm" :disabled="readonly" @click="restore(entry.id)">恢复</button>
      </div>
      <div class="fam-row fam-end"><button type="button" class="button secondary" @click="ui.trash = false">关闭</button></div>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { momentText, whenText } from "../logic";
import { errorText, loadTrash, personOf, readonly, restoreEntry, today } from "../store";
import type { FamilyEntry } from "../types";
import { run, ui } from "../view";

const entries = ref<FamilyEntry[]>([]);
const loading = ref(false);
const error = ref("");

watch(
  () => ui.trash,
  async open => {
    if (!open) return;
    entries.value = [];
    error.value = "";
    loading.value = true;
    try {
      entries.value = await loadTrash();
    } catch (err) {
      error.value = errorText(err);
    } finally {
      loading.value = false;
    }
  }
);

const restore = async (id: string) => {
  if (await run(() => restoreEntry(id), "已恢复")) entries.value = entries.value.filter(entry => entry.id !== id);
};
</script>
