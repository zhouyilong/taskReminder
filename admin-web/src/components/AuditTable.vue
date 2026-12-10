<template>
  <div class="table-wrap">
    <table class="table">
      <thead>
        <tr>
          <th>时间</th>
          <th>操作者</th>
          <th>操作</th>
          <th>目标</th>
          <th>摘要</th>
          <th v-if="!compact">来源</th>
        </tr>
      </thead>
      <tbody>
        <tr v-if="!items.length">
          <td :colspan="compact ? 5 : 6" class="table-empty">{{ loading ? "加载中…" : "暂无记录" }}</td>
        </tr>
        <template v-for="log in items" :key="log.id">
          <tr>
            <td class="cell-time">{{ formatDateTime(log.createdAt, true) }}</td>
            <td>
              <span class="cell-title">{{ log.actorUsername || "—" }}</span>
            </td>
            <td>
              <span class="chip" :class="actionChip(log.action)">{{ label(AUDIT_ACTION_LABELS, log.action) }}</span>
            </td>
            <td>
              <RouterLink v-if="log.targetUserId && log.targetUsername" :to="{ name: 'user-detail', params: { id: log.targetUserId } }">
                {{ log.targetUsername }}
              </RouterLink>
              <span v-else-if="log.targetUserId" class="faint" title="账号已删除">{{ shortId(log.targetUserId) }}</span>
              <div v-if="log.targetId && log.targetId !== log.targetUserId" class="cell-muted mono">{{ log.targetType }} · {{ shortId(log.targetId) }}</div>
            </td>
            <td class="summary-cell">
              <span class="cell-muted">{{ summarize(log) }}</span>
              <button v-if="log.summary" class="btn btn-ghost btn-sm" type="button" @click="toggle(log.id)">
                {{ expanded.has(log.id) ? "收起" : "详情" }}
              </button>
            </td>
            <td v-if="!compact" class="cell-muted">
              <div class="mono">{{ log.ip || "—" }}</div>
              <div class="ua" :title="log.userAgent">{{ log.userAgent }}</div>
            </td>
          </tr>
          <tr v-if="expanded.has(log.id)" class="detail-row">
            <td :colspan="compact ? 5 : 6">
              <pre class="json">{{ JSON.stringify(log.summary, null, 2) }}</pre>
            </td>
          </tr>
        </template>
      </tbody>
    </table>
  </div>
</template>

<script setup lang="ts">
import { reactive } from "vue";
import type { AuditLogEntry } from "../types";
import { formatBusinessTime, formatDateTime } from "../utils/format";
import { AUDIT_ACTION_LABELS, BATCH_ACTION_LABELS, label } from "../utils/labels";

withDefaults(defineProps<{ items: AuditLogEntry[]; loading?: boolean; compact?: boolean }>(), {
  loading: false,
  compact: false
});

const expanded = reactive(new Set<number>());

function toggle(id: number) {
  if (expanded.has(id)) expanded.delete(id);
  else expanded.add(id);
}

const shortId = (id: string) => (id.length > 14 ? `${id.slice(0, 8)}…` : id);

function actionChip(action: string) {
  if (action.endsWith("delete") || action === "auth.login_failed") return "is-danger";
  if (action.startsWith("data.")) return "is-primary";
  if (action.startsWith("role.") || action.startsWith("user.")) return "is-violet";
  return "";
}

/** 摘要的一行文字说明。 */
function summarize(log: AuditLogEntry): string {
  const s = (log.summary ?? {}) as Record<string, unknown>;
  if (typeof s.action === "string") {
    return `${label(BATCH_ACTION_LABELS, s.action)} · ${s.affected ?? 0} 条`;
  }
  if (log.action === "data.record.cleanup") return `清理 ${formatBusinessTime(String(s.before))} 之前 · ${s.affected} 条`;
  if (log.action === "auth.console_login") {
    return `${s.method === "qr" ? "扫码 · " : ""}${s.deviceName ?? ""}${s.hasConsoleAccess === false ? " · 无后台权限，已拒绝" : ""}`;
  }
  if (log.action === "auth.qr_login") return String(s.deviceName ?? "");
  if (log.action === "data.export") return `待办 ${s.tasks} · 循环 ${s.recurringTasks} · 记录 ${s.reminderRecords}`;
  if (log.action === "session.revoke") return `下线 ${s.revoked} 台设备`;
  if (log.action.startsWith("release.")) return `v${s.version ?? ""} ${s.platform ?? ""}`;
  if (log.action === "auth.login_failed") return s.locked ? "已触发登录锁定" : "密码错误";
  if (s.before && s.after) {
    const before = s.before as Record<string, unknown>;
    const after = s.after as Record<string, unknown>;
    const changed = Object.keys(after).filter((key) => JSON.stringify(before[key]) !== JSON.stringify(after[key]));
    return changed.length ? `修改：${changed.join("、")}` : "";
  }
  if (log.action.endsWith(".update")) return `修改：${Object.keys(s).join("、")}`;
  if (typeof s.username === "string") return s.username;
  return "";
}
</script>

<style scoped>
.summary-cell {
  max-width: 360px;
}

.ua {
  max-width: 220px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.detail-row td {
  background: var(--bg-subtle);
}

.json {
  margin: 0;
  padding: 10px;
  max-height: 320px;
  overflow: auto;
  border-radius: var(--radius-xs);
  background: var(--bg-muted);
  font-family: var(--font-mono);
  font-size: 12px;
  white-space: pre-wrap;
  word-break: break-all;
}
</style>
