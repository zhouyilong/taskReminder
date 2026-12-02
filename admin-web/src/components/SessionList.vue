<template>
  <div class="table-wrap">
    <table class="table">
      <thead>
        <tr>
          <th>设备</th>
          <th>首次登录</th>
          <th>最近使用</th>
          <th>过期时间</th>
          <th class="col-actions">操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-if="!sessions.length">
          <td colspan="5" class="table-empty">{{ loading ? "加载中…" : "没有在线设备" }}</td>
        </tr>
        <tr v-for="session in sessions" :key="session.id">
          <td>
            <div class="cell-title">
              {{ session.deviceName || "未命名设备" }}
              <span v-if="session.isCurrent" class="chip is-primary">当前会话</span>
              <span v-else-if="session.deviceId.startsWith('web-console-')" class="chip is-violet">后台</span>
            </div>
            <div class="cell-muted mono" :title="session.deviceId">{{ shortId(session.deviceId) }}</div>
          </td>
          <td class="cell-time">{{ formatDateTime(session.createdAt) }}</td>
          <td class="cell-time" :title="formatDateTime(session.lastUsedAt, true)">{{ formatRelative(session.lastUsedAt) }}</td>
          <td class="cell-time">{{ formatDateTime(session.expiresAt) }}</td>
          <td class="col-actions">
            <button
              v-if="!session.isCurrent && canRevoke"
              class="btn btn-sm btn-danger"
              type="button"
              @click="emit('revoke', session)"
            >
              下线
            </button>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<script setup lang="ts">
import type { SessionInfo } from "../types";
import { formatDateTime, formatRelative } from "../utils/format";

withDefaults(defineProps<{ sessions: SessionInfo[]; loading?: boolean; canRevoke?: boolean }>(), {
  loading: false,
  canRevoke: true
});
const emit = defineEmits<{ revoke: [SessionInfo] }>();

const shortId = (id: string) => (id.length > 24 ? `${id.slice(0, 12)}…${id.slice(-8)}` : id);
</script>
