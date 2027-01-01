<template>
  <div class="wba wba-json">
    <div class="wba-toolbar">
      <button type="button" class="button" @click="run('format')">格式化</button>
      <button type="button" class="button secondary" @click="run('minify')">压缩</button>
      <button type="button" class="button secondary" @click="run('validate')">校验</button>
      <button type="button" class="button secondary" :disabled="!output" @click="copyOutput">复制结果</button>
      <button type="button" class="button secondary" :disabled="!input" @click="clear">清空</button>
      <span class="wba-spacer"></span>
      <label class="wba-label" for="wba-json-indent">缩进</label>
      <select id="wba-json-indent" v-model="indent" class="select">
        <option :value="2">2 空格</option>
        <option :value="4">4 空格</option>
        <option value="tab">Tab</option>
      </select>
    </div>
    <div class="wba-grid-2 wba-json-panes">
      <label class="wba-field">
        <span class="wba-label">输入</span>
        <textarea
          ref="inputEl"
          v-model="input"
          class="wba-textarea wba-mono"
          spellcheck="false"
          :placeholder="shortcutText('粘贴 JSON，按 Ctrl+Enter 格式化')"
          @keydown.ctrl.enter.prevent="run('format')"
          @keydown.meta.enter.prevent="run('format')"
        ></textarea>
      </label>
      <label class="wba-field">
        <span class="wba-label">结果（只读）</span>
        <textarea :value="output" class="wba-textarea wba-mono" spellcheck="false" readonly></textarea>
      </label>
    </div>
    <span class="wba-status" :class="statusClass">
      {{ status }}
      <button v-if="error" type="button" class="wba-link" @click="jumpToError">定位到出错位置</button>
    </span>
  </div>
</template>

<script setup lang="ts">
// JSON 格式化（v3.2.8）：输入内容保存在本机，下次打开还在。
import { computed, ref, watch } from "vue";
import { appStorage, copyText } from "../../sdk";
import { byteLength, formatJson, minifyJson, validateJson, type JsonError, type JsonIndent } from "./logic";
import { shortcutText } from "../../../platform";

const storage = appStorage("json-format");
const input = ref(storage.get("input", ""));
const indent = ref<JsonIndent>(storage.get<JsonIndent>("indent", 2));
const output = ref("");
const error = ref<JsonError | null>(null);
const status = ref("");
const inputEl = ref<HTMLTextAreaElement | null>(null);

let saveTimer: ReturnType<typeof setTimeout> | undefined;
watch(input, value => {
  if (saveTimer) clearTimeout(saveTimer);
  // 太大的内容不存，避免占满本机存储。
  saveTimer = setTimeout(() => storage.set("input", value.length <= 200_000 ? value : ""), 400);
});
watch(indent, value => storage.set("indent", value));

const statusClass = computed(() => (error.value ? "is-error" : output.value || status.value.startsWith("合法") ? "is-ok" : ""));

const run = (action: "format" | "minify" | "validate") => {
  if (action === "validate") {
    error.value = validateJson(input.value);
    status.value = error.value ? describe(error.value) : `合法 JSON · ${byteLength(input.value)} 字节`;
    return;
  }
  const result = action === "format" ? formatJson(input.value, indent.value) : minifyJson(input.value);
  if (result.ok) {
    output.value = result.output;
    error.value = null;
    status.value = `合法 JSON · ${result.lines} 行 · ${byteLength(result.output)} 字节`;
  } else {
    error.value = result.error;
    status.value = describe(result.error);
  }
};

const describe = (err: JsonError) => `第 ${err.line} 行第 ${err.column} 列：${err.message}`;

const jumpToError = () => {
  const el = inputEl.value;
  if (!el || !error.value) return;
  el.focus();
  el.setSelectionRange(error.value.offset, Math.min(error.value.offset + 1, input.value.length));
};

const copyOutput = async () => {
  status.value = (await copyText(output.value)) ? "已复制结果" : "复制失败";
};

const clear = () => {
  input.value = "";
  output.value = "";
  error.value = null;
  status.value = "";
};
</script>

<style scoped>
.wba-json-panes .wba-textarea {
  min-height: 420px;
  white-space: pre;
  overflow: auto;
}

.wba-link {
  margin-left: 8px;
  padding: 0;
  border: none;
  background: none;
  color: inherit;
  font: inherit;
  text-decoration: underline;
  cursor: pointer;
}
</style>
