<template>
  <Modal :open="!sending" :title="title" size="form" hide-footer @close="emit('close')">
    <div class="drv-share">
      <template v-if="!result">
        <div class="drv-share-what">
          <FileThumb :name="whatName" :folder="whatFolder" />
          <span class="drv-name" :title="whatTitle">{{ whatTitle }}</span>
        </div>
        <div class="form-grid">
          <span class="form-grid-label">有效期</span>
          <div class="form-grid-control">
            <div class="segmented" role="radiogroup" aria-label="有效期">
              <button
                v-for="option in expiryOptions"
                :key="option.label"
                type="button"
                role="radio"
                class="segmented-item"
                :class="{ active: expiry === option.days }"
                :aria-checked="expiry === option.days"
                @click="expiry = option.days"
              >
                {{ option.label }}
              </button>
            </div>
          </div>
          <span class="form-grid-label">提取码</span>
          <div class="form-grid-control">
            <div class="segmented" role="radiogroup" aria-label="提取码方式">
              <button
                v-for="option in PASSWORD_MODES"
                :key="option.key"
                type="button"
                role="radio"
                class="segmented-item"
                :class="{ active: mode === option.key }"
                :aria-checked="mode === option.key"
                @click="setMode(option.key)"
              >
                {{ option.label }}
              </button>
            </div>
            <template v-if="mode !== 'none'">
              <input
                ref="passwordInput"
                v-model="password"
                class="input drv-share-code"
                maxlength="8"
                autocomplete="off"
                spellcheck="false"
                aria-label="提取码"
                :readonly="mode === 'random'"
              />
              <button v-if="mode === 'random'" type="button" class="button ghost drv-sm" @click="password = randomPassword()">换一个</button>
            </template>
          </div>
        </div>
        <p class="drv-faint">{{ hint }}</p>
        <p v-if="error" class="drv-error" role="alert">{{ error }}</p>
        <div class="drv-modal-actions">
          <span class="drv-spacer"></span>
          <button type="button" class="button secondary" @click="emit('close')">取消</button>
          <button type="button" class="button" :disabled="busy" @click="submit">{{ busy ? "请稍候…" : editing ? "保存" : "创建链接" }}</button>
        </div>
      </template>

      <template v-else>
        <p class="drv-share-done">
          <span class="status-pill is-running">已创建</span>
          <span>{{ expiryText(result.expiresAt) }}，拿到链接{{ result.password ? "和提取码" : "" }}的人用浏览器就能打开</span>
        </p>
        <div class="drv-share-link">
          <input class="input" readonly :value="link" aria-label="分享链接" @focus="($event.target as HTMLInputElement).select()" />
        </div>
        <p v-if="result.password" class="drv-share-pass">
          提取码 <strong>{{ result.password }}</strong>
        </p>
        <label v-if="result.password" class="drv-share-check">
          <input v-model="withPassword" type="checkbox" />
          <span>链接里带上提取码（打开时自动填写）</span>
        </label>
        <p v-if="error" class="drv-error" role="alert">{{ error }}</p>
        <div class="drv-modal-actions">
          <button type="button" class="button ghost" @click="sending = true">发送到聊天…</button>
          <span class="drv-spacer"></span>
          <button type="button" class="button secondary" @click="emit('close')">完成</button>
          <button type="button" class="button" @click="copy">复制链接{{ result.password && !withPassword ? "和提取码" : "" }}</button>
        </div>
      </template>
    </div>
  </Modal>
  <DriveSendModal v-if="sending && result" :text="text" @close="sending = false" @done="sent" />
</template>

<script setup lang="ts">
// 新建分享（选中的文件与文件夹）或修改已有分享的有效期与提取码（v3.2.23）。
import { computed, nextTick, ref } from "vue";
import Modal from "../../../../components/Modal.vue";
import { copyText } from "../../../sdk";
import { DEFAULT_EXPIRY_DAYS, EXPIRY_OPTIONS, expiryText, normalizePassword, passwordError, randomPassword, shareLink, shareText } from "../share";
import { createShare, errorText, state, updateShare } from "../store";
import type { DriveNode, DriveShare } from "../types";
import DriveSendModal from "./DriveSendModal.vue";
import FileThumb from "./FileThumb.vue";

const props = defineProps<{
  /** 新建：所在微盘与选中的项。 */
  spaceKey?: string;
  nodes?: DriveNode[];
  /** 修改已有的分享。 */
  share?: DriveShare;
}>();
const emit = defineEmits<{ close: []; done: [text: string]; saved: [share: DriveShare] }>();

type Mode = "random" | "custom" | "none";
const PASSWORD_MODES: { key: Mode; label: string }[] = [
  { key: "random", label: "系统随机" },
  { key: "custom", label: "自定义" },
  { key: "none", label: "不设置" }
];
const KEEP = -1;

const editing = computed(() => Boolean(props.share));
const title = computed(() => (editing.value ? "修改分享" : "分享"));
const nodes = computed(() => props.nodes ?? []);
const whatTitle = computed(() => {
  if (props.share) return props.share.title;
  const first = nodes.value[0]?.name ?? "";
  return nodes.value.length > 1 ? `${first} 等 ${nodes.value.length} 项` : first;
});
const whatName = computed(() => (props.share ? props.share.title : (nodes.value[0]?.name ?? "")));
const whatFolder = computed(() => (props.share ? props.share.folder : nodes.value.length === 1 && nodes.value[0].kind === "folder"));

// 修改时多一个“不变”，默认不改有效期。
const expiryOptions = computed(() => (editing.value ? [{ days: KEEP, label: "不变" }, ...EXPIRY_OPTIONS] : EXPIRY_OPTIONS));
const expiry = ref<number | null>(editing.value ? KEEP : DEFAULT_EXPIRY_DAYS);
const initialPassword = props.share ? (props.share.password ?? "") : null;
const mode = ref<Mode>(initialPassword === null ? "random" : initialPassword ? "custom" : "none");
const password = ref(initialPassword || randomPassword());
const passwordInput = ref<HTMLInputElement | null>(null);
const setMode = (value: Mode) => {
  mode.value = value;
  if (value === "random") password.value = randomPassword();
  if (value === "custom") void nextTick(() => passwordInput.value?.select());
};
const hint = computed(() =>
  mode.value === "none"
    ? "不设置提取码时，拿到链接的人都能查看和下载，请谨慎使用。"
    : "提取码为 4–8 位字母或数字，不区分大小写。打开链接时需要输入。"
);

const busy = ref(false);
const error = ref("");
const result = ref<DriveShare | null>(null);
const withPassword = ref(false);
const sending = ref(false);
const serverUrl = computed(() => state.status?.serverUrl ?? "");
const link = computed(() => (result.value ? shareLink(result.value, serverUrl.value, withPassword.value) : ""));
const text = computed(() => (result.value ? shareText(result.value, serverUrl.value, withPassword.value) : ""));

const submit = async () => {
  if (busy.value) return;
  const code = mode.value === "none" ? null : normalizePassword(password.value);
  if (code !== null && passwordError(code)) {
    error.value = passwordError(code);
    return;
  }
  busy.value = true;
  error.value = "";
  try {
    if (props.share) {
      const patch: { expiresInDays?: number | null; password?: string | null } = {};
      if (expiry.value !== KEEP) patch.expiresInDays = expiry.value;
      if (code !== (props.share.password ?? null)) patch.password = code;
      const saved = Object.keys(patch).length ? await updateShare(props.share.id, patch) : props.share;
      emit("saved", saved);
      emit("close");
    } else {
      result.value = await createShare(
        props.spaceKey ?? "",
        nodes.value.map(node => node.id),
        expiry.value,
        code
      );
      emit("saved", result.value);
    }
  } catch (caught) {
    error.value = errorText(caught);
  } finally {
    busy.value = false;
  }
};

const copy = async () => {
  error.value = "";
  // 没有带进链接时，提取码写在文案里一起复制。
  const content = result.value?.password && !withPassword.value ? text.value : link.value;
  if (await copyText(content)) {
    emit("done", "已复制分享链接");
    emit("close");
  } else error.value = "复制失败，请手动选中链接复制";
};
const sent = (name: string) => {
  emit("done", `已发送给 ${name}`);
  emit("close");
};
</script>
