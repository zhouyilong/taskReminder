<template>
  <div class="wba">
    <div class="wba-card wba-now">
      <div class="wba-field">
        <span class="wba-label">当前时间戳（秒）</span>
        <span class="wba-big wba-mono">{{ Math.floor(now / 1000) }}</span>
      </div>
      <div class="wba-field">
        <span class="wba-label">毫秒</span>
        <span class="wba-mono wba-now-ms">{{ now }}</span>
      </div>
      <span class="wba-spacer"></span>
      <button type="button" class="button secondary" @click="paused = !paused">{{ paused ? "继续刷新" : "暂停刷新" }}</button>
      <button type="button" class="button secondary" @click="copy(String(Math.floor(now / 1000)))">复制秒</button>
    </div>

    <div class="wba-grid-2">
      <div class="wba-card">
        <span class="wba-card-title">时间戳 → 时间</span>
        <input v-model="stampText" class="input wba-mono" placeholder="如 1796864400 或 1796864400000" aria-label="时间戳" />
        <template v-if="stamp.ok">
          <div class="wba-kv"><span class="wba-label">识别为</span><span>{{ stamp.unit === "s" ? "秒" : "毫秒" }}</span></div>
          <div class="wba-kv"><span class="wba-label">本地时间</span><span>{{ formatLocal(stamp.ms) }}</span></div>
          <div class="wba-kv"><span class="wba-label">UTC</span><span class="wba-mono">{{ formatUtc(stamp.ms) }}</span></div>
          <div class="wba-kv"><span class="wba-label">距今</span><span>{{ relativeLabel(stamp.ms, now) }}</span></div>
          <div class="wba-toolbar">
            <button type="button" class="button secondary" @click="copy(formatLocal(stamp.ms, false))">复制本地时间</button>
            <button type="button" class="button secondary" @click="copy(formatUtc(stamp.ms))">复制 UTC</button>
          </div>
        </template>
        <span v-else-if="stampText.trim()" class="wba-status is-error">{{ stamp.error }}</span>
      </div>

      <div class="wba-card">
        <span class="wba-card-title">时间 → 时间戳</span>
        <input v-model="dateText" class="input wba-mono" placeholder="如 2026-12-11 17:30:00" aria-label="日期时间" />
        <template v-if="date.ok">
          <div class="wba-kv"><span class="wba-label">秒</span><span class="wba-mono">{{ Math.floor(date.ms / 1000) }}</span></div>
          <div class="wba-kv"><span class="wba-label">毫秒</span><span class="wba-mono">{{ date.ms }}</span></div>
          <div class="wba-kv"><span class="wba-label">时区</span><span>本机（{{ formatZone(date.ms) }}）</span></div>
          <div class="wba-toolbar">
            <button type="button" class="button secondary" @click="copy(String(Math.floor(date.ms / 1000)))">复制秒</button>
            <button type="button" class="button secondary" @click="copy(String(date.ms))">复制毫秒</button>
          </div>
        </template>
        <span v-else-if="dateText.trim()" class="wba-status is-error">{{ date.error }}</span>
      </div>
    </div>
    <span class="wba-status" :class="{ 'is-ok': copied }">{{ copied || "带 Z 或 +08:00 的 ISO 时间按其时区，其余按本机时区。" }}</span>
  </div>
</template>

<script setup lang="ts">
// 时间戳转换（v3.2.8）。
import { computed, onActivated, onBeforeUnmount, onDeactivated, onMounted, ref } from "vue";
import { copyText } from "../../sdk";
import { formatLocal, formatUtc, formatZone, parseDateTime, parseTimestamp, relativeLabel } from "./logic";

const now = ref(Date.now());
const paused = ref(false);
const stampText = ref(String(Math.floor(Date.now() / 1000)));
const dateText = ref(formatLocal(Date.now(), false));
const stamp = computed(() => parseTimestamp(stampText.value));
const date = computed(() => parseDateTime(dateText.value));
const copied = ref("");

let timer: ReturnType<typeof setInterval> | undefined;
const start = () => {
  stop();
  timer = setInterval(() => {
    if (!paused.value) now.value = Date.now();
  }, 1000);
};
const stop = () => {
  if (timer) clearInterval(timer);
  timer = undefined;
};

let copiedTimer: ReturnType<typeof setTimeout> | undefined;
const copy = async (text: string) => {
  copied.value = (await copyText(text)) ? `已复制：${text}` : "复制失败";
  if (copiedTimer) clearTimeout(copiedTimer);
  copiedTimer = setTimeout(() => (copied.value = ""), 2500);
};

onMounted(start);
onActivated(start);
onDeactivated(stop);
onBeforeUnmount(() => {
  stop();
  if (copiedTimer) clearTimeout(copiedTimer);
});
</script>

<style scoped>
.wba-now {
  flex-direction: row;
  flex-wrap: wrap;
  align-items: center;
  gap: 28px;
}

.wba-now-ms {
  color: var(--text-base);
  font-size: var(--font-heading);
}
</style>
