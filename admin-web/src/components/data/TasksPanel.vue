<template>
  <div>
    <div class="toolbar">
      <input v-model="filters.q" class="input search" placeholder="搜索内容或便签正文" />
      <select v-model="filters.status" class="select">
        <option value="">全部状态</option>
        <option value="pending">未完成</option>
        <option value="completed">已完成</option>
      </select>
      <input v-model="filters.tag" class="input" placeholder="标签" style="max-width: 120px" />
      <input v-model="filters.project" class="input" placeholder="项目" style="max-width: 120px" />
      <select v-model="filters.priority" class="select">
        <option value="">全部优先级</option>
        <option v-for="option in PRIORITY_OPTIONS" :key="option.value" :value="String(option.value)">优先级：{{ option.label }}</option>
      </select>
      <label class="check"><input v-model="urgentOnly" type="checkbox" />仅加急</label>
      <select v-model="filters.sort" class="select">
        <option value="updated">按更新时间</option>
        <option value="created">按创建时间</option>
        <option value="reminder">按提醒时间</option>
        <option value="due">按截止时间</option>
      </select>
      <span class="spacer" />
      <button class="btn" type="button" :disabled="loading" @click="reload">刷新</button>
    </div>

    <BatchBar v-if="canEdit" :count="selection.ids.value.length" @clear="selection.clear">
      <button class="btn btn-sm" type="button" :disabled="batch.busy.value" @click="runBatch('complete')">标记完成</button>
      <button class="btn btn-sm" type="button" :disabled="batch.busy.value" @click="runBatch('uncomplete')">取消完成</button>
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
            <th>状态</th>
            <th>提醒时间</th>
            <th>截止时间</th>
            <th>更新时间</th>
            <th class="col-actions">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="!items.length">
            <td :colspan="canEdit ? 7 : 6" class="table-empty">{{ loading ? "加载中…" : "没有符合条件的待办" }}</td>
          </tr>
          <tr v-for="task in items" :key="task.id" :class="{ 'is-selected': selection.selected.value.has(task.id) }">
            <td v-if="canEdit" class="col-check">
              <input type="checkbox" :checked="selection.selected.value.has(task.id)" @change="selection.toggle(task.id)" />
            </td>
            <td>
              <div class="cell-title clamp-2" :class="{ done: task.status === 'COMPLETED' }">{{ task.description }}</div>
              <div class="chips" style="margin-top: 4px">
                <span v-if="task.urgent" class="chip is-danger">加急</span>
                <span v-if="task.priority > 0" class="chip is-warning">优先级 {{ priorityLabel(task.priority) }}</span>
                <span v-if="task.project" class="chip is-violet">@{{ task.project }}</span>
                <span v-for="tag in splitTags(task.tags)" :key="tag" class="chip">#{{ tag }}</span>
                <span v-if="task.stickyContent.trim()" class="chip is-primary">便签</span>
              </div>
            </td>
            <td>
              <span class="chip" :class="task.status === 'COMPLETED' ? 'is-success' : ''">{{ label(TASK_STATUS_LABELS, task.status) }}</span>
            </td>
            <td class="cell-time">{{ formatBusinessTime(task.reminderTime) }}</td>
            <td class="cell-time">{{ formatBusinessTime(task.dueAt) }}</td>
            <td class="cell-time">{{ formatBusinessTime(task.updatedAt ?? task.createdAt) }}</td>
            <td class="col-actions">
              <button class="btn btn-sm" type="button" @click="editing = task">{{ canEdit ? "编辑" : "查看" }}</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />

    <TaskEditModal :user-id="userId" :task="editing" :can-edit="canEdit" @close="editing = null" @saved="onSaved" />
  </div>
</template>

<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import BatchBar from "./BatchBar.vue";
import TaskEditModal from "./TaskEditModal.vue";
import Pagination from "../Pagination.vue";
import { dataApi } from "../../api/endpoints";
import { useBatchAction } from "../../composables/useBatchAction";
import { usePagedList } from "../../composables/usePagedList";
import { useSelection } from "../../composables/useSelection";
import type { DataBatchAction, TaskRow } from "../../types";
import { formatBusinessTime, splitTags } from "../../utils/format";
import { label, PRIORITY_OPTIONS, priorityLabel, TASK_STATUS_LABELS } from "../../utils/labels";

const props = defineProps<{ userId: string; canEdit: boolean }>();
const emit = defineEmits<{ changed: [] }>();

const editing = ref<TaskRow | null>(null);
const urgentOnly = ref(false);

const { filters, items, total, page, pageSize, loading, reload } = usePagedList(
  (query) => dataApi.tasks(props.userId, query),
  { q: "", status: "", tag: "", project: "", priority: "", urgent: "", sort: "updated" }
);
watch(urgentOnly, (value) => (filters.urgent = value ? "true" : ""));

const selection = useSelection(items);
const batch = useBatchAction((ids, action) => dataApi.batchTasks(props.userId, ids, action));

async function runBatch(action: DataBatchAction) {
  if (await batch.execute(selection.ids.value, action, "待办")) {
    selection.clear();
    await reload();
    emit("changed");
  }
}

function onSaved() {
  editing.value = null;
  void reload();
  emit("changed");
}

onMounted(reload);
</script>

<style scoped>
.done {
  color: var(--text-muted);
  text-decoration: line-through;
}
</style>
