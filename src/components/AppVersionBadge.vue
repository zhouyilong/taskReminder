<template>
  <button
    v-if="resolvedVersion"
    type="button"
    class="app-version"
    :class="{
      'has-update': versionBadge.highlight,
      'has-error': versionBadge.danger,
      'is-busy': versionBadge.busy,
      'is-clickable': !!versionBadge.action
    }"
    :title="versionBadge.title"
    :aria-label="versionBadge.title"
    :aria-busy="versionBadge.busy"
    :aria-disabled="versionBadge.action === null"
    @click="handleVersionClick"
    @dblclick.stop
  >
    <span v-if="versionBadge.busy" class="app-version-spinner" aria-hidden="true"></span>
    v{{ resolvedVersion }}
    <span v-if="versionBadge.hint" class="app-version-hint" role="status">{{ versionBadge.hint }}</span>
    <span v-if="versionBadge.highlight && !versionBadge.busy" class="app-version-dot" aria-hidden="true"></span>
    <span
      v-if="versionBadge.progress !== null"
      class="app-version-progress"
      role="progressbar"
      aria-label="更新包下载进度"
      aria-valuemin="0"
      aria-valuemax="100"
      :aria-valuenow="versionBadge.progress"
    >
      <span class="app-version-progress-bar" :style="{ width: `${versionBadge.progress}%` }"></span>
    </span>
  </button>
</template>

<script setup lang="ts">
import { computed } from "vue";
import { useUpdater } from "../composables/useUpdater";
import { buildVersionBadge } from "../update";

const props = defineProps<{
  appVersion?: string;
}>();

const { appVersion: sharedVersion, status, badgeFeedback, badgeChecking, openUpdateDialog, checkAndDownload } = useUpdater();
const resolvedVersion = computed(() => props.appVersion || sharedVersion.value);
const versionBadge = computed(() =>
  buildVersionBadge(status.value, resolvedVersion.value, badgeFeedback.value, badgeChecking.value)
);

const handleVersionClick = async () => {
  const action = versionBadge.value.action;
  if (action === "install") {
    openUpdateDialog("install");
  } else if (action === "notes") {
    openUpdateDialog("notes");
  } else if (action === "check") {
    await checkAndDownload();
  }
};
</script>
