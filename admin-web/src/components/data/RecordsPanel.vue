<template>
  <div>
    <div class="toolbar">
      <input v-model="filters.q" class="input search" placeholder="搜索提醒内容" />
      <select v-model="filters.type" class="select">
        <option value="">全部来源</option>
        <option v-for="(text, key) in RECORD_TYPE_LABELS" :key="key" :value="key">{{ text }}</option>
      </select>
      <select v-model="filters.action" class="select">
        <option value="">全部结果</option>
        <option v-for="(text, key) in RECORD_ACTION_LABELS" :key="key" :value="key">{{ text }}</option>
      </select>
      <label class="field inline">
        <span class="field-label">从</span>
        <input v-model="fromInput" class="input" type="datetime-local" />
      </label>
      <label class="field inline">
        <span class="field-label">到</span>
        <input v-model="toInput" class="input" type="datetime-local" />
      </label>
      <span class="spacer" />
      <select v-if="canEdit" v-model="cleanupMonths" class="select" aria-label="清理范围">
        <option :value="3">3 个月前</option>
        <option :value="6">半年前</option>
        <option :value="12">一年前</option>
      </select>
      <button v-if="canEdit" class="btn btn-danger" type="button" @click="cleanup">清理</button>
      <button class="btn" type="button" :disabled="loading" @click="reload">刷新</button>
    </div>

    <BatchBar v-if="canEdit" :count="selection.ids.value.length" @clear="selection.clear">
      <button class="btn btn-sm btn-danger" type="button" :disabled="batch.busy.value" @click="runBatch('delete')">删除</button>
    </BatchBar>

    <div class="table-wrap">
      <table class="table">
        <thead>
          <tr>
            <th v-if="canEdit" class="col-check">
              <input type="checkbox" :checked="selection.allSelected.value" aria-label="全选本页" @change="selection.toggleAll" />
            </th>
            <th>内容</th>
            <th>来源</th>
            <th>处理结果</th>
            <th>触发时间</th>
            <th>关闭时间</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="!items.length">
            <td :colspan="canEdit ? 6 : 5" class="table-empty">{{ loading ? "加载中…" : "没有符合条件的提醒记录" }}</td>
          </tr>
          <tr v-for="row in items" :key="row.id" :class="{ 'is-selected': selection.selected.value.has(row.id) }">
            <td v-if="canEdit" class="col-check">
              <input type="checkbox" :checked="selection.selected.value.has(row.id)" @change="selection.toggle(row.id)" />
            </td>
            <td><div class="cell-title clamp-2">{{ row.description }}</div></td>
            <td>{{ label(RECORD_TYPE_LABELS, row.type) }}</td>
            <td><span class="chip">{{ label(RECORD_ACTION_LABELS, row.action) }}</span></td>
            <td class="cell-time">{{ formatBusinessTime(row.triggerTime) }}</td>
            <td class="cell-time">{{ formatBusinessTime(row.closeTime) }}</td>
          </tr>
        </tbody>
      </table>
    </div>
    <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import BatchBar from "./BatchBar.vue";
import Pagination from "../Pagination.vue";
import { dataApi } from "../../api/endpoints";
import { useBatchAction } from "../../composables/useBatchAction";
import { useConfirm } from "../../composables/useConfirm";
import { usePagedList } from "../../composables/usePagedList";
import { useSelection } from "../../composables/useSelection";
import { useToast } from "../../composables/useToast";
import type { DataBatchAction } from "../../types";
import { formatBusinessTime, fromDatetimeLocal, monthsAgo } from "../../utils/format";
import { label, RECORD_ACTION_LABELS, RECORD_TYPE_LABELS } from "../../utils/labels";

const props = defineProps<{ userId: string; canEdit: boolean }>();
const emit = defineEmits<{ changed: [] }>();

const toast = useToast();
const { confirm } = useConfirm();
const fromInput = ref("");
const toInput = ref("");
const cleanupMonths = ref(6);

const { filters, items, total, page, pageSize, loading, reload } = usePagedList(
  (query) => dataApi.records(props.userId, query),
  { q: "", type: "", action: "", from: "", to: "" }
);
watch(fromInput, (value) => (filters.from = fromDatetimeLocal(value)));
watch(toInput, (value) => (filters.to = fromDatetimeLocal(value)));

const selection = useSelection(items);
const batch = useBatchAction((ids, action) => dataApi.batchRecords(props.userId, ids, action));

async function runBatch(action: DataBatchAction) {
  if (await batch.execute(selection.ids.value, action, "提醒记录")) {
    selection.clear();
    await reload();
    emit("changed");
  }
}

async function cleanup() {
  const before = monthsAgo(cleanupMonths.value);
  const ok = await confirm({
    title: "清理提醒记录",
    message: `将把触发时间早于 ${formatBusinessTime(before)} 的全部提醒记录移入回收站。`,
    confirmText: "清理",
    danger: true
  });
  if (!ok) return;
  try {
    const { affected } = await dataApi.cleanupRecords(props.userId, before);
    toast.success(`已清理 ${affected} 条提醒记录`);
    await reload();
    emit("changed");
  } catch (error) {
    toast.error(error);
  }
}

onMounted(reload);
</script>

<style scoped>
.field.inline {
  flex-direction: row;
  align-items: center;
  gap: 6px;
}
</style>
