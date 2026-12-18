<template>
  <button
    type="button"
    class="window-pin"
    :class="[iconOnly ? 'is-icon' : 'button secondary', { 'is-active': pinned }]"
    :aria-pressed="pinned"
    :aria-label="iconOnly ? (pinned ? '已锚定' : '锚定') : undefined"
    :title="pinned ? '取消锚定（取消置顶）' : '锚定窗口（置顶，仍可拖动；下次打开回到原来的位置）'"
    @click="toggle"
  >
    <svg viewBox="0 0 1024 1024" aria-hidden="true">
      <path
        d="M628.992 46.208a32 32 0 0 1 22.656 9.344l316.8 316.8a32 32 0 0 1 0 45.248c-30.72 30.72-68.608 37.632-96.192 37.632-11.328 0-21.44-1.152-29.44-2.496l-200.576 200.576a379.328 379.328 0 0 1 10.24 64.832c2.944 44.928-2.048 107.968-46.08 152a32 32 0 0 1-45.248 0l-181.056-180.992-203.648 203.648c-12.48 12.48-78.016 57.728-90.496 45.248-12.48-12.48 32.768-78.08 45.248-90.496l203.648-203.648-180.992-181.056a32 32 0 0 1 0-45.248c44.032-44.032 107.072-49.088 152-46.08a379.008 379.008 0 0 1 64.832 10.24l200.576-200.512a177.408 177.408 0 0 1-2.56-29.504c0-27.52 6.912-65.408 37.696-96.192a32 32 0 0 1 22.592-9.344z"
        :fill="pinned ? 'currentColor' : 'none'"
        stroke="currentColor"
        stroke-width="64"
        stroke-linejoin="round"
      />
    </svg>
    <template v-if="!iconOnly">{{ pinned ? "已锚定" : "锚定" }}</template>
  </button>
</template>

<script setup lang="ts">
// 独立窗口（聊天、工作台应用）的锚定按钮（v3.2.21）：置顶但仍可拖动，状态按窗口存在本机。
import { onMounted, ref } from "vue";
import { api } from "../api";
import { errorMessage } from "../format";

// iconOnly（v3.2.22）：只显示图标（聊天窗口标题栏），名称放在 aria-label 与提示里。
defineProps<{ iconOnly?: boolean }>();

const pinned = ref(false);

onMounted(async () => {
  try {
    pinned.value = await api.standalonePinned();
  } catch (error) {
    console.warn("[window] 读取锚定状态失败", error);
  }
});

const toggle = async () => {
  try {
    pinned.value = await api.setStandalonePinned(!pinned.value);
  } catch (error) {
    alert(`设置锚定失败：${errorMessage(error)}`);
  }
};
</script>

<style scoped>
.window-pin {
  display: inline-flex;
  align-items: center;
  gap: 5px;
}

.window-pin svg {
  width: 13px;
  height: 13px;
}

.window-pin.is-icon {
  justify-content: center;
  width: 30px;
  height: 30px;
  padding: 0;
  border: 1px solid transparent;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
  transition: background 0.16s ease, color 0.16s ease;
}

.window-pin.is-icon svg {
  width: 15px;
  height: 15px;
}

.window-pin.is-icon:hover {
  background: var(--bg-hover);
  color: var(--text-title);
}

.window-pin.is-icon.is-active {
  background: var(--primary-soft);
  color: var(--primary-text);
}
</style>
