<template>
  <div id="software-update-settings" class="modal-section" tabindex="-1">
    <strong class="cell-title">软件更新</strong>
    <div class="form-row compact">
      <label>
        <input type="checkbox" v-model="settingsDraft.autoUpdateEnabled">
        自动更新（后台自动检查并下载新版本）
      </label>
    </div>
    <div class="field-hint">下载完成后会在主界面提示。安装和重启由你确认。</div>
    <dl class="software-update-details">
      <dt>当前版本</dt><dd>{{ version ? `v${version}` : "—" }}</dd>
      <dt>更新服务</dt><dd>{{ status?.serverUrl || "—" }}</dd>
      <dt>最近检查</dt><dd>{{ status?.lastCheckAt ? formatDateTime(status.lastCheckAt) : "尚未检查" }}</dd>
      <dt>更新状态</dt><dd>{{ statusText }}</dd>
    </dl>
    <div v-if="status?.release && showRelease" class="software-release">
      <strong>v{{ status.release.version }}</strong>
      <div class="field-hint">{{ formatBytes(status.release.fileSize) }} · {{ formatDateTime(status.release.publishedAt) }}</div>
      <MarkdownView class="software-release-notes" :source="status.release.notes" empty-text="暂无更新说明" />
    </div>
    <p v-if="status && !status.platformSupported" class="field-hint">当前平台可查看版本信息。一键安装支持 Windows x64。</p>
    <p v-if="insecureServer" class="cloud-banner is-warning software-update-warning">当前更新服务使用 HTTP 明文传输，安装包可能在传输中被篡改，建议配置 HTTPS。</p>
    <p v-if="actionError || status?.error" class="software-release-error" role="alert">{{ actionError || status?.error }}</p>
    <template v-if="phase === 'downloading'">
      <progress class="software-update-progress" aria-label="更新包下载进度" :value="downloadProgress.percent" max="100" />
      <div class="field-hint">{{ downloadProgress.bytes }}（{{ downloadProgress.percent }}%）</div>
    </template>
    <div class="form-row compact software-update-actions">
      <button v-if="phase === 'downloading'" type="button" class="button secondary" @click="cancelUpdateDownload">取消下载</button>
      <button v-if="canDownload" type="button" class="button" @click="downloadUpdate">
        {{ phase === 'error' ? "重试下载" : "下载更新" }}
      </button>
      <button v-if="phase === 'ready'" type="button" class="button" @click="openUpdateDialog('install')">立即更新并重启</button>
      <button v-if="!['downloading', 'verifying', 'installing'].includes(phase)"
        type="button" class="button secondary" :disabled="phase === 'checking'" @click="checkForUpdates">
        {{ phase === "checking" ? "检查中…" : showRelease ? "重新检查" : "检查更新" }}
      </button>
      <button type="button" class="button ghost" @click="openChangelog()">查看更新日志</button>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { formatBytes, formatDateTime } from "../format";
import MarkdownView from "./MarkdownView.vue";
import { useSettings } from "../composables/useSettings";
import { useUpdater } from "../composables/useUpdater";
import { useChangelog } from "../composables/useChangelog";

const props = defineProps<{ appVersion: string }>();
const { settingsDraft } = useSettings();
const { status, actionError, downloadProgress, checkForUpdates, downloadUpdate, cancelUpdateDownload, openUpdateDialog } = useUpdater();
const { openChangelog } = useChangelog();
const phase = computed(() => status.value?.phase ?? "idle");
const version = computed(() => status.value?.currentVersion || props.appVersion);
const showRelease = computed(() => ["available", "ready", "error"].includes(phase.value));
const insecureServer = computed(() => status.value && !status.value.secureTransport);
const canDownload = computed(() => status.value?.platformSupported && status.value.release
  && (phase.value === "available" || phase.value === "error"));
const statusText = computed(() => ({
  idle: status.value?.lastCheckAt ? "当前已是最新版本" : "等待检查更新",
  checking: "正在检查更新…",
  available: "发现新版本",
  downloading: "正在下载安装包…",
  verifying: "正在校验安装包完整性…",
  ready: "已下载就绪",
  installing: "正在准备安装并重启…",
  error: "更新遇到问题"
})[phase.value]);
</script>

<style scoped>
.software-update-details {
  display: grid;
  grid-template-columns: max-content minmax(0, 1fr);
  gap: 6px 16px;
  margin: 4px 0;
  color: var(--text-base);
  overflow-wrap: anywhere;
}
.software-update-details dt {
  color: var(--text-muted);
  font-weight: 500;
}
.software-update-details dd {
  margin: 0;
  color: var(--text-base);
  font-weight: 500;
}
.software-release {
  padding: 12px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  background: var(--bg-surface);
  color: var(--text-base);
}
.software-release strong {
  color: var(--text-title);
  font-size: var(--font-lead);
}
.software-release-notes {
  max-height: 220px;
  margin: 6px 0 0;
  overflow: auto;
  color: var(--text-base);
}
.software-update-warning {
  margin: 0;
}
.software-update-progress {
  width: 100%;
  height: 8px;
  accent-color: var(--primary);
}
.software-release-error {
  color: var(--danger-text);
  margin: 0;
}
.software-update-actions {
  gap: 8px;
  flex-wrap: wrap;
}
</style>
