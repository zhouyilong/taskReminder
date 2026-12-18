<template>
  <Modal :open="true" :title="content ? '分享的文件' : '打开分享链接'" :size="content ? 'wide' : 'form'" hide-footer @close="emit('close')">
    <DriveGate>
      <ShareViewer v-if="content" :content="content" :password="password" />
      <form v-else class="drv-share" @submit.prevent="submit">
        <label class="drv-share-label" for="drv-share-text">分享链接</label>
        <textarea
          id="drv-share-text"
          ref="textInput"
          v-model="text"
          class="input drv-share-text"
          rows="3"
          placeholder="粘贴分享链接，可以连同提取码一起粘贴"
          @input="onTextInput"
        ></textarea>
        <template v-if="askPassword">
          <label class="drv-share-label" for="drv-share-password">提取码</label>
          <input id="drv-share-password" ref="passwordInput" v-model="password" class="input drv-share-code" maxlength="8" autocomplete="off" spellcheck="false" />
        </template>
        <p v-if="error" class="drv-error" role="alert">{{ error }}</p>
        <div class="drv-modal-actions">
          <button v-if="browserUrl" type="button" class="button ghost" @click="openInBrowser">在浏览器中打开</button>
          <span class="drv-spacer"></span>
          <button type="button" class="button secondary" @click="emit('close')">取消</button>
          <button type="submit" class="button" :disabled="busy || !parsed">{{ busy ? "正在打开…" : "打开" }}</button>
        </div>
      </form>
    </DriveGate>
  </Modal>
</template>

<script setup lang="ts">
// 应用内打开分享链接（v3.2.23）：从微盘“打开分享链接”或点击聊天里的分享链接进入。
// 本服务器上没有这个分享时（别的服务器的链接），可改用浏览器打开。
import { computed, nextTick, onMounted, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { drive, DriveApiError } from "../../../sdk";
import { parseShareText } from "../share";
import { errorText, openShared, state } from "../store";
import type { SharedContent } from "../types";
import DriveGate from "./DriveGate.vue";
import ShareViewer from "./ShareViewer.vue";

const props = defineProps<{ initialText?: string }>();
const emit = defineEmits<{ close: [] }>();

const text = ref(props.initialText ?? "");
const parsed = computed(() => parseShareText(text.value));
const password = ref(parsed.value?.password ?? "");
const askPassword = ref(Boolean(password.value));
const busy = ref(false);
const error = ref("");
const content = ref<SharedContent | null>(null);
const textInput = ref<HTMLTextAreaElement | null>(null);
const passwordInput = ref<HTMLInputElement | null>(null);
/** 从聊天点进来的链接：打不开时可以交给浏览器。 */
const browserUrl = computed(() => (props.initialText && /^https?:\/\//.test(props.initialText) ? props.initialText : ""));

const onTextInput = () => {
  if (parsed.value?.password) {
    password.value = parsed.value.password;
    askPassword.value = true;
  }
};

const submit = async () => {
  const share = parsed.value;
  if (!share || busy.value) return;
  busy.value = true;
  error.value = "";
  try {
    content.value = await openShared(share.code, password.value.trim());
  } catch (caught) {
    if (caught instanceof DriveApiError && caught.status === 403) {
      // 需要提取码，或提取码错误。
      error.value = password.value.trim() ? errorText(caught) : "";
      askPassword.value = true;
      void nextTick(() => passwordInput.value?.select());
    } else if (caught instanceof DriveApiError && caught.status === 404) {
      error.value = browserUrl.value ? "这个服务器上没有这个分享，可以试试在浏览器中打开" : "分享不存在或已被取消";
    } else error.value = errorText(caught);
  } finally {
    busy.value = false;
  }
};

const openInBrowser = async () => {
  try {
    await drive.openInBrowser(browserUrl.value);
    emit("close");
  } catch (caught) {
    error.value = errorText(caught);
  }
};

// 带着链接打开时，微盘就绪后直接尝试打开（没有提取码会提示输入）。
onMounted(() => {
  if (!parsed.value) void nextTick(() => textInput.value?.focus());
});
watch(
  () => state.phase,
  phase => {
    if (phase === "ready" && props.initialText && parsed.value && !content.value) void submit();
  },
  { immediate: true }
);
</script>
