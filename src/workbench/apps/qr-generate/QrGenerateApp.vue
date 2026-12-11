<template>
  <div class="wba wba-qr">
    <div class="wba-card">
      <label class="wba-field">
        <span class="wba-label">文本或链接（{{ check.bytes }} / {{ QR_MAX_BYTES }} 字节）</span>
        <textarea v-model="text" class="wba-textarea" placeholder="输入要生成二维码的文本或链接"></textarea>
      </label>
      <div class="wba-toolbar">
        <label class="wba-label" for="wba-qr-size">图片尺寸</label>
        <select id="wba-qr-size" v-model.number="pixels" class="select">
          <option v-for="size in QR_SIZES" :key="size" :value="size">{{ size }} × {{ size }}</option>
        </select>
        <span class="wba-spacer"></span>
        <button type="button" class="button" :disabled="!check.ok" @click="copyImage">复制图片</button>
        <button type="button" class="button secondary" :disabled="!check.ok" @click="copyContent">复制文本</button>
      </div>
    </div>
    <div class="wba-card wba-qr-preview">
      <div v-if="check.ok" class="wba-qr-box">
        <QrCode :value="text" label="生成的二维码" />
      </div>
      <span v-else class="wba-status" :class="{ 'is-error': text.trim() }">{{ check.ok ? "" : check.error }}</span>
    </div>
    <span class="wba-status" :class="{ 'is-ok': message.ok, 'is-error': message.error }">{{ message.text || "二维码为白底黑码，任何主题下都便于扫描。" }}</span>
  </div>
</template>

<script setup lang="ts">
// 二维码生成（v3.2.8）：复用扫码登录的二维码组件；复制为 PNG 图片。
import { computed, ref, watch } from "vue";
import QrCode from "../../../components/QrCode.vue";
import { qrSvg } from "../../../qrLogin";
import { appStorage, copyText } from "../../sdk";
import { QR_MAX_BYTES, QR_SIZES, checkQrText, qrSvgMarkup } from "./logic";

const storage = appStorage("qr-generate");
const text = ref(storage.get("text", ""));
const pixels = ref<number>(storage.get("pixels", 512));
const check = computed(() => checkQrText(text.value));
const message = ref<{ text: string; ok?: boolean; error?: boolean }>({ text: "" });

watch(text, value => storage.set("text", value.slice(0, 4000)));
watch(pixels, value => storage.set("pixels", value));

const toPngBlob = async (): Promise<Blob> => {
  const { size, path } = qrSvg(text.value);
  const svg = qrSvgMarkup(size, path, pixels.value);
  const image = new Image();
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(svg)}`;
  await image.decode();
  const canvas = document.createElement("canvas");
  canvas.width = pixels.value;
  canvas.height = pixels.value;
  const context = canvas.getContext("2d");
  if (!context) throw new Error("无法生成图片");
  context.imageSmoothingEnabled = false;
  context.drawImage(image, 0, 0, pixels.value, pixels.value);
  return await new Promise<Blob>((resolve, reject) =>
    canvas.toBlob(blob => (blob ? resolve(blob) : reject(new Error("无法生成图片"))), "image/png")
  );
};

const copyImage = async () => {
  try {
    const blob = await toPngBlob();
    await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
    message.value = { text: "已复制二维码图片，可直接粘贴到聊天或文档", ok: true };
  } catch (error) {
    console.warn("[qr-generate] 复制图片失败", error);
    message.value = { text: "复制图片失败，当前环境不支持图片剪贴板", error: true };
  }
};

const copyContent = async () => {
  message.value = (await copyText(text.value)) ? { text: "已复制文本", ok: true } : { text: "复制失败", error: true };
};
</script>

<style scoped>
.wba-qr-preview {
  align-items: center;
  justify-content: center;
  min-height: 300px;
}

.wba-qr-box {
  width: 260px;
  height: 260px;
  padding: 12px;
  border-radius: var(--radius-sm);
  background: var(--qr-bg);
}
</style>
