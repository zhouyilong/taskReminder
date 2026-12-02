<template>
  <div>
    <div class="page-header">
      <div>
        <h1 class="page-title">审计日志</h1>
        <p class="page-subtitle">记录后台的账号、角色、设备、业务数据与更新包操作；桌面端日常同步不记录。</p>
      </div>
    </div>

    <section class="card card-body">
      <div class="toolbar">
        <select v-model="filters.action" class="select">
          <option v-for="option in AUDIT_ACTION_FILTERS" :key="option.value" :value="option.value">{{ option.label }}</option>
        </select>
        <input v-model="filters.actor" class="input" placeholder="操作者用户名" />
        <input v-model="filters.targetUserId" class="input" placeholder="目标账号 ID" />
        <label class="field inline">
          <span class="field-label">从</span>
          <input v-model="filters.from" class="input" type="date" />
        </label>
        <label class="field inline">
          <span class="field-label">到</span>
          <input v-model="filters.to" class="input" type="date" />
        </label>
        <span class="spacer" />
        <button class="btn" type="button" @click="reset">重置</button>
        <button class="btn" type="button" :disabled="loading" @click="reload">刷新</button>
      </div>
      <AuditTable :items="items" :loading="loading" />
      <Pagination v-model:page="page" v-model:page-size="pageSize" :total="total" />
    </section>
  </div>
</template>

<script setup lang="ts">
import { onMounted } from "vue";
import { useRoute } from "vue-router";
import AuditTable from "../components/AuditTable.vue";
import Pagination from "../components/Pagination.vue";
import { consoleApi } from "../api/endpoints";
import type { QueryValue } from "../api/client";
import { usePagedList } from "../composables/usePagedList";
import { AUDIT_ACTION_FILTERS } from "../utils/labels";

const route = useRoute();

/** 日期输入按浏览器本地时区的当天 00:00 转为 UTC 时间点；“到”包含当天。 */
function toUtc(date: string, endOfDay: boolean): string | undefined {
  if (!date) return undefined;
  const [y, m, d] = date.split("-").map(Number);
  const value = new Date(y, m - 1, d + (endOfDay ? 1 : 0));
  return value.toISOString();
}

const { filters, items, total, page, pageSize, loading, reload } = usePagedList(
  (query: Record<string, QueryValue>) =>
    consoleApi.auditLogs({
      ...query,
      from: toUtc(String(query.from ?? ""), false),
      to: toUtc(String(query.to ?? ""), true)
    }),
  {
    action: "",
    actor: "",
    targetUserId: typeof route.query.targetUserId === "string" ? route.query.targetUserId : "",
    from: "",
    to: ""
  },
  { pageSize: 50 }
);

function reset() {
  Object.assign(filters, { action: "", actor: "", targetUserId: "", from: "", to: "" });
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
