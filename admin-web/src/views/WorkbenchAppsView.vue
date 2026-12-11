<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">工作台应用</h1>
        <p class="page-subtitle">内置应用随客户端发布，这里决定是否上架以及在桌面端如何展示；改动会实时推送到在线客户端。</p>
      </div>
      <div class="btn-group">
        <button class="btn" type="button" @click="categoriesOpen = true">分类管理</button>
        <button class="btn" type="button" :disabled="loading" @click="load">刷新</button>
      </div>
    </div>

    <div class="wb-stats">
      <section class="card wb-stat"><span class="wb-stat-label">已上架</span><span class="wb-stat-value">{{ publishedCount }}</span></section>
      <section class="card wb-stat"><span class="wb-stat-label">已下架</span><span class="wb-stat-value">{{ apps.length - publishedCount }}</span></section>
      <section class="card wb-stat"><span class="wb-stat-label">分类</span><span class="wb-stat-value">{{ categories.length }}</span></section>
      <section class="card wb-stat">
        <span class="wb-stat-label">推荐（新账号的默认常用）</span>
        <span class="wb-stat-value">{{ apps.filter((app) => app.featured && app.published).length }}</span>
      </section>
    </div>

    <section class="card card-body">
      <div class="toolbar">
        <input v-model="keyword" class="input search" placeholder="名称、标识或关键词" aria-label="搜索应用" />
        <select v-model="status" class="select" aria-label="状态">
          <option value="">全部状态</option>
          <option value="published">已上架</option>
          <option value="unlisted">已下架</option>
        </select>
        <select v-model="category" class="select" aria-label="分类">
          <option value="">全部分类</option>
          <option v-for="item in categories" :key="item.key" :value="item.key">{{ item.name }}</option>
        </select>
      </div>

      <div v-if="selected.length" class="batch-bar">
        <span>已选 {{ selected.length }} 个应用</span>
        <button class="btn btn-sm" type="button" :disabled="busy" @click="batch(true)">批量上架</button>
        <button class="btn btn-sm btn-danger" type="button" :disabled="busy" @click="batch(false)">批量下架</button>
        <button class="btn btn-sm" type="button" @click="selected = []">取消选择</button>
      </div>

      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th class="col-check">
                <input type="checkbox" :checked="allSelected" aria-label="全选" @change="toggleAll" />
              </th>
              <th>应用</th>
              <th>分类</th>
              <th>状态</th>
              <th>推荐</th>
              <th>最低版本</th>
              <th>排序</th>
              <th>更新</th>
              <th class="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-if="!shown.length">
              <td colspan="9" class="table-empty">{{ loading ? "加载中…" : "没有符合条件的应用" }}</td>
            </tr>
            <tr v-for="app in shown" :key="app.key" :class="{ 'is-selected': selected.includes(app.key) }">
              <td class="col-check">
                <input type="checkbox" :checked="selected.includes(app.key)" :aria-label="`选择 ${app.name}`" @change="toggle(app.key)" />
              </td>
              <td>
                <div class="wb-app-cell" :class="{ 'is-off': !app.published }">
                  <WorkbenchAppIcon :icon="app.icon" :color="app.color" :size="32" />
                  <div>
                    <div class="cell-title">{{ app.name }}</div>
                    <div class="cell-muted mono">{{ app.key }}<span v-if="!app.builtin"> · 本服务端版本未内置</span></div>
                  </div>
                </div>
              </td>
              <td>{{ categoryName(categories, app.category) }}</td>
              <td>
                <span class="chip" :class="app.published ? 'is-success' : 'is-warning'">{{ app.published ? "已上架" : "已下架" }}</span>
              </td>
              <td>{{ app.featured ? "推荐" : "—" }}</td>
              <td class="mono muted">{{ app.minClientVersion || "不限" }}</td>
              <td class="muted">{{ app.sortOrder }}</td>
              <td class="cell-time">
                {{ formatDateTime(app.updatedAt) }}
                <div class="cell-muted">{{ app.updatedBy || "系统" }}</div>
              </td>
              <td class="col-actions">
                <div class="btn-group" style="justify-content: flex-end">
                  <button class="btn btn-sm" type="button" @click="openEdit(app)">编辑</button>
                  <button class="btn btn-sm" :class="{ 'btn-danger': app.published }" type="button" @click="toggleStatus(app)">
                    {{ app.published ? "下架" : "上架" }}
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <p class="faint">上架 / 下架会写审计日志；下架后客户端立即隐藏该应用，已加入常用的保留，重新上架后自动回来。</p>
    </section>

    <Modal :open="Boolean(editing)" :title="`编辑应用 · ${editing?.key ?? ''}`" size="lg" @close="editing = null">
      <div v-if="editing" class="wb-edit">
        <div class="wb-preview" aria-label="桌面端预览">
          <div class="wb-preview-tile">
            <WorkbenchAppIcon :icon="form.icon" :color="form.color" :size="52" />
            <span>{{ form.name || "应用名称" }}</span>
          </div>
          <div class="wb-preview-card">
            <WorkbenchAppIcon :icon="form.icon" :color="form.color" :size="40" />
            <div>
              <div class="cell-title">{{ form.name || "应用名称" }}</div>
              <div class="cell-muted">{{ form.description || "一句话说明" }}</div>
              <div class="faint">{{ categoryName(categories, form.category) }}</div>
            </div>
          </div>
        </div>
        <p class="faint">预览：左为“常用”大图标，右为“全部应用”卡片。</p>

        <div class="form-grid">
          <label class="field">
            <span class="field-label">名称（1–{{ MAX_APP_NAME }} 字）</span>
            <input v-model="form.name" class="input" :maxlength="MAX_APP_NAME" />
          </label>
          <label class="field">
            <span class="field-label">分类</span>
            <select v-model="form.category" class="select">
              <option v-for="item in categories" :key="item.key" :value="item.key">{{ item.name }}</option>
            </select>
          </label>
          <label class="field span-2">
            <span class="field-label">一句话说明（≤ {{ MAX_APP_DESCRIPTION }} 字）</span>
            <input v-model="form.description" class="input" :maxlength="MAX_APP_DESCRIPTION" />
          </label>
          <div class="field span-2">
            <span class="field-label">搜索关键词（可写拼音首字母，最多 {{ MAX_KEYWORDS }} 个）</span>
            <div class="wb-keywords">
              <span v-for="item in form.keywords" :key="item" class="chip is-primary">
                {{ item }}
                <button type="button" class="wb-chip-x" :aria-label="`删除关键词 ${item}`" @click="form.keywords = form.keywords.filter((k) => k !== item)">×</button>
              </span>
              <input
                v-model="keywordDraft"
                class="input wb-keyword-input"
                placeholder="输入后回车添加"
                aria-label="添加关键词"
                @keydown.enter.prevent="pushKeyword"
              />
            </div>
          </div>
          <div class="field span-2">
            <span class="field-label">图标</span>
            <div class="wb-icon-grid" role="radiogroup" aria-label="图标">
              <button
                v-for="key in WORKBENCH_ICON_KEYS"
                :key="key"
                type="button"
                role="radio"
                class="wb-icon-option"
                :class="{ 'is-on': form.icon === key }"
                :aria-checked="form.icon === key"
                :aria-label="key"
                :title="key"
                @click="form.icon = key"
              >
                <svg viewBox="0 0 24 24" aria-hidden="true"><path :d="WORKBENCH_ICON_PATHS[key]" /></svg>
              </button>
            </div>
          </div>
          <div class="field span-2">
            <span class="field-label">颜色</span>
            <div class="wb-colors" role="radiogroup" aria-label="颜色">
              <button
                v-for="color in WORKBENCH_COLORS"
                :key="color"
                type="button"
                role="radio"
                class="wb-color"
                :class="{ 'is-on': form.color === color }"
                :style="{ background: `var(--app-${color}-bg)` }"
                :aria-checked="form.color === color"
                :aria-label="COLOR_LABELS[color]"
                :title="COLOR_LABELS[color]"
                @click="form.color = color"
              />
            </div>
          </div>
          <label class="field">
            <span class="field-label">排序（越小越靠前）</span>
            <input v-model.number="form.sortOrder" class="input" type="number" step="1" />
          </label>
          <label class="field">
            <span class="field-label">最低客户端版本（可空）</span>
            <input v-model="form.minClientVersion" class="input mono" placeholder="如 3.2.8" />
          </label>
          <label class="check"><input v-model="form.featured" type="checkbox" />推荐（新账号的默认常用）</label>
          <label class="check"><input v-model="form.published" type="checkbox" />上架</label>
        </div>
        <p v-if="formError" class="notice is-danger">{{ formError }}</p>
      </div>
      <template #footer>
        <span class="faint wb-footer-meta">上次修改：{{ editing ? formatDateTime(editing.updatedAt) : "" }} · {{ editing?.updatedBy || "系统" }}</span>
        <button class="btn" type="button" @click="editing = null">取消</button>
        <button class="btn btn-primary" type="button" :disabled="saving" @click="save">保存</button>
      </template>
    </Modal>

    <Modal :open="categoriesOpen" title="分类管理" size="lg" @close="categoriesOpen = false">
      <div class="table-wrap">
        <table class="table">
          <thead>
            <tr>
              <th>标识</th>
              <th>名称</th>
              <th>排序</th>
              <th>应用数</th>
              <th class="col-actions">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="item in categoryDrafts" :key="item.key">
              <td class="mono">{{ item.key }}</td>
              <td><input v-model="item.name" class="input" :maxlength="MAX_CATEGORY_NAME" :aria-label="`${item.key} 的名称`" /></td>
              <td><input v-model.number="item.sortOrder" class="input wb-sort-input" type="number" :aria-label="`${item.key} 的排序`" /></td>
              <td>{{ item.appCount }}</td>
              <td class="col-actions">
                <div class="btn-group" style="justify-content: flex-end">
                  <button class="btn btn-sm" type="button" @click="saveCategory(item)">保存</button>
                  <button
                    class="btn btn-sm btn-danger"
                    type="button"
                    :disabled="item.appCount > 0"
                    :title="item.appCount > 0 ? '分类下还有应用，不能删除' : ''"
                    @click="removeCategory(item.key)"
                  >
                    删除
                  </button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
      <form class="toolbar wb-new-category" @submit.prevent="createCategory">
        <input v-model="newCategory.key" class="input mono" placeholder="标识，如 office" aria-label="新分类标识" />
        <input v-model="newCategory.name" class="input" placeholder="名称，如 办公" :maxlength="MAX_CATEGORY_NAME" aria-label="新分类名称" />
        <input v-model.number="newCategory.sortOrder" class="input wb-sort-input" type="number" aria-label="新分类排序" />
        <button class="btn btn-primary" type="submit">新建分类</button>
      </form>
      <template #footer>
        <button class="btn" type="button" @click="categoriesOpen = false">关闭</button>
      </template>
    </Modal>
  </div>
</template>

<script setup lang="ts">
// 工作台应用（v3.2.8）：子应用上架 / 下架、展示信息与分类管理。
import { computed, onMounted, reactive, ref, watch } from "vue";
import Modal from "../components/Modal.vue";
import WorkbenchAppIcon from "../components/WorkbenchAppIcon.vue";
import { workbenchApi } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useConfirm } from "../composables/useConfirm";
import { useToast } from "../composables/useToast";
import type { AdminWorkbenchApp, AdminWorkbenchCategory } from "../types";
import { formatDateTime } from "../utils/format";
import {
  COLOR_LABELS,
  MAX_APP_DESCRIPTION,
  MAX_APP_NAME,
  MAX_CATEGORY_NAME,
  MAX_KEYWORDS,
  addKeyword,
  batchSummary,
  categoryName,
  diffPatch,
  filterApps,
  formFromApp,
  isValidCategoryKey,
  patchIsEmpty,
  validateForm,
  type AppForm,
  type StatusFilter
} from "../utils/workbench";
import { WORKBENCH_COLORS, WORKBENCH_ICON_KEYS, WORKBENCH_ICON_PATHS } from "../utils/workbenchIcons";

const toast = useToast();
const { confirm } = useConfirm();

const apps = ref<AdminWorkbenchApp[]>([]);
const categories = ref<AdminWorkbenchCategory[]>([]);
const loading = ref(false);
const busy = ref(false);
const keyword = ref("");
const status = ref<StatusFilter>("");
const category = ref("");
const selected = ref<string[]>([]);

const shown = computed(() => filterApps(apps.value, status.value, category.value, keyword.value));
const publishedCount = computed(() => apps.value.filter((app) => app.published).length);
const allSelected = computed(() => shown.value.length > 0 && shown.value.every((app) => selected.value.includes(app.key)));

async function load() {
  loading.value = true;
  try {
    const [appList, categoryList] = await Promise.all([workbenchApi.apps(), workbenchApi.categories()]);
    apps.value = appList;
    categories.value = categoryList;
    selected.value = selected.value.filter((key) => appList.some((app) => app.key === key));
  } catch (e) {
    toast.error(e);
  } finally {
    loading.value = false;
  }
}

function toggle(key: string) {
  selected.value = selected.value.includes(key) ? selected.value.filter((item) => item !== key) : [...selected.value, key];
}

function toggleAll() {
  selected.value = allSelected.value ? [] : shown.value.map((app) => app.key);
}

async function setStatus(keys: string[], published: boolean, names: string[]) {
  const ok = await confirm({
    title: published ? "上架应用" : "下架应用",
    message: published
      ? `上架后在线客户端会立即显示：${names.join("、")}。`
      : `下架后客户端立即隐藏：${names.join("、")}；已打开的会提示“该应用已下架”。`,
    confirmText: published ? "上架" : "下架",
    danger: !published
  });
  if (!ok) return;
  busy.value = true;
  try {
    const result = await workbenchApi.setStatus(keys, published);
    toast.success(`${published ? "已上架" : "已下架"} ${result.changed} 个应用`);
    selected.value = [];
    await load();
  } catch (e) {
    toast.error(e);
  } finally {
    busy.value = false;
  }
}

function toggleStatus(app: AdminWorkbenchApp) {
  void setStatus([app.key], !app.published, [app.name]);
}

function batch(published: boolean) {
  const summary = batchSummary(apps.value, selected.value, published);
  if (!summary.changing) {
    toast.success(published ? "所选应用都已上架" : "所选应用都已下架");
    return;
  }
  void setStatus(selected.value, published, summary.names);
}

// ---------- 编辑 ----------
const editing = ref<AdminWorkbenchApp | null>(null);
const form = reactive<AppForm>({
  name: "",
  description: "",
  keywords: [],
  category: "",
  icon: "star",
  color: "slate",
  sortOrder: 0,
  featured: false,
  published: true,
  minClientVersion: ""
});
const keywordDraft = ref("");
const formError = ref("");
const saving = ref(false);

function openEdit(app: AdminWorkbenchApp) {
  editing.value = app;
  Object.assign(form, formFromApp(app));
  keywordDraft.value = "";
  formError.value = "";
}

function pushKeyword() {
  form.keywords = addKeyword(form.keywords, keywordDraft.value);
  keywordDraft.value = "";
}

async function save() {
  const app = editing.value;
  if (!app) return;
  if (keywordDraft.value.trim()) pushKeyword();
  formError.value = validateForm(form) ?? "";
  if (formError.value) return;
  const patch = diffPatch(app, form);
  if (patchIsEmpty(patch)) {
    editing.value = null;
    return;
  }
  saving.value = true;
  try {
    await workbenchApi.updateApp(app.key, patch);
    toast.success("已保存");
    editing.value = null;
    await load();
  } catch (e) {
    formError.value = errorMessage(e);
  } finally {
    saving.value = false;
  }
}

// ---------- 分类 ----------
const categoriesOpen = ref(false);
const categoryDrafts = ref<AdminWorkbenchCategory[]>([]);
const newCategory = reactive({ key: "", name: "", sortOrder: 100 });

watch([categoriesOpen, categories], ([open]) => {
  if (open) categoryDrafts.value = categories.value.map((item) => ({ ...item }));
});

async function saveCategory(item: AdminWorkbenchCategory) {
  try {
    await workbenchApi.updateCategory(item.key, item.name.trim(), Math.trunc(Number(item.sortOrder) || 0));
    toast.success("分类已保存");
    await load();
  } catch (e) {
    toast.error(e);
  }
}

async function removeCategory(key: string) {
  const ok = await confirm({ title: "删除分类", message: `删除分类 ${key}？`, confirmText: "删除", danger: true });
  if (!ok) return;
  try {
    await workbenchApi.removeCategory(key);
    toast.success("分类已删除");
    await load();
  } catch (e) {
    toast.error(e);
  }
}

async function createCategory() {
  if (!isValidCategoryKey(newCategory.key)) {
    toast.error("分类标识需为 2 到 32 位小写字母、数字或连字符，且以字母开头");
    return;
  }
  if (!newCategory.name.trim()) {
    toast.error("请填写分类名称");
    return;
  }
  try {
    await workbenchApi.createCategory(newCategory.key.trim(), newCategory.name.trim(), Math.trunc(Number(newCategory.sortOrder) || 0));
    toast.success("分类已新建");
    Object.assign(newCategory, { key: "", name: "", sortOrder: 100 });
    await load();
  } catch (e) {
    toast.error(e);
  }
}

onMounted(load);
</script>

<style scoped>
.wb-stats {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 14px;
  margin-bottom: 16px;
}

.wb-stat {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 14px 18px;
}

.wb-stat-label {
  color: var(--text-muted);
  font-size: var(--font-meta);
}

.wb-stat-value {
  color: var(--text-title);
  font-size: 24px;
  font-weight: 700;
}

.wb-app-cell {
  display: flex;
  align-items: center;
  gap: 10px;
}

.wb-app-cell.is-off .wb-icon {
  opacity: 0.45;
}

.wb-edit {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.wb-preview {
  display: flex;
  gap: 14px;
  padding: 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-content);
}

.wb-preview-tile {
  display: flex;
  width: 96px;
  flex-direction: column;
  align-items: center;
  gap: 8px;
  color: var(--text-title);
  font-size: var(--font-meta);
  text-align: center;
}

.wb-preview-card {
  display: flex;
  flex: 1;
  align-items: flex-start;
  gap: 12px;
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
}

.wb-keywords {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
}

.wb-keyword-input {
  width: 160px;
}

.wb-chip-x {
  margin-left: 2px;
  padding: 0 2px;
  border: none;
  background: none;
  color: inherit;
  cursor: pointer;
}

.wb-icon-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, 38px);
  gap: 8px;
}

.wb-icon-option {
  display: inline-flex;
  width: 38px;
  height: 38px;
  align-items: center;
  justify-content: center;
  border: 1.5px solid var(--border);
  border-radius: 10px;
  background: var(--bg-input);
  color: var(--text-base);
  cursor: pointer;
}

.wb-icon-option.is-on {
  border-color: var(--primary);
  background: var(--primary-soft);
  color: var(--primary-text);
}

.wb-icon-option svg {
  width: 18px;
  height: 18px;
  fill: none;
  stroke: currentColor;
  stroke-width: 1.8;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.wb-colors {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
}

.wb-color {
  width: 30px;
  height: 30px;
  border: 2px solid transparent;
  border-radius: 9px;
  cursor: pointer;
}

.wb-color.is-on {
  border-color: var(--text-title);
  box-shadow: 0 0 0 2px var(--bg-elevated);
}

.wb-footer-meta {
  margin-right: auto;
}

.wb-sort-input {
  width: 90px;
}

.wb-new-category {
  margin-top: 14px;
}

@media (max-width: 860px) {
  .wb-stats {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .wb-preview {
    flex-direction: column;
  }
}
</style>
