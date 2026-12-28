<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">更新包</h1>
        <p class="page-subtitle">客户端从云端服务检查并下载更新；下架可立即止损。</p>
      </div>
      <button class="btn btn-primary" type="button" @click="openUpload">上传新版本</button>
    </div>

    <section class="card card-body">
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>版本</th>
              <th>平台</th>
              <th>安装包</th>
              <th>状态</th>
              <th>下载次数</th>
              <th>发布时间</th>
              <th class="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="!releases.length">
              <td colspan="7" class="table-empty">{{ loading ? "加载中…" : "还没有上传过更新包" }}</td>
            </tr>
            <tr v-for="release in releases" :key="release.id">
              <td>
                <span class="cell-title">v{{ release.version }}</span>
                <span v-if="release.isLatestPublished" class="chip is-primary" style="margin-left: 6px">最新</span>
              </td>
              <td class="mono muted">{{ release.platform }}</td>
              <td>
                <div>{{ release.fileName }}</div>
                <div class="cell-muted">
                  {{ formatBytes(release.fileSize) }} ·
                  <span class="mono" :title="release.sha256">{{ release.sha256.slice(0, 12) }}…</span>
                </div>
              </td>
              <td>
                <span class="chip" :class="release.isPublished ? 'is-success' : 'is-warning'">{{ release.isPublished ? "已上架" : "已下架" }}</span>
              </td>
              <td>{{ release.downloadCount }}</td>
              <td class="cell-time">{{ formatDateTime(release.publishedAt) }}</td>
              <td class="col-actions">
                <div class="btn-group" style="justify-content: flex-end">
                  <button class="btn btn-sm" type="button" @click="openNotes(release)">说明</button>
                  <button class="btn btn-sm" type="button" @click="togglePublish(release)">{{ release.isPublished ? "下架" : "上架" }}</button>
                  <button class="btn btn-sm btn-danger" type="button" @click="remove(release)">删除</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <Modal :open="uploadOpen" title="上传新版本" :closable="!uploading" @close="uploadOpen = false">
      <form id="upload-form" class="form-grid" @submit.prevent="upload">
        <label class="field span-2">
          <span class="field-label">更新包</span>
          <input class="input" type="file" accept=".msi,.gz" required @change="onFile" />
        </label>
        <label class="field">
          <span class="field-label">版本号</span>
          <input v-model="form.version" class="input" placeholder="如 3.1.0" required />
        </label>
        <label class="field">
          <span class="field-label">平台</span>
          <select v-model="form.platform" class="input" required>
            <option value="windows-x86_64">windows-x86_64</option>
            <option value="darwin-aarch64">darwin-aarch64</option>
          </select>
        </label>
        <label class="field span-2">
          <span class="field-label">更新说明（Markdown）</span>
          <textarea v-model="form.notes" class="textarea" rows="6" />
        </label>
        <label class="check"><input v-model="form.isPublished" type="checkbox" />上传后立即上架</label>
        <label class="check"><input v-model="form.overwrite" type="checkbox" />覆盖同版本</label>
      </form>
      <div v-if="uploading" class="progress"><span :style="{ width: `${Math.round(progress * 100)}%` }" /></div>
      <p v-if="uploading" class="faint">上传中 {{ Math.round(progress * 100) }}%{{ progress >= 1 ? "，服务端校验中…" : "" }}</p>
      <p v-if="error" class="notice is-danger">{{ error }}</p>
      <template #footer>
        <button class="btn" type="button" :disabled="uploading" @click="uploadOpen = false">取消</button>
        <button class="btn btn-primary" type="submit" form="upload-form" :disabled="uploading">上传</button>
      </template>
    </Modal>

    <Modal :open="Boolean(editing)" :title="`更新说明 · v${editing?.version ?? ''}`" size="lg" @close="editing = null">
      <textarea v-model="notesDraft" class="textarea" rows="12" />
      <template #footer>
        <button class="btn" type="button" @click="editing = null">取消</button>
        <button class="btn btn-primary" type="button" :disabled="savingNotes" @click="saveNotes">保存</button>
      </template>
    </Modal>
  </div>
</template>

<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import Modal from "../components/Modal.vue";
import { releasesApi, uploadRelease } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useAuth } from "../composables/useAuth";
import { useConfirm } from "../composables/useConfirm";
import { useToast } from "../composables/useToast";
import type { ReleaseSummary } from "../types";
import { formatBytes, formatDateTime } from "../utils/format";

const auth = useAuth();
const toast = useToast();
const { confirm } = useConfirm();
const releases = ref<ReleaseSummary[]>([]);
const loading = ref(false);
const uploadOpen = ref(false);
const uploading = ref(false);
const progress = ref(0);
const error = ref("");
const file = ref<File | null>(null);
const form = reactive({ version: "", platform: "windows-x86_64", notes: "", isPublished: true, overwrite: false });
const editing = ref<ReleaseSummary | null>(null);
const notesDraft = ref("");
const savingNotes = ref(false);

async function load() {
  loading.value = true;
  try {
    releases.value = await releasesApi.list();
  } catch (e) {
    toast.error(e);
  } finally {
    loading.value = false;
  }
}

function openUpload() {
  Object.assign(form, { version: "", platform: "windows-x86_64", notes: "", isPublished: true, overwrite: false });
  file.value = null;
  error.value = "";
  progress.value = 0;
  uploadOpen.value = true;
}

function onFile(event: Event) {
  const picked = (event.target as HTMLInputElement).files?.[0] ?? null;
  file.value = picked;
  // 从文件名推断版本号，如 任务提醒_3.1.0_x64_zh-CN.msi
  const match = picked ? /_(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)_/.exec(picked.name) : null;
  if (match && !form.version) form.version = match[1];
  if (picked?.name.toLowerCase().endsWith(".tar.gz")) form.platform = "darwin-aarch64";
  else if (picked) form.platform = "windows-x86_64";
}

async function upload() {
  if (!file.value) return;
  uploading.value = true;
  error.value = "";
  try {
    const release = await uploadRelease(
      { file: file.value, ...form, version: form.version.trim() },
      auth.accessToken.value,
      (ratio) => (progress.value = ratio)
    );
    toast.success(`已上传 v${release.version}`);
    uploadOpen.value = false;
    await load();
  } catch (e) {
    error.value = errorMessage(e);
  } finally {
    uploading.value = false;
  }
}

function openNotes(release: ReleaseSummary) {
  editing.value = release;
  notesDraft.value = release.notes;
}

async function saveNotes() {
  if (!editing.value) return;
  savingNotes.value = true;
  try {
    await releasesApi.update(editing.value.id, { notes: notesDraft.value });
    toast.success("更新说明已保存");
    editing.value = null;
    await load();
  } catch (e) {
    toast.error(e);
  } finally {
    savingNotes.value = false;
  }
}

async function togglePublish(release: ReleaseSummary) {
  const next = !release.isPublished;
  const ok = await confirm({
    title: next ? "上架版本" : "下架版本",
    message: next ? `上架 v${release.version} 后客户端即可检查到该版本。` : `下架 v${release.version} 后客户端将不再获取到该版本。`,
    confirmText: next ? "上架" : "下架",
    danger: !next
  });
  if (!ok) return;
  try {
    await releasesApi.update(release.id, { isPublished: next });
    toast.success(next ? "已上架" : "已下架");
    await load();
  } catch (e) {
    toast.error(e);
  }
}

async function remove(release: ReleaseSummary) {
  const ok = await confirm({
    title: "删除更新包",
    message: `将删除 v${release.version}（${release.platform}）的记录与服务器上的安装包文件。`,
    confirmText: "删除",
    danger: true,
    requireText: release.version
  });
  if (!ok) return;
  try {
    await releasesApi.remove(release.id);
    toast.success("已删除");
    await load();
  } catch (e) {
    toast.error(e);
  }
}

onMounted(load);
</script>

<style scoped>
.progress {
  height: 6px;
  margin-top: 14px;
  border-radius: 999px;
  background: var(--bg-muted);
  overflow: hidden;
}

.progress span {
  display: block;
  height: 100%;
  background: var(--primary-gradient);
  transition: width 0.2s;
}
</style>
