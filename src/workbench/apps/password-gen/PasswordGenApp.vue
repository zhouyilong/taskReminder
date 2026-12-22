<template>
  <div class="wba">
    <div class="wba-card">
      <div class="wba-toolbar">
        <label class="wba-label" for="wba-pw-length">长度 {{ options.length }}</label>
        <input id="wba-pw-length" v-model.number="options.length" type="range" :min="MIN_PASSWORD_LENGTH" :max="MAX_PASSWORD_LENGTH" class="wba-range" />
      </div>
      <div class="wba-toolbar">
        <label class="wba-check"><input v-model="options.lower" type="checkbox" /> 小写字母</label>
        <label class="wba-check"><input v-model="options.upper" type="checkbox" /> 大写字母</label>
        <label class="wba-check"><input v-model="options.digits" type="checkbox" /> 数字</label>
        <label class="wba-check"><input v-model="options.symbols" type="checkbox" /> 符号</label>
        <label class="wba-check"><input v-model="options.excludeAmbiguous" type="checkbox" /> 排除易混字符（Il1O0o）</label>
      </div>
      <div class="wba-toolbar">
        <span class="wba-status">强度：<strong :class="`wba-strength is-${strength.level}`">{{ strength.label }}</strong>（约 {{ strength.bits }} 位）</span>
        <span class="wba-spacer"></span>
        <button type="button" class="button" :disabled="!valid" @click="generate">重新生成</button>
      </div>
    </div>
    <div class="wba-card">
      <span class="wba-card-title">生成结果（点击复制，不会保存）</span>
      <span v-if="!valid" class="wba-status is-error">至少选择一种字符</span>
      <button v-for="item in passwords" :key="item" type="button" class="wba-password wba-mono" title="点击复制" @click="copy(item)">
        {{ item }}
      </button>
      <span v-if="message" class="wba-status is-ok">{{ message }}</span>
    </div>
  </div>
</template>

<script setup lang="ts">
// 密码生成（v3.2.8）：只记住选项，不保存生成的密码。
import { computed, reactive, ref, watch } from "vue";
import { appStorage, copyText, secureRandomInt } from "../../sdk";
import {
  DEFAULT_PASSWORD_OPTIONS,
  MAX_PASSWORD_LENGTH,
  MIN_PASSWORD_LENGTH,
  charsets,
  generatePassword,
  passwordStrength,
  type PasswordOptions,
} from "./logic";

const storage = appStorage("password-gen");
const options = reactive<PasswordOptions>({ ...DEFAULT_PASSWORD_OPTIONS, ...storage.get<Partial<PasswordOptions>>("options", {}) });
const passwords = ref<string[]>([]);
const message = ref("");
const valid = computed(() => charsets(options).length > 0);
const strength = computed(() => passwordStrength(options));

const generate = () => {
  message.value = "";
  passwords.value = valid.value
    ? Array.from({ length: 5 }, () => generatePassword(options, secureRandomInt) ?? "")
    : [];
};

watch(
  options,
  value => {
    storage.set("options", value);
    generate();
  },
  { deep: true }
);

const copy = async (text: string) => {
  message.value = (await copyText(text)) ? "已复制，请妥善保管" : "复制失败";
};

generate();
</script>

<style scoped>
.wba-range {
  width: min(360px, 60%);
}

.wba-password {
  padding: 10px 14px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-input);
  color: var(--text-title);
  font-size: var(--font-title);
  text-align: left;
  word-break: break-all;
  cursor: pointer;
}

.wba-password:hover {
  border-color: var(--primary-border);
}

.wba-strength.is-1 {
  color: var(--danger-text);
}

.wba-strength.is-2 {
  color: var(--warning-text);
}

.wba-strength.is-3,
.wba-strength.is-4 {
  color: var(--success-text);
}
</style>
