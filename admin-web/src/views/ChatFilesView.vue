<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">聊天文件</h1>
        <p class="page-subtitle">
          聊天中发送的图片与文件，同一内容只存一份。删除后消息保留，客户端显示“文件已被清理”。
        </p>
      </div>
      <button class="btn" type="button" :disabled="loading" @click="refresh">刷新</button>
    </div>

    <div class="files-overview">
      <section class="card overview-main" aria-label="存储总览">
        <div class="overview-head">
          <span class="overview-icon"><Icon name="data" :size="18" /></span>
          <div class="overview-head-text">
            <span class="overview-label">存储占用</span>
            <span class="overview-sub">
              共 {{ stats?.totalCount ?? 0 }} 个文件<template v-if="stats?.lastUploadedAt"> · 最近上传 {{ formatRelative(stats.lastUploadedAt) }}</template>
            </span>
          </div>
        </div>
        <div class="overview-total">{{ stats ? formatBytes(stats.totalBytes) : "—" }}</div>
        <div class="usage-bar" role="img" :aria-label="usageLabel">
          <span
            v-for="segment in segments"
            :key="segment.key"
            class="usage-segment"
            :class="`is-${segment.key}`"
            :style="{ width: `${segment.percent}%` }"
          />
        </div>
        <ul class="usage-legend">
          <li v-for="segment in segments" :key="segment.key">
            <span class="legend-dot" :class="`is-${segment.key}`" />
            <span class="legend-name">{{ segment.label }}</span>
            <span class="legend-value">{{ formatBytes(segment.bytes) }}</span>
            <span class="legend-meta">{{ segment.count }} 个 · {{ segment.percent }}%</span>
          </li>
        </ul>
        <div class="orphan-line">
          <span class="orphan-text">
            未被消息引用 <strong>{{ stats?.orphanCount ?? 0 }}</strong> 个 · {{ formatBytes(stats?.orphanBytes ?? 0) }}
          </span>
          <span class="orphan-meter" aria-hidden="true">
            <span class="orphan-meter-fill" :style="{ width: `${orphanPercent}%` }" />
          </span>
          <span class="orphan-percent">{{ orphanPercent }}%</span>
        </div>
        <p class="overview-hint">未引用：撤回、过期清理或上传后未发送的文件。</p>
      </section>

      <section class="card side-card cleanable-card" :class="{ 'is-empty': !stats?.cleanableCount }" aria-label="可清理">
        <span class="side-label">可清理</span>
        <span class="side-value">{{ stats ? formatBytes(stats.cleanableBytes) : "—" }}</span>
        <span class="side-meta">{{ stats?.cleanableCount ?? 0 }} 个未引用且上传超过 24 小时</span>
        <button
          v-if="stats?.cleanableCount"
          class="btn btn-sm btn-danger side-action"
          type="button"
          :disabled="cleaning"
          @click="cleanup"
        >
          {{ cleaning ? "清理中…" : "一键清理" }}
        </button>
        <span v-else class="side-ok side-action"><Icon name="check" :size="14" />没有需要清理的文件</span>
      </section>

      <section class="card side-card" aria-label="近 7 天上传">
        <span class="side-label">近 7 天上传</span>
        <span class="side-value">{{ stats?.recentCount ?? "—" }}<small v-if="stats?.recentCount !== undefined"> 个</small></span>
        <span class="side-meta">{{ formatBytes(stats?.recentBytes ?? 0) }}</span>
      </section>

      <section class="card side-card" aria-label="上传上限">
        <span class="side-label">上传上限</span>
        <div class="limit-rows">
          <span class="limit-row"><span class="chip">图片</span>{{ stats ? formatBytes(stats.imageMaxBytes) : "—" }}</span>
          <span class="limit-row"><span class="chip">文件</span>{{ stats ? formatBytes(stats.fileMaxBytes) : "—" }}</span>
        </div>
        <span class="side-meta mono" title="云端服务的环境变量">CHAT_IMAGE_MAX_MB / CHAT_FILE_MAX_MB</span>
      </section>
    </div>

    <section class="card card-body">
      <div class="toolbar">
        <input v-model="filters.keyword" class="input search" placeholder="文件名或哈希前缀" />
        <select v-model="filters.kind" class="select" aria-label="类型">
          <option value="">全部类型</option>
          <option value="image">图片</option>
          <option value="file">文件</option>
        </select>
        <label class="check-label">
          <input v-model="filters.orphan" type="checkbox" />
          只看未引用
        </label>
        <select v-model="filters.sort" class="select" aria-label="排序">
          <option value="created">最新上传</option>
          <option value="size">体积最大</option>
        </select>
      </div>

      <div v-if="selection.ids.value.length" class="batch-bar">
        <span>已选 {{ selection.ids.value.length }} 个文件</span>
        <button class="btn btn-sm btn-danger" type="button" :disabled="deleting" @click="removeSelected">删除</button>
        <button class="btn btn-sm" type="button" @click="selection.clear">取消选择</button>
      </div>

      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th class="col-check">
                <input type="checkbox" :checked="selection.allSelected.value" aria-label="全选本页" @change="selection.toggleAll" />
              </th>
              <th>文件</th>
              <th>大小</th>
              <th>上传者</th>
              <th>引用</th>
              <th>上传时间</th>
              <th class="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="!items.length">
              <td colspan="7" class="table-empty">{{ loading ? "加载中…" : "没有符合条件的文件" }}</td>
            </tr>
            <tr v-for="row in items" :key="row.id" :class="{ 'is-selected': selection.selected.value.has(row.id) }">
              <td class="col-check">
                <input type="checkbox" :checked="selection.selected.value.has(row.id)" @change="selection.toggle(row.id)" />
              </td>
              <td>
                <div class="file-cell">
                  <span class="chip">{{ row.kind === "image" ? "图片" : "文件" }}</span>
                  <span class="cell-title file-name" :title="row.name">{{ row.name || "未命名" }}</span>
                </div>
                <div class="cell-muted mono" :title="row.sha256">{{ row.sha256.slice(0, 16) }}…</div>
              </td>
              <td class="cell-time">{{ formatBytes(row.size) }}</td>
              <td>{{ row.uploaderName ?? "已删除账号" }}</td>
              <td>
                <span v-if="row.refCount" class="chip">{{ row.refCount }} 条消息</span>
                <span v-else class="chip is-warning">未引用</span>
                <div v-if="row.lastReferencedAt" class="cell-muted">最近 {{ formatDateTime(row.lastReferencedAt) }}</div>
              </td>
              <td class="cell-time">{{ formatDateTime(row.createdAt) }}</td>
              <td class="col-actions">
                <button v-if="row.kind === 'image'" class="btn btn-sm" type="button" @click="preview(row)">预览</button>
                <button class="btn btn-sm" type="button" @click="download(row)">下载</button>
                <button class="btn btn-sm btn-danger" type="button" @click="remove(row)">删除</button>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />
    </section>

    <Modal :open="Boolean(previewUrl)" :title="previewName" size="lg" @close="closePreview">
      <img v-if="previewUrl" :src="previewUrl" :alt="previewName" class="preview-image" />
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Icon from "../components/Icon.vue";
import Modal from "../components/Modal.vue";
import Pagination from "../components/Pagination.vue";
import { chatFilesApi } from "../api/endpoints";
import { useConfirm } from "../composables/useConfirm";
import { usePagedList } from "../composables/usePagedList";
import { useSelection } from "../composables/useSelection";
import { useToast } from "../composables/useToast";
import type { AdminChatFile, AdminChatFileStats } from "../types";
import { percentOf, storageSegments } from "../utils/chatFiles";
import { formatBytes, formatDateTime, formatRelative } from "../utils/format";

const toast = useToast();
const { confirm } = useConfirm();
const stats = ref<AdminChatFileStats | null>(null);
const cleaning = ref(false);
const deleting = ref(false);
const previewUrl = ref("");
const previewName = ref("");

const { filters, items, total, page, pageSize, loading, reload } = usePagedList(
  (query) => chatFilesApi.list({ ...query, orphan: query.orphan ? true : undefined }),
  { keyword: "", kind: "", orphan: false, sort: "created" }
);
const selection = useSelection(items);

// 存储总览（v3.2.7）：图片 / 其他文件的占用构成与未引用占比。
const segments = computed(() => storageSegments(stats.value));
const orphanPercent = computed(() => percentOf(stats.value?.orphanBytes ?? 0, stats.value?.totalBytes ?? 0));
const usageLabel = computed(() =>
  segments.value.map((segment) => `${segment.label} ${segment.percent}%`).join("，") || "暂无数据"
);

async function loadStats() {
  try {
    stats.value = await chatFilesApi.stats();
  } catch (error) {
    toast.error(error);
  }
}

async function refresh() {
  await Promise.all([reload(), loadStats()]);
}

async function fetchBlob(row: AdminChatFile) {
  const response = await chatFilesApi.download(row.id);
  return response.blob();
}

async function download(row: AdminChatFile) {
  try {
    const url = URL.createObjectURL(await fetchBlob(row));
    const link = document.createElement("a");
    link.href = url;
    link.download = row.name || row.sha256;
    link.click();
    URL.revokeObjectURL(url);
  } catch (error) {
    toast.error(error);
  }
}

/** 读成 data URL：部署的 CSP 只允许 `img-src 'self' data:`，`blob:` 地址的图片会被拦截。 */
function toDataUrl(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error("读取图片失败"));
    reader.readAsDataURL(blob);
  });
}

async function preview(row: AdminChatFile) {
  try {
    closePreview();
    previewUrl.value = await toDataUrl(await fetchBlob(row));
    previewName.value = row.name || "图片";
  } catch (error) {
    toast.error(error);
  }
}

function closePreview() {
  previewUrl.value = "";
}

function referencedWarning(rows: AdminChatFile[]) {
  const referenced = rows.filter((row) => row.refCount > 0).length;
  return referenced ? `其中 ${referenced} 个仍被消息引用，删除后这些消息会显示“文件已被清理”。` : "";
}

async function remove(row: AdminChatFile) {
  const ok = await confirm({
    title: "删除文件",
    message: `删除“${row.name || row.sha256.slice(0, 16)}”（${formatBytes(row.size)}）？${referencedWarning([row])}`,
    confirmText: "删除",
    danger: true
  });
  if (!ok) return;
  try {
    const result = await chatFilesApi.remove(row.id);
    toast.success(`已删除，释放 ${formatBytes(result.freedBytes)}`);
    await refresh();
  } catch (error) {
    toast.error(error);
  }
}

async function removeSelected() {
  const rows = items.value.filter((row) => selection.selected.value.has(row.id));
  const ok = await confirm({
    title: "批量删除文件",
    message: `删除选中的 ${rows.length} 个文件？${referencedWarning(rows)}`,
    confirmText: "删除",
    danger: true
  });
  if (!ok) return;
  deleting.value = true;
  try {
    const result = await chatFilesApi.batchDelete(selection.ids.value);
    toast.success(`已删除 ${result.deletedCount} 个文件，释放 ${formatBytes(result.freedBytes)}`);
    selection.clear();
    await refresh();
  } catch (error) {
    toast.error(error);
  } finally {
    deleting.value = false;
  }
}

async function cleanup() {
  const ok = await confirm({
    title: "清理未引用文件",
    message: `将删除 ${stats.value?.cleanableCount ?? 0} 个没有任何消息引用、且上传超过 24 小时的文件（约 ${formatBytes(
      stats.value?.cleanableBytes ?? 0
    )}）。`,
    confirmText: "清理",
    danger: true
  });
  if (!ok) return;
  cleaning.value = true;
  try {
    const result = await chatFilesApi.cleanup();
    toast.success(`已清理 ${result.deletedCount} 个文件，释放 ${formatBytes(result.freedBytes)}`);
    await refresh();
  } catch (error) {
    toast.error(error);
  } finally {
    cleaning.value = false;
  }
}

onMounted(refresh);
onBeforeUnmount(closePreview);
</script>

<style scoped>
/* 左侧存储总览占两行；右侧上面是“可清理”，下面并排“近 7 天上传”与“上传上限”。 */
.files-overview {
  display: grid;
  grid-template-columns: minmax(0, 1.5fr) repeat(2, minmax(0, 1fr));
  grid-template-rows: auto auto;
  gap: 14px;
  margin-bottom: 16px;
}

.overview-main {
  grid-row: 1 / span 2;
}

.cleanable-card {
  grid-column: 2 / span 2;
}

.overview-main {
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 18px 20px;
}

.overview-head {
  display: flex;
  align-items: center;
  gap: 10px;
}

.overview-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 34px;
  height: 34px;
  border-radius: 10px;
  background: var(--primary-soft);
  color: var(--primary-text);
}

.overview-head-text {
  display: flex;
  flex-direction: column;
  gap: 1px;
  min-width: 0;
}

.overview-label {
  color: var(--text-title);
  font-weight: var(--weight-semibold);
}

.overview-sub {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.overview-total {
  color: var(--text-title);
  font-size: 30px;
  font-weight: var(--weight-bold);
  line-height: 1.1;
  font-variant-numeric: tabular-nums;
}

.usage-bar {
  display: flex;
  gap: 2px;
  height: 10px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--bg-muted);
}

.usage-segment {
  min-width: 0;
  height: 100%;
  transition: width 0.3s ease;
}

.usage-segment:first-child {
  border-radius: 999px 0 0 999px;
}

.usage-segment:last-child {
  border-radius: 0 999px 999px 0;
}

.usage-segment.is-image,
.legend-dot.is-image {
  background: var(--primary);
}

.usage-segment.is-file,
.legend-dot.is-file {
  background: var(--violet-text);
}

.usage-legend {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 8px 16px;
  margin: 0;
  padding: 0;
  list-style: none;
}

.usage-legend li {
  display: grid;
  grid-template-columns: auto 1fr;
  grid-template-rows: auto auto;
  column-gap: 8px;
  align-items: center;
}

.legend-dot {
  grid-row: 1 / span 2;
  width: 10px;
  height: 10px;
  border-radius: 3px;
}

.legend-name {
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.legend-value {
  grid-column: 2;
  color: var(--text-title);
  font-weight: var(--weight-semibold);
  font-variant-numeric: tabular-nums;
}

.legend-meta {
  grid-column: 2;
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.orphan-line {
  display: flex;
  align-items: center;
  gap: 10px;
  padding-top: 12px;
  border-top: 1px dashed var(--border);
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.orphan-text strong {
  color: var(--warning-text);
}

.orphan-meter {
  flex: 1;
  min-width: 60px;
  height: 6px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--bg-muted);
}

.orphan-meter-fill {
  display: block;
  height: 100%;
  border-radius: 999px;
  background: var(--warning);
}

.orphan-percent {
  color: var(--warning-text);
  font-weight: var(--weight-semibold);
  font-variant-numeric: tabular-nums;
}

.overview-hint {
  margin: -6px 0 0;
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.side-card {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 18px;
}

.side-label {
  color: var(--text-muted);
  font-size: var(--font-meta);
  font-weight: var(--weight-semibold);
}

.side-value {
  color: var(--text-title);
  font-size: 24px;
  font-weight: var(--weight-bold);
  line-height: 1.2;
  font-variant-numeric: tabular-nums;
}

.side-value small {
  color: var(--text-muted);
  font-size: 13px;
  font-weight: var(--weight-regular);
}

.side-meta {
  color: var(--text-faint);
  font-size: var(--font-meta);
}

.side-action {
  align-self: flex-start;
  margin-top: 4px;
}

.side-ok {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--success-text);
  font-size: var(--font-meta);
}

.cleanable-card:not(.is-empty) {
  border-color: var(--danger-border);
  background: linear-gradient(180deg, var(--danger-soft), transparent 70%), var(--bg-surface);
}

.cleanable-card:not(.is-empty) .side-value {
  color: var(--danger-text);
}

.limit-rows {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin: 2px 0;
}

.limit-row {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text-title);
  font-weight: var(--weight-semibold);
  font-variant-numeric: tabular-nums;
}

@media (max-width: 1080px) {
  .files-overview {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .overview-main,
  .cleanable-card {
    grid-row: auto;
    grid-column: 1 / -1;
  }
}

@media (max-width: 720px) {
  .files-overview {
    grid-template-columns: minmax(0, 1fr);
  }

  .usage-legend {
    grid-template-columns: minmax(0, 1fr);
  }
}

.check-label {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text-muted);
  font-size: 13px;
  white-space: nowrap;
}

.batch-bar {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
  padding: 8px 12px;
  border: 1px solid var(--primary-border);
  border-radius: 8px;
  background: var(--primary-soft);
  color: var(--text-base);
  font-size: 13px;
}

.file-cell {
  display: flex;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.file-name {
  min-width: 0;
  max-width: 320px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.mono {
  font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
  font-size: 11px;
}

.col-actions {
  white-space: nowrap;
  text-align: right;
}

.col-actions .btn + .btn {
  margin-left: 4px;
}

.preview-image {
  display: block;
  max-width: 100%;
  max-height: 70vh;
  margin: 0 auto;
  object-fit: contain;
}
</style>
