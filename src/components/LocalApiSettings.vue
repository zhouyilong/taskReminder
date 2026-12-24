<template>
  <div id="local-api-settings" class="modal-section">
    <strong class="cell-title">AI 与本地接口</strong>
    <div class="form-row compact">
      <label title="让 Claude Code 等 AI 工具通过 MCP 或 REST 查询、新建、修改待办">
        <input type="checkbox" :checked="status?.enabled ?? false" :disabled="busy || !status" @change="toggleEnabled" />
        启用本地接口
      </label>
      <span class="tag">{{ statusText }}</span>
    </div>
    <p class="field-hint">
      只在本机（127.0.0.1）监听，需要访问令牌。开启后，已连接的 AI 工具可以读取你的待办内容，并可能发送给 AI 服务提供方。
    </p>
    <template v-if="status?.enabled">
      <div class="form-row compact">
        <label>端口</label>
        <input
          class="input"
          type="number"
          min="1024"
          max="65535"
          v-model.number="portDraft"
          aria-label="本地接口端口"
          style="width: 110px"
        />
        <button
          v-if="portDraft !== status.port"
          type="button"
          class="button secondary"
          :disabled="busy || !isValidLocalApiPort(portDraft)"
          @click="applyPort"
        >
          应用
        </button>
        <span v-if="portDraft !== status.port && !isValidLocalApiPort(portDraft)" class="field-hint is-warning">端口需为 1024–65535</span>
      </div>
      <div class="form-row compact">
        <label>权限</label>
        <label><input type="checkbox" :checked="status.allowWrite" :disabled="busy" @change="togglePermission('allowWrite')" /> 允许修改</label>
        <label :title="status.allowWrite ? '删除的内容进回收站，可恢复' : '先允许修改'">
          <input
            type="checkbox"
            :checked="status.allowWrite && status.allowDelete"
            :disabled="busy || !status.allowWrite"
            @change="togglePermission('allowDelete')"
          />
          允许删除
        </label>
        <span class="field-hint">{{ permissionHint }}</span>
      </div>
      <div class="form-row compact">
        <label>物品管理</label>
        <label v-for="option in INVENTORY_SCOPE_OPTIONS" :key="option.value">
          <input
            type="radio"
            name="local-api-inventory-scope"
            :aria-label="`物品管理：${option.label}`"
            :value="option.value"
            :checked="status.inventoryScope === option.value"
            :disabled="busy"
            @change="setInventoryScope(option.value, $event)"
          />
          {{ option.label }}
        </label>
      </div>
      <p class="field-hint">{{ inventoryHint }}</p>
      <div class="form-row compact">
        <label>阅读成长</label>
        <label v-for="option in READING_SCOPE_OPTIONS" :key="option.value">
          <input
            type="radio"
            name="local-api-reading-scope"
            :aria-label="`阅读成长：${option.label}`"
            :value="option.value"
            :checked="status.readingScope === option.value"
            :disabled="busy"
            @change="setReadingScope(option.value, $event)"
          />
          {{ option.label }}
        </label>
      </div>
      <p class="field-hint">{{ readingHint }}</p>
      <div class="form-row compact">
        <label>家庭日历</label>
        <label v-for="option in FAMILY_SCOPE_OPTIONS" :key="option.value">
          <input
            type="radio"
            name="local-api-family-scope"
            :aria-label="`家庭日历：${option.label}`"
            :value="option.value"
            :checked="status.familyScope === option.value"
            :disabled="busy"
            @change="setFamilyScope(option.value, $event)"
          />
          {{ option.label }}
        </label>
      </div>
      <p class="field-hint">{{ familyHint }}</p>
      <div class="form-row compact">
        <label>访问令牌</label>
        <code class="local-api-token">{{ token ? (tokenVisible ? token : maskToken(token)) : "••••••••••••" }}</code>
        <button type="button" class="button secondary" :disabled="busy" @click="toggleTokenVisible">
          {{ tokenVisible ? "隐藏" : "显示" }}
        </button>
        <button type="button" class="button secondary" :disabled="busy" @click="copy('token')">复制</button>
        <button type="button" class="button secondary" :disabled="busy" @click="regenerate">重新生成</button>
      </div>
      <div class="form-row compact">
        <label>接入</label>
        <button type="button" class="button secondary" :disabled="busy" @click="copy('claude')">复制 Claude Code 命令</button>
        <button type="button" class="button secondary" :disabled="busy" @click="copy('json')">复制 JSON 配置（Cursor 等）</button>
        <span v-if="copied" class="field-hint" role="status">{{ copied }}</span>
      </div>
      <p class="field-hint">MCP 地址：{{ status.mcpUrl }} · REST 前缀：{{ status.baseUrl }}/api/v1</p>
      <div class="local-api-calls">
        <div class="field-hint">最近调用</div>
        <ul v-if="calls.length" class="local-api-call-list">
          <li v-for="(call, index) in calls" :key="`${call.time}-${index}`" :class="{ 'is-failed': !call.ok }">
            <span class="cell-time">{{ call.time.slice(5, 16).replace("T", " ") }}</span>
            <span class="cell-muted">{{ call.client }}</span>
            <span>{{ localApiToolLabel(call.tool) }}</span>
            <span class="local-api-call-target" :title="call.error || call.target">{{ call.ok ? call.target : call.error }}</span>
          </li>
        </ul>
        <div v-else class="cell-empty">还没有调用</div>
      </div>
    </template>
    <p v-if="error" class="cloud-banner is-danger" role="alert">{{ error }}</p>
  </div>
</template>

<script setup lang="ts">
// 设置弹窗“AI 与本地接口”（v3.2.3）：改动立即保存，不随弹窗“保存”提交。
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { api } from "../api";
import { copyText } from "../clipboard";
import { errorMessage } from "../format";
import {
  claudeCodeCommand,
  FAMILY_SCOPE_OPTIONS,
  familyScopeHint,
  INVENTORY_SCOPE_OPTIONS,
  inventoryScopeHint,
  READING_SCOPE_OPTIONS,
  readingScopeHint,
  isValidLocalApiPort,
  localApiStatusText,
  localApiToolLabel,
  maskToken,
  mcpJsonConfig
} from "../localApi";
import { useDialogs } from "../composables/useDialogs";
import type { LocalApiCall, LocalApiConfig, LocalApiFamilyScope, LocalApiInventoryScope, LocalApiReadingScope, LocalApiStatus } from "../types";
import type { FamilyStatus } from "../workbench/apps/family/types";
import type { InventoryStatus } from "../workbench/apps/inventory/types";
import type { ReadingStatus } from "../workbench/apps/reading/types";

const { confirmAction } = useDialogs();
const status = ref<LocalApiStatus | null>(null);
const calls = ref<LocalApiCall[]>([]);
const token = ref("");
const tokenVisible = ref(false);
const portDraft = ref(18630);
const busy = ref(false);
const error = ref("");
const copied = ref("");
let copiedTimer: ReturnType<typeof setTimeout> | null = null;
const unlisteners: UnlistenFn[] = [];

const statusText = computed(() => (status.value ? localApiStatusText(status.value) : "读取中…"));
const inventoryAvailability = ref<InventoryStatus | null>(null);
const inventoryHint = computed(() =>
  inventoryScopeHint(status.value?.inventoryScope ?? "none", status.value?.allowWrite ?? false, inventoryAvailability.value)
);
const readingAvailability = ref<ReadingStatus | null>(null);
const readingHint = computed(() =>
  readingScopeHint(
    status.value?.readingScope ?? "none",
    status.value?.allowWrite ?? false,
    status.value?.allowDelete ?? false,
    readingAvailability.value
  )
);
const familyAvailability = ref<FamilyStatus | null>(null);
const familyHint = computed(() =>
  familyScopeHint(
    status.value?.familyScope ?? "none",
    status.value?.allowWrite ?? false,
    status.value?.allowDelete ?? false,
    familyAvailability.value
  )
);
const permissionHint = computed(() => {
  if (!status.value?.allowWrite) return "只读：AI 只能查询";
  return status.value.allowDelete ? "可新建、修改、完成与删除" : "可新建、修改与完成，不能删除";
});

const applyStatus = (next: LocalApiStatus) => {
  status.value = next;
  portDraft.value = next.port;
};

const configOf = (current: LocalApiStatus): LocalApiConfig => ({
  enabled: current.enabled,
  port: current.port,
  allowWrite: current.allowWrite,
  allowDelete: current.allowDelete,
  inventoryScope: current.inventoryScope ?? "none",
  readingScope: current.readingScope ?? "none",
  familyScope: current.familyScope ?? "none"
});

const save = async (patch: Partial<LocalApiConfig>) => {
  if (!status.value) return;
  busy.value = true;
  error.value = "";
  try {
    applyStatus(await api.saveLocalApiConfig({ ...configOf(status.value), ...patch }));
  } catch (err) {
    error.value = errorMessage(err);
  } finally {
    busy.value = false;
  }
};

const toggleEnabled = async (event: Event) => {
  const enabled = (event.target as HTMLInputElement).checked;
  await save({ enabled });
  if (enabled && status.value?.enabled && !token.value) {
    try {
      token.value = await api.revealLocalApiToken();
    } catch (err) {
      error.value = errorMessage(err);
    }
  }
};

const togglePermission = (key: "allowWrite" | "allowDelete") => {
  if (!status.value) return;
  void save({ [key]: !status.value[key] });
};

/** 单选框先回到原值，确认后再保存（DOM 已被点选，需手动还原）。 */
const revertRadio = (event: Event | undefined, name: string, previous: string) => {
  const input = event?.target as HTMLInputElement | undefined;
  if (!input) return;
  input.checked = false;
  const selector = `input[name="${name}"][value="${previous}"]`;
  const back = input.form?.querySelector<HTMLInputElement>(selector) ?? document.querySelector<HTMLInputElement>(selector);
  if (back) back.checked = true;
};

/** 物品管理范围：打开家庭访问前先确认（家人的物品也会被 AI 读取）。 */
const setInventoryScope = (scope: LocalApiInventoryScope, event?: Event) => {
  if (!status.value || status.value.inventoryScope === scope) return;
  if (scope !== "all") {
    void save({ inventoryScope: scope });
    return;
  }
  revertRadio(event, "local-api-inventory-scope", status.value.inventoryScope);
  confirmAction({
    title: "允许 AI 访问家庭的物品",
    message:
      "家人放进家庭空间的物品，本机连接的 AI 客户端也能读取，并可能发送给 AI 服务提供方。允许修改时，AI 的改动会记在你的名下，并在动态中标注“经本地 AI”。继续吗？",
    action: async () => {
      await save({ inventoryScope: "all" });
    }
  });
};

/** 阅读成长范围（v3.2.15）：打开“我管理的全部读者”前先确认（孩子等代管读者的数据也会被 AI 读取）。 */
const setReadingScope = (scope: LocalApiReadingScope, event?: Event) => {
  if (!status.value || status.value.readingScope === scope) return;
  if (scope !== "all") {
    void save({ readingScope: scope });
    return;
  }
  revertRadio(event, "local-api-reading-scope", status.value.readingScope ?? "none");
  confirmAction({
    title: "允许 AI 访问全部读者的阅读数据",
    message:
      "孩子等代管读者的阅读数据，本机连接的 AI 客户端也能读取，并可能发送给 AI 服务提供方。允许修改时，AI 的改动会记在你的名下，共同管理人能在动态中看到“经本地 AI”。继续吗？",
    action: async () => {
      await save({ readingScope: "all" });
    }
  });
};

/** 家庭日历（v3.2.27）：打开前先确认（家人的安排也会被 AI 读取，AI 的改动会提醒到家人）。 */
const setFamilyScope = (scope: LocalApiFamilyScope, event?: Event) => {
  if (!status.value || status.value.familyScope === scope) return;
  if (scope !== "all") {
    void save({ familyScope: scope });
    return;
  }
  revertRadio(event, "local-api-family-scope", status.value.familyScope ?? "none");
  confirmAction({
    title: "允许 AI 访问家庭日历",
    message:
      "家人添加的日程、待办与备注，本机连接的 AI 客户端也能读取，并可能发送给 AI 服务提供方。允许修改时，AI 的改动会记在你的名下，家人能看到、到点会收到提醒，动态中会标注“经本地 AI”。继续吗？",
    action: async () => {
      await save({ familyScope: "all" });
    }
  });
};

const applyPort = () => {
  if (isValidLocalApiPort(portDraft.value)) void save({ port: portDraft.value });
};

const ensureToken = async () => {
  if (!token.value) token.value = await api.revealLocalApiToken();
  return token.value;
};

const toggleTokenVisible = async () => {
  try {
    await ensureToken();
    tokenVisible.value = !tokenVisible.value;
  } catch (err) {
    error.value = errorMessage(err);
  }
};

const showCopied = (text: string) => {
  copied.value = text;
  if (copiedTimer) clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => (copied.value = ""), 2500);
};

const copy = async (what: "token" | "claude" | "json") => {
  if (!status.value) return;
  error.value = "";
  try {
    const value = await ensureToken();
    const text =
      what === "token"
        ? value
        : what === "claude"
          ? claudeCodeCommand(status.value.mcpUrl, value)
          : mcpJsonConfig(status.value.mcpUrl, value);
    const ok = await copyText(text);
    showCopied(ok ? (what === "token" ? "已复制令牌" : "已复制，粘贴到终端或配置文件即可") : "复制失败，请手动选择复制");
  } catch (err) {
    error.value = errorMessage(err);
  }
};

const regenerate = () => {
  confirmAction({
    title: "重新生成访问令牌",
    message: "旧令牌会立即失效，已配置的 AI 工具需要换成新令牌。继续吗？",
    action: async () => {
      try {
        token.value = await api.regenerateLocalApiToken();
        tokenVisible.value = true;
        showCopied("已生成新令牌");
      } catch (err) {
        error.value = errorMessage(err);
      }
    }
  });
};

onMounted(async () => {
  try {
    applyStatus(await api.getLocalApiStatus());
  } catch (err) {
    error.value = errorMessage(err);
  }
  try {
    inventoryAvailability.value = await api.inventoryStatus();
  } catch {
    inventoryAvailability.value = null;
  }
  try {
    readingAvailability.value = await api.readingStatus();
  } catch {
    readingAvailability.value = null;
  }
  try {
    familyAvailability.value = await api.familyStatus();
  } catch {
    familyAvailability.value = null;
  }
  try {
    calls.value = await api.listLocalApiCalls();
  } catch (err) {
    console.warn("[local-api] 读取最近调用失败", err);
  }
  try {
    unlisteners.push(await listen<LocalApiStatus>("local-api-status", event => applyStatus(event.payload)));
    unlisteners.push(
      await listen<LocalApiCall>("local-api-call", event => {
        calls.value = [event.payload, ...calls.value].slice(0, 20);
      })
    );
  } catch (err) {
    console.warn("[local-api] 监听状态失败", err);
  }
});

onBeforeUnmount(() => {
  unlisteners.forEach(unlisten => unlisten());
  if (copiedTimer) clearTimeout(copiedTimer);
});
</script>

<style scoped>
.local-api-token {
  padding: 4px 8px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-xs);
  background: var(--bg-surface);
  color: var(--text-base);
  font-size: var(--font-meta);
  max-width: 320px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.local-api-calls {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.local-api-call-list {
  margin: 0;
  padding: 0;
  list-style: none;
  max-height: 180px;
  overflow-y: auto;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
}

.local-api-call-list li {
  display: grid;
  grid-template-columns: max-content minmax(60px, max-content) max-content minmax(0, 1fr);
  gap: 10px;
  align-items: center;
  padding: 5px 10px;
  font-size: var(--font-meta);
  color: var(--text-base);
}

.local-api-call-list li + li {
  border-top: 1px solid var(--border);
}

.local-api-call-list li.is-failed .local-api-call-target {
  color: var(--danger-text);
}

.local-api-call-target {
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
</style>
