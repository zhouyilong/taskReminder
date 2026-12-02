<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">数据维护</h1>
        <p class="page-subtitle">查看与维护账号的业务数据；所有修改实时同步到桌面端，并记录审计日志。</p>
      </div>
      <div class="btn-group">
        <UserPicker :selected="target" @select="selectUser" />
        <button v-if="target && auth.can(PERM.dataExport)" class="btn" type="button" :disabled="exporting" @click="exportData">
          {{ exporting ? "导出中…" : "导出 JSON" }}
        </button>
      </div>
    </div>

    <p v-if="loadError" class="notice is-danger">{{ loadError }}</p>

    <section v-if="!target" class="card card-body empty">
      <p class="muted">请先在右上角搜索并选择要维护的账号。</p>
    </section>

    <template v-else>
      <div class="target-bar card">
        <div>
          <RouterLink :to="{ name: 'user-detail', params: { id: target.id } }" class="cell-title">{{ target.username }}</RouterLink>
          <span class="muted" style="margin-left: 6px">{{ target.nickname }}</span>
          <span class="chip" style="margin-left: 8px">{{ target.roleName }}</span>
        </div>
        <div v-if="summary" class="muted summary-line">
          待办 {{ summary.taskCount }}（已完成 {{ summary.completedTaskCount }}）· 循环 {{ summary.recurringCount }} · 记录
          {{ summary.recordCount }} · 最近更新 {{ formatBusinessTime(summary.lastUpdatedAt) }}
        </div>
      </div>
      <p v-if="!canEdit" class="notice is-info" style="margin-bottom: 14px">你只有查看权限，无法修改数据。</p>

      <section class="card card-body">
        <div class="tabs">
          <button
            v-for="tab in tabs"
            :key="tab.value"
            type="button"
            class="tab"
            :class="{ 'is-active': activeTab === tab.value }"
            @click="setTab(tab.value)"
          >
            {{ tab.label }}<span v-if="tab.count !== undefined" class="count">{{ tab.count }}</span>
          </button>
        </div>
        <TasksPanel v-if="activeTab === 'tasks'" :key="`t-${target.id}`" :user-id="target.id" :can-edit="canEdit" @changed="loadSummary" />
        <RecurringPanel
          v-else-if="activeTab === 'recurring'"
          :key="`r-${target.id}`"
          :user-id="target.id"
          :can-edit="canEdit"
          @changed="loadSummary"
        />
        <RecordsPanel v-else-if="activeTab === 'records'" :key="`c-${target.id}`" :user-id="target.id" :can-edit="canEdit" @changed="loadSummary" />
        <TrashPanel
          v-else
          :key="`x-${target.id}`"
          :user-id="target.id"
          :can-edit="canEdit"
          :summary="summary"
          @changed="loadSummary"
        />
      </section>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { useRoute, useRouter } from "vue-router";
import UserPicker from "../components/UserPicker.vue";
import TasksPanel from "../components/data/TasksPanel.vue";
import RecurringPanel from "../components/data/RecurringPanel.vue";
import RecordsPanel from "../components/data/RecordsPanel.vue";
import TrashPanel from "../components/data/TrashPanel.vue";
import { dataApi, usersApi } from "../api/endpoints";
import { errorMessage } from "../api/client";
import { useAuth } from "../composables/useAuth";
import { useToast } from "../composables/useToast";
import type { AdminUserSummary, UserDataSummary } from "../types";
import { formatBusinessTime } from "../utils/format";
import { PERM } from "../utils/permissions";

type Tab = "tasks" | "recurring" | "records" | "trash";

const auth = useAuth();
const route = useRoute();
const router = useRouter();
const toast = useToast();
const target = ref<AdminUserSummary | null>(null);
const summary = ref<UserDataSummary | null>(null);
const loadError = ref("");
const exporting = ref(false);
const activeTab = ref<Tab>(
  ["tasks", "recurring", "records", "trash"].includes(String(route.query.tab)) ? (route.query.tab as Tab) : "tasks"
);

const canEdit = computed(() => auth.can(PERM.dataEdit));
const tabs = computed(() => {
  const s = summary.value;
  return [
    { value: "tasks" as Tab, label: "待办与便签", count: s?.taskCount },
    { value: "recurring" as Tab, label: "循环提醒", count: s?.recurringCount },
    { value: "records" as Tab, label: "提醒记录", count: s?.recordCount },
    {
      value: "trash" as Tab,
      label: "回收站",
      count: s ? s.trashTaskCount + s.trashRecurringCount + s.trashRecordCount : undefined
    }
  ];
});

async function loadSummary() {
  if (!target.value) return;
  try {
    summary.value = await dataApi.summary(target.value.id);
    loadError.value = "";
  } catch (error) {
    loadError.value = errorMessage(error);
  }
}

function syncQuery() {
  void router.replace({ query: { ...route.query, user: target.value?.id, tab: activeTab.value } });
}

function selectUser(user: AdminUserSummary) {
  target.value = user;
  summary.value = null;
  syncQuery();
  void loadSummary();
}

function setTab(tab: Tab) {
  activeTab.value = tab;
  syncQuery();
}

async function exportData() {
  if (!target.value) return;
  exporting.value = true;
  try {
    const response = await dataApi.exportData(target.value.id);
    const blob = await response.blob();
    const disposition = response.headers.get("Content-Disposition") ?? "";
    const name = /filename="([^"]+)"/.exec(disposition)?.[1] ?? `taskreminder-${target.value.username}.json`;
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = name;
    link.click();
    URL.revokeObjectURL(url);
    toast.success("已导出");
  } catch (error) {
    toast.error(error);
  } finally {
    exporting.value = false;
  }
}

onMounted(async () => {
  const id = typeof route.query.user === "string" ? route.query.user : "";
  if (!id) return;
  try {
    target.value = await usersApi.get(id);
    await loadSummary();
  } catch (error) {
    loadError.value = errorMessage(error);
  }
});
</script>

<style scoped>
.empty {
  text-align: center;
  padding: 48px 20px;
}

.target-bar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 8px 16px;
  padding: 12px 18px;
  margin-bottom: 14px;
}

.summary-line {
  font-size: var(--font-meta);
}
</style>
