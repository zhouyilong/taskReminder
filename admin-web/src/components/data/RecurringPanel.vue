<template>
  <div>
    <div class="toolbar">
      <input v-model="filters.q" class="input search" placeholder="搜索提醒内容" />
      <select v-model="filters.paused" class="select">
        <option value="">全部状态</option>
        <option value="false">运行中</option>
        <option value="true">已暂停</option>
      </select>
      <select v-model="filters.repeatMode" class="select">
        <option value="">全部模式</option>
        <option v-for="(text, key) in REPEAT_MODE_LABELS" :key="key" :value="key">{{ text }}</option>
      </select>
      <input v-model="filters.tag" class="input" placeholder="标签" style="max-width: 120px" />
      <select v-model="filters.sort" class="select">
        <option value="updated">按更新时间</option>
        <option value="next">按下次触发</option>
        <option value="created">按创建时间</option>
      </select>
      <span class="spacer" />
      <button class="btn" type="button" :disabled="loading" @click="reload">刷新</button>
    </div>

    <BatchBar v-if="canEdit" :count="selection.ids.value.length" @clear="selection.clear">
      <button class="btn btn-sm" type="button" :disabled="batch.busy.value" @click="runBatch('pause')">暂停</button>
      <button class="btn btn-sm" type="button" :disabled="batch.busy.value" @click="runBatch('resume')">恢复运行</button>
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
            <th>重复规则</th>
            <th>下次触发</th>
            <th>状态</th>
            <th>更新时间</th>
            <th class="col-actions">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-if="!items.length">
            <td :colspan="canEdit ? 7 : 6" class="table-empty">{{ loading ? "加载中…" : "没有符合条件的循环提醒" }}</td>
          </tr>
          <tr v-for="row in items" :key="row.id" :class="{ 'is-selected': selection.selected.value.has(row.id) }">
            <td v-if="canEdit" class="col-check">
              <input type="checkbox" :checked="selection.selected.value.has(row.id)" @change="selection.toggle(row.id)" />
            </td>
            <td>
              <div class="cell-title clamp-2">{{ row.description }}</div>
              <div class="chips" style="margin-top: 4px">
                <span v-for="tag in splitTags(row.tags)" :key="tag" class="chip">#{{ tag }}</span>
                <span v-if="row.tempTrigger" class="chip is-warning">临时提醒 {{ formatBusinessTime(row.tempTrigger) }}</span>
              </div>
            </td>
            <td>{{ describeRepeatRule(row) }}</td>
            <td class="cell-time">{{ formatBusinessTime(row.nextTrigger) }}</td>
            <td>
              <span class="chip" :class="row.isPaused ? 'is-warning' : 'is-success'">{{ row.isPaused ? "已暂停" : "运行中" }}</span>
            </td>
            <td class="cell-time">{{ formatBusinessTime(row.updatedAt ?? row.createdAt) }}</td>
            <td class="col-actions">
              <button class="btn btn-sm" type="button" @click="open(row)">{{ canEdit ? "编辑" : "查看" }}</button>
            </td>
          </tr>
        </tbody>
      </table>
    </div>
    <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />

    <Modal :open="Boolean(editing)" :title="canEdit ? '编辑循环提醒' : '循环提醒详情'" size="md" @close="editing = null">
      <form v-if="editing" id="recurring-form" class="stack" @submit.prevent="save">
        <p class="notice is-info">Web 后台不修改重复规则；如需调整时间或频率，请在桌面端编辑。</p>
        <label class="field">
          <span class="field-label">内容</span>
          <textarea v-model="draft.description" class="textarea" rows="2" :disabled="!canEdit" required />
        </label>
        <label class="field">
          <span class="field-label">标签（逗号或空格分隔）</span>
          <input v-model="draft.tags" class="input" :disabled="!canEdit" />
        </label>
        <label class="check">
          <input v-model="draft.isPaused" type="checkbox" :disabled="!canEdit" />
          暂停该循环提醒
        </label>
        <dl class="kv">
          <dt>重复规则</dt>
          <dd>{{ describeRepeatRule(editing) }}</dd>
          <dt>模式</dt>
          <dd>{{ label(REPEAT_MODE_LABELS, editing.repeatMode) }}</dd>
          <dt>下次触发</dt>
          <dd>{{ formatBusinessTime(editing.nextTrigger) }}</dd>
          <dt>上次触发</dt>
          <dd>{{ formatBusinessTime(editing.lastTriggered) }}</dd>
          <dt>结束条件</dt>
          <dd>{{ endCondition(editing) }}</dd>
          <dt>ID</dt>
          <dd class="mono">{{ editing.id }}</dd>
        </dl>
        <p v-if="error" class="notice is-danger">{{ error }}</p>
      </form>
      <template #footer>
        <button class="btn" type="button" @click="editing = null">{{ canEdit ? "取消" : "关闭" }}</button>
        <button v-if="canEdit" class="btn btn-primary" type="submit" form="recurring-form" :disabled="saving">保存</button>
      </template>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import BatchBar from "./BatchBar.vue";
import Modal from "../Modal.vue";
import Pagination from "../Pagination.vue";
import { dataApi } from "../../api/endpoints";
import { ApiError, errorMessage } from "../../api/client";
import { useBatchAction } from "../../composables/useBatchAction";
import { usePagedList } from "../../composables/usePagedList";
import { useSelection } from "../../composables/useSelection";
import { useToast } from "../../composables/useToast";
import type { DataBatchAction, RecurringPatch, RecurringRow } from "../../types";
import { formatBusinessTime, parseTagInput, splitTags } from "../../utils/format";
import { describeRepeatRule, label, REPEAT_MODE_LABELS } from "../../utils/labels";

const props = defineProps<{ userId: string; canEdit: boolean }>();
const emit = defineEmits<{ changed: [] }>();

const toast = useToast();
const editing = ref<RecurringRow | null>(null);
const saving = ref(false);
const error = ref("");
const draft = reactive({ description: "", tags: "", isPaused: false });

const { filters, items, total, page, pageSize, loading, reload } = usePagedList(
  (query) => dataApi.recurring(props.userId, query),
  { q: "", paused: "", repeatMode: "", tag: "", sort: "updated" }
);
const selection = useSelection(items);
const batch = useBatchAction((ids, action) => dataApi.batchRecurring(props.userId, ids, action));

function endCondition(row: RecurringRow) {
  const parts = [];
  if (row.endsOn) parts.push(`${row.endsOn} 结束`);
  if (row.remainingCount !== null) parts.push(`剩余 ${row.remainingCount} 次`);
  return parts.join("，") || "无";
}

function open(row: RecurringRow) {
  editing.value = row;
  error.value = "";
  Object.assign(draft, { description: row.description, tags: splitTags(row.tags).join(", "), isPaused: row.isPaused });
}

async function save() {
  const row = editing.value;
  if (!row) return;
  const patch: RecurringPatch = { expectedUpdatedAt: row.updatedAt };
  if (draft.description.trim() !== row.description) patch.description = draft.description.trim();
  const tags = parseTagInput(draft.tags);
  if (tags.join(",") !== splitTags(row.tags).join(",")) patch.tags = tags;
  if (draft.isPaused !== row.isPaused) patch.isPaused = draft.isPaused;
  if (Object.keys(patch).length === 1) {
    editing.value = null;
    return;
  }
  saving.value = true;
  try {
    await dataApi.updateRecurring(props.userId, row.id, patch);
    toast.success("已保存，修改会实时同步到该账号的桌面端");
    editing.value = null;
    await reload();
    emit("changed");
  } catch (e) {
    error.value =
      e instanceof ApiError && e.status === 409 ? "该循环提醒刚被用户在桌面端修改过，请关闭后刷新列表再编辑。" : errorMessage(e);
  } finally {
    saving.value = false;
  }
}

async function runBatch(action: DataBatchAction) {
  if (await batch.execute(selection.ids.value, action, "循环提醒")) {
    selection.clear();
    await reload();
    emit("changed");
  }
}

onMounted(reload);
</script>
