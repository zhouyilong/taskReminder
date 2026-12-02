<template>
  <div>
    <div class="toolbar">
      <div class="segmented">
        <button
          v-for="option in kinds"
          :key="option.value"
          type="button"
          class="seg"
          :class="{ 'is-active': kind === option.value }"
          @click="kind = option.value"
        >
          {{ option.label }}<span class="faint"> {{ option.count }}</span>
        </button>
      </div>
      <input v-model="filters.q" class="input search" placeholder="搜索内容" />
      <span class="spacer" />
      <button class="btn" type="button" :disabled="loading" @click="reload">刷新</button>
    </div>
    <p class="faint" style="margin: -4px 0 12px">桌面端会在保留期后自动清除回收站条目；永久删除后无法恢复。</p>

    <BatchBar v-if="canEdit" :count="selection.ids.value.length" @clear="selection.clear">
      <button class="btn btn-sm" type="button" :disabled="batch.busy.value" @click="runBatch('restore')">恢复</button>
      <button class="btn btn-sm btn-danger" type="button" :disabled="batch.busy.value" @click="runBatch('purge')">永久删除</button>
    </BatchBar>

    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th v-if="canEdit" class="col-check">
              <input type="checkbox" :checked="selection.allSelected.value" aria-label="全选本页" @change="selection.toggleAll" />
            </th>
            <th>内容</th>
            <th>删除时间</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="!items.length">
            <td :colspan="canEdit ? 3 : 2" class="table-empty">{{ loading ? "加载中…" : "回收站是空的" }}</td>
          </tr>
          <tr v-for="row in items" :key="row.id" :class="{ 'is-selected': selection.selected.value.has(row.id) }">
            <td v-if="canEdit" class="col-check">
              <input type="checkbox" :checked="selection.selected.value.has(row.id)" @change="selection.toggle(row.id)" />
            </td>
            <td><div class="cell-title clamp-2">{{ row.description }}</div></td>
            <td class="cell-time">{{ formatBusinessTime(row.deletedAt) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import BatchBar from "./BatchBar.vue";
import Pagination from "../Pagination.vue";
import { dataApi } from "../../api/endpoints";
import type { QueryValue } from "../../api/client";
import { useBatchAction } from "../../composables/useBatchAction";
import { usePagedList } from "../../composables/usePagedList";
import { useSelection } from "../../composables/useSelection";
import type { DataBatchAction, PagedResponse, UserDataSummary } from "../../types";
import { formatBusinessTime } from "../../utils/format";

type Kind = "tasks" | "recurring" | "records";
interface TrashRow {
  id: string;
  description: string;
  deletedAt: string | null;
}

const props = defineProps<{ userId: string; canEdit: boolean; summary: UserDataSummary | null }>();
const emit = defineEmits<{ changed: [] }>();

const kind = ref<Kind>("tasks");
const kinds = computed(() => [
  { value: "tasks" as Kind, label: "待办", count: props.summary?.trashTaskCount ?? "" },
  { value: "recurring" as Kind, label: "循环提醒", count: props.summary?.trashRecurringCount ?? "" },
  { value: "records" as Kind, label: "提醒记录", count: props.summary?.trashRecordCount ?? "" }
]);

function fetcher(query: Record<string, QueryValue>): Promise<PagedResponse<TrashRow>> {
  const q = { ...query, deleted: "trash" };
  if (kind.value === "recurring") return dataApi.recurring(props.userId, q);
  if (kind.value === "records") return dataApi.records(props.userId, q);
  return dataApi.tasks(props.userId, q);
}

const { filters, items, total, page, pageSize, loading, reload } = usePagedList(fetcher, { q: "" });
const selection = useSelection(items);
const batch = useBatchAction((ids, action) => {
  if (kind.value === "recurring") return dataApi.batchRecurring(props.userId, ids, action);
  if (kind.value === "records") return dataApi.batchRecords(props.userId, ids, action);
  return dataApi.batchTasks(props.userId, ids, action);
});

watch(kind, () => {
  selection.clear();
  page.value = 1;
  void reload();
});

async function runBatch(action: DataBatchAction) {
  const noun = { tasks: "待办", recurring: "循环提醒", records: "提醒记录" }[kind.value];
  if (await batch.execute(selection.ids.value, action, noun)) {
    selection.clear();
    await reload();
    emit("changed");
  }
}

onMounted(reload);
</script>

<style scoped>
.segmented {
  display: inline-flex;
  padding: 2px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-xs);
  background: var(--bg-muted);
}

.seg {
  padding: 4px 12px;
  border: none;
  border-radius: 6px;
  background: transparent;
  color: var(--text-muted);
  font: inherit;
  cursor: pointer;
}

.seg.is-active {
  background: var(--bg-surface);
  color: var(--text-title);
  font-weight: var(--weight-semibold);
}
</style>
