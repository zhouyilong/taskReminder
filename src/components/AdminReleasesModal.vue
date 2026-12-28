<template>
  <Modal :open="open" title="更新包管理" size="wide" hide-footer @close="close">
    <div class="release-toolbar">
      <strong class="cell-title">历史版本 <span class="field-hint">（{{ releases.length }}）</span></strong>
      <div class="release-actions">
        <button type="button" class="button secondary compact-btn" :disabled="busy" @click="refresh">刷新</button>
        <button type="button" class="button compact-btn" :disabled="uploading" @click="showUpload = !showUpload">
          {{ showUpload ? "收起上传" : "+ 上传新版本" }}
        </button>
      </div>
    </div>

    <form v-if="showUpload" class="modal-section release-form" @submit.prevent="submitUpload">
      <div class="release-actions">
        <button type="button" class="button secondary" :disabled="busy" @click="pickFile">选择更新包</button>
        <span v-if="selected" class="field-hint release-file">{{ selected.fileName }} · {{ formatBytes(selected.fileSize) }}</span>
      </div>
      <div class="release-fields">
        <label>版本号<input v-model.trim="version" class="input" placeholder="3.1.0" required :disabled="busy"></label>
        <label>平台<select v-model="platform" class="select" :disabled="busy"><option>windows-x86_64</option><option>darwin-aarch64</option></select></label>
      </div>
      <label>更新说明<textarea v-model="notes" class="input" rows="3" :disabled="busy" /></label>
      <div class="release-actions">
        <label class="release-check"><input v-model="isPublished" type="checkbox" :disabled="busy"> 上传后立即发布</label>
        <label class="release-check"><input v-model="overwrite" type="checkbox" :disabled="busy"> 允许覆盖同版本</label>
        <button type="submit" class="button release-submit" :disabled="busy || !selected || !version">
          {{ uploading ? "正在上传…" : "上传更新包" }}
        </button>
      </div>
      <template v-if="uploading">
        <progress :value="uploadProgress.uploadedBytes" :max="uploadProgress.totalBytes || 1" aria-label="更新包上传进度" />
        <span class="field-hint">{{ formatBytes(uploadProgress.uploadedBytes) }} / {{ formatBytes(uploadProgress.totalBytes) }}</span>
      </template>
    </form>

    <p v-if="error" class="release-error" role="alert">{{ error }}</p>
    <p v-if="message" class="field-hint" role="status">{{ message }}</p>
    <p v-if="!releases.length" class="field-hint release-empty">{{ busy ? "正在加载…" : "暂无更新包" }}</p>
    <div v-for="release in releases" :key="release.id" class="release-entry">
      <div class="release-entry-head">
        <div class="release-entry-title">
          <strong>v{{ release.version }}</strong>
          <span class="tag" :class="release.isPublished ? '' : 'is-offline'">{{ release.isPublished ? "已发布" : "已下架" }}</span>
          <span v-if="release.isLatestPublished" class="tag latest-release">当前最新</span>
        </div>
        <div class="release-actions">
          <button type="button" class="button secondary compact-btn" :disabled="busy" @click="edit(release)">编辑说明</button>
          <button type="button" class="button secondary compact-btn" :disabled="busy" @click="togglePublication(release)">
            {{ release.isPublished ? "下架" : "上架" }}
          </button>
          <button type="button" class="button danger compact-btn" :disabled="busy" @click="deleting = release">删除</button>
        </div>
      </div>
      <div class="field-hint">{{ release.platform }} · {{ formatBytes(release.fileSize) }} · {{ formatDateTime(release.publishedAt) }} · 下载 {{ release.downloadCount }} 次</div>
      <div class="release-actions">
        <code :title="release.sha256">SHA-256 {{ release.sha256.slice(0, 12) }}…</code>
        <button type="button" class="button secondary compact-btn" @click="copyHash(release)">复制 SHA-256</button>
      </div>
      <MarkdownView v-if="release.notes" class="admin-release-notes" :source="release.notes" />
    </div>
    <div class="modal-actions">
      <button class="button secondary" type="button" :disabled="busy" @click="close">关闭</button>
    </div>
  </Modal>

  <Modal :open="open && !!editing" title="编辑更新说明" hide-footer @close="closeEditor">
    <div class="modal-section">
      <label class="release-form">v{{ editing?.version }} 的更新说明
        <textarea v-model="editingNotes" class="input" rows="6" :disabled="busy" />
      </label>
      <p v-if="error" class="release-error" role="alert">{{ error }}</p>
    </div>
    <div class="modal-actions">
      <button type="button" class="button secondary" :disabled="busy" @click="closeEditor">取消</button>
      <button type="button" class="button" :disabled="busy" @click="saveNotes">保存说明</button>
    </div>
  </Modal>

  <Modal :open="open && !!deleting" title="删除更新包" hide-footer @close="closeDelete">
    <p class="modal-text release-delete-confirm">确定删除 v{{ deleting?.version }} 的发布记录和服务器上的安装包？</p>
    <p v-if="error" class="release-error" role="alert">{{ error }}</p>
    <div class="modal-actions">
      <button type="button" class="button secondary" :disabled="busy" @click="closeDelete">取消</button>
      <button type="button" class="button danger" :disabled="busy" @click="deleteRelease">确认删除</button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import Modal from "./Modal.vue";
import MarkdownView from "./MarkdownView.vue";
import { api } from "../api";
import { copyText } from "../clipboard";
import { errorMessage, formatBytes, formatDateTime } from "../format";
import { useCloud } from "../composables/useCloud";
import { useUpdater } from "../composables/useUpdater";
import type { AdminReleaseSummary, PickedReleaseFile, ReleaseUploadProgress } from "../types";

const { isAdmin } = useCloud();
const { adminReleasesOpen } = useUpdater();
const open = computed(() => adminReleasesOpen.value && isAdmin.value);
const releases = ref<AdminReleaseSummary[]>([]);
const selected = ref<PickedReleaseFile | null>(null);
const version = ref("");
const platform = ref("windows-x86_64");
const notes = ref("");
const isPublished = ref(true);
const overwrite = ref(false);
const error = ref("");
const message = ref("");
const busy = ref(false);
const uploading = ref(false);
const uploadProgress = ref<ReleaseUploadProgress>({ uploadedBytes: 0, totalBytes: 0 });
const editing = ref<AdminReleaseSummary | null>(null);
const editingNotes = ref("");
const deleting = ref<AdminReleaseSummary | null>(null);
/** 上传表单默认收起，让版本列表在小窗口中直接可见；没有任何版本时自动展开。 */
const showUpload = ref(false);
let unlisten: UnlistenFn | undefined;

onMounted(async () => {
  try {
    unlisten = await listen<ReleaseUploadProgress>("admin-release-upload-progress", ({ payload }) => {
      if (uploading.value) uploadProgress.value = payload;
    });
  } catch (error) {
    console.warn("[updater] 监听更新包上传进度失败", error);
  }
});
onBeforeUnmount(() => unlisten?.());

async function run(task: () => Promise<void>) {
  if (busy.value) return;
  busy.value = true;
  error.value = "";
  message.value = "";
  try {
    await task();
  } catch (err) {
    error.value = errorMessage(err);
  } finally {
    busy.value = false;
  }
}

const load = async () => {
  releases.value = await api.adminListReleases();
  if (!releases.value.length) showUpload.value = true;
};
const refresh = () => run(load);
watch(open, visible => {
  if (visible) {
    void refresh();
  } else {
    adminReleasesOpen.value = false;
    releases.value = [];
    showUpload.value = false;
    editing.value = null;
    deleting.value = null;
  }
});
function close() {
  if (!busy.value) adminReleasesOpen.value = false;
}

const pickFile = () => run(async () => {
  const file = await api.adminPickReleaseFile();
  if (file) {
    selected.value = file;
    if (file.guessedVersion) version.value = file.guessedVersion;
    platform.value = file.fileName.toLowerCase().endsWith(".tar.gz") ? "darwin-aarch64" : "windows-x86_64";
  }
});

const submitUpload = () => run(async () => {
  if (!selected.value) return;
  uploading.value = true;
  uploadProgress.value = { uploadedBytes: 0, totalBytes: selected.value.fileSize };
  try {
    const release = await api.adminUploadRelease({
      filePath: selected.value.path, version: version.value, platform: platform.value,
      notes: notes.value, isPublished: isPublished.value, overwrite: overwrite.value
    });
    selected.value = null;
    version.value = "";
    notes.value = "";
    overwrite.value = false;
    message.value = `v${release.version} 已上传`;
    await load();
  } finally {
    uploading.value = false;
  }
});

function edit(release: AdminReleaseSummary) {
  error.value = "";
  editing.value = release;
  editingNotes.value = release.notes;
}
function closeEditor() {
  if (!busy.value) editing.value = null;
}
function closeDelete() {
  if (!busy.value) deleting.value = null;
}
const saveNotes = () => run(async () => {
  if (!editing.value) return;
  await api.adminUpdateRelease(editing.value.id, { notes: editingNotes.value });
  editing.value = null;
  await load();
});
const togglePublication = (release: AdminReleaseSummary) => run(async () => {
  await api.adminUpdateRelease(release.id, { isPublished: !release.isPublished });
  await load();
});
const deleteRelease = () => run(async () => {
  if (!deleting.value) return;
  await api.adminDeleteRelease(deleting.value.id);
  deleting.value = null;
  await load();
});
async function copyHash(release: AdminReleaseSummary) {
  try {
    if (!(await copyText(release.sha256))) throw new Error("复制 SHA-256 失败");
    message.value = "已复制 SHA-256";
  } catch (err) {
    error.value = errorMessage(err);
  }
}
</script>

<style scoped>
.release-form, .release-form label {
  display: flex;
  flex-direction: column;
  gap: 6px;
  color: var(--text-base);
}
.release-form label {
  font-size: var(--font-meta);
  font-weight: 600;
  color: var(--text-muted);
}
.release-form .release-actions label.release-check {
  display: inline-flex;
  flex-direction: row;
  align-items: center;
  gap: 6px;
  font-size: var(--font-body);
  font-weight: 500;
  color: var(--text-base);
  cursor: pointer;
}
.release-form textarea {
  height: auto;
  min-height: 82px;
  resize: vertical;
}
.release-form progress {
  width: 100%;
  height: 8px;
  accent-color: var(--primary);
}
.release-fields {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(160px, 1fr));
  gap: 10px;
}
.release-toolbar, .release-actions, .release-entry-head, .release-entry-title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px 12px;
}
.release-toolbar, .release-entry-head {
  justify-content: space-between;
}
.release-entry-title {
  gap: 8px;
}
.release-submit {
  margin-left: auto;
}
.release-file {
  overflow-wrap: anywhere;
}
.release-empty {
  margin: 0;
}
.release-entry {
  display: grid;
  gap: 6px;
  padding: 10px 12px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--text-base);
}
.release-entry strong {
  color: var(--text-title);
  font-size: var(--font-lead);
}
.release-entry code {
  padding: 2px 8px;
  border-radius: var(--radius-xs);
  border: 1px solid var(--border);
  background: var(--bg-muted);
  color: var(--text-base);
  font-size: var(--font-meta);
  font-family: ui-monospace, "Cascadia Code", Consolas, monospace;
}
.release-entry .tag.is-offline {
  border-color: transparent;
  background: var(--warning-soft);
  color: var(--warning-text);
}
.release-entry .latest-release {
  border-color: transparent;
  background: var(--primary-soft);
  color: var(--primary-text);
}
.admin-release-notes {
  margin: 0;
  max-height: 160px;
  overflow: auto;
  color: var(--text-base);
}
.release-delete-confirm {
  margin: 4px 0 8px;
}
.release-error {
  color: var(--danger-text);
  margin: 0;
}
</style>
