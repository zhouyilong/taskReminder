<template>
  <AttentionSetting :app-key="appKey" />
  <div class="family-settings">
    <template v-if="boards.length">
      <span class="fam-setting-label">在这台电脑上提醒：</span>
      <label v-for="item in boards" :key="item.spaceId" class="family-setting">
        <input type="checkbox" :checked="!muted.includes(item.spaceId)" @change="toggle(item.spaceId, ($event.target as HTMLInputElement).checked)" />
        <span>{{ item.spaceName }}</span>
      </label>
    </template>
    <span v-else class="fam-setting-label">加入家庭后，可以在这里按家庭关闭提醒</span>
    <span v-if="error" class="wba-status is-error">{{ error }}</span>
  </div>
</template>

<script setup lang="ts">
// 工作台设置里“家庭日历”那一行（v3.2.27）：“今天”页的开关，以及按家庭关闭提醒，只对本机生效。
import { onBeforeUnmount, onMounted, ref } from "vue";
import AttentionSetting from "../../../components/workbench/AttentionSetting.vue";
import { family } from "../../sdk";
import type { FamilyBoard } from "./types";

defineProps<{ appKey: string }>();
const boards = ref<Array<Pick<FamilyBoard, "spaceId" | "spaceName">>>([]);
const muted = ref<string[]>([]);
const error = ref("");

const load = async () => {
  try {
    const state = await family.state();
    boards.value = state.boards.map(({ spaceId, spaceName }) => ({ spaceId, spaceName }));
    muted.value = state.muted;
  } catch (err) {
    console.warn("[family] 读取提醒设置失败", err);
  }
};
const toggle = async (spaceId: string, on: boolean) => {
  error.value = "";
  try {
    muted.value = await family.setMuted(spaceId, !on);
  } catch (err) {
    error.value = `保存失败：${err instanceof Error ? err.message : String(err)}`;
    await load();
  }
};

let stop: (() => void) | null = null;
let alive = true;
onMounted(async () => {
  void load();
  try {
    const off = await family.onChanged(() => void load());
    if (alive) stop = off;
    else off();
  } catch (err) {
    console.warn("[family] 监听变化失败", err);
  }
});
onBeforeUnmount(() => {
  alive = false;
  stop?.();
});
</script>

<style scoped>
.family-settings {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px 14px;
  font-size: var(--font-meta);
}

.fam-setting-label {
  color: var(--text-muted);
}

.family-setting {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  color: var(--text-base);
  cursor: pointer;
}
</style>
