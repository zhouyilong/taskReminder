<template>
  <div class="wba">
    <div class="wba-grid-2">
      <div class="wba-card">
        <span class="wba-card-title">名单（{{ names.length }} 人）</span>
        <textarea v-model="text" class="wba-textarea wba-names" placeholder="每行一个名字，也可用逗号或顿号分隔"></textarea>
        <span class="wba-status">名单保存在本机，下次打开还在。</span>
      </div>
      <div class="wba-card">
        <div class="segmented" role="radiogroup" aria-label="方式">
          <button type="button" role="radio" class="segmented-item" :class="{ active: mode === 'pick' }" :aria-checked="mode === 'pick'" @click="mode = 'pick'">抽取</button>
          <button type="button" role="radio" class="segmented-item" :class="{ active: mode === 'group' }" :aria-checked="mode === 'group'" @click="mode = 'group'">分组</button>
        </div>
        <div class="wba-toolbar">
          <label class="wba-label" for="wba-pick-count">{{ mode === "pick" ? "抽取人数" : "分成几组" }}</label>
          <input id="wba-pick-count" v-model.number="count" type="number" class="input wba-count" min="1" :max="Math.max(1, names.length)" />
          <button type="button" class="button" :disabled="!names.length" @click="draw">{{ mode === "pick" ? "开始抽取" : "随机分组" }}</button>
          <button type="button" class="button secondary" :disabled="!resultText" @click="copyResult">复制结果</button>
        </div>
        <div v-if="mode === 'pick' && picked.length" class="wba-chip-list" aria-live="polite">
          <span v-for="(name, index) in picked" :key="name" class="wba-pick">{{ index + 1 }}. {{ name }}</span>
        </div>
        <div v-if="mode === 'group' && groups.length" class="wba-groups" aria-live="polite">
          <div v-for="(group, index) in groups" :key="index" class="wba-group">
            <span class="wba-label">第 {{ index + 1 }} 组（{{ group.length }} 人）</span>
            <span>{{ group.join("、") }}</span>
          </div>
        </div>
        <span v-if="!names.length" class="wba-status">先在左侧填写名单。</span>
        <span v-if="message" class="wba-status is-ok">{{ message }}</span>
      </div>
    </div>
  </div>
</template>

<script setup lang="ts">
// 随机抽签（v3.2.8）：加密安全的随机数，名单存本机。
import { computed, ref, watch } from "vue";
import { appStorage, copyText, secureRandomInt } from "../../sdk";
import { groupNames, parseNames, pickNames } from "./logic";

const storage = appStorage("random-pick");
const text = ref(storage.get("names", ""));
const mode = ref<"pick" | "group">(storage.get("mode", "pick"));
const count = ref<number>(storage.get("count", 1));
const names = computed(() => parseNames(text.value));
const picked = ref<string[]>([]);
const groups = ref<string[][]>([]);
const message = ref("");

watch(text, value => storage.set("names", value.slice(0, 20000)));
watch(mode, value => storage.set("mode", value));
watch(count, value => storage.set("count", value));

const draw = () => {
  const n = Math.max(1, Math.trunc(Number(count.value) || 1));
  message.value = "";
  if (mode.value === "pick") picked.value = pickNames(names.value, n, secureRandomInt);
  else groups.value = groupNames(names.value, n, secureRandomInt);
};

const resultText = computed(() =>
  mode.value === "pick"
    ? picked.value.join("、")
    : groups.value.map((group, index) => `第 ${index + 1} 组：${group.join("、")}`).join("\n")
);

const copyResult = async () => {
  message.value = (await copyText(resultText.value)) ? "已复制结果" : "复制失败";
};
</script>

<style scoped>
.wba-names {
  min-height: 260px;
}

.wba-count {
  width: 90px;
}

.wba-pick {
  padding: 8px 14px;
  border: 1px solid transparent;
  border-radius: var(--radius-sm);
  background: var(--primary-soft);
  color: var(--primary-text);
  font-size: var(--font-title);
  font-weight: var(--weight-semibold);
}

.wba-groups {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.wba-group {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background: var(--bg-muted);
  color: var(--text-title);
}
</style>
