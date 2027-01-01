<template>
  <Modal :open="Boolean(avatarTarget)" :title="isGroup ? '群头像' : '我的头像'" hide-footer @close="close">
    <div v-if="avatarTarget" class="avatar-edit" @paste="onPaste">
      <template v-if="source">
        <div
          ref="stage"
          class="avatar-crop"
          role="application"
          aria-label="裁剪头像：拖动调整位置，滚轮缩放"
          @pointerdown="grab"
          @pointermove="move"
          @lostpointercapture="drag = null"
          @wheel.prevent="wheel"
        >
          <img ref="image" :src="source" alt="" draggable="false" :style="imageStyle" @load="measure" @error="loadFailed" />
          <span class="avatar-crop-ring" aria-hidden="true"></span>
        </div>
        <label class="avatar-zoom">
          <span class="cell-muted">缩放</span>
          <input type="range" min="1" :max="MAX_ZOOM" step="0.01" :value="crop.zoom" aria-label="缩放" @input="slide" />
        </label>
        <p class="cell-muted">拖动调整位置，滚轮或滑块缩放</p>
      </template>
      <template v-else>
        <ChatAvatar class="is-huge" :name="avatarTarget.name" :avatar="currentAvatar" />
        <p class="cell-muted">{{ isGroup ? "群成员都能看到" : "聊天中的其他人都能看到" }}；也可以直接粘贴图片（{{ modKeyLabel }}+V）</p>
      </template>
      <p v-if="error" class="chat-error" role="alert">{{ error }}</p>
      <div class="avatar-edit-actions">
        <button v-if="!source && currentAvatar" type="button" class="button ghost is-danger" :disabled="saving" @click="remove">移除头像</button>
        <button type="button" class="button secondary" :disabled="saving" @click="input?.click()">
          {{ source || currentAvatar ? "换一张图片" : "选择图片" }}
        </button>
        <button v-if="source" type="button" class="button" :disabled="saving || !natural.width" @click="save">
          {{ saving ? "正在保存…" : "保存" }}
        </button>
        <button v-else type="button" class="button secondary" @click="close">关闭</button>
      </div>
      <input ref="input" type="file" :accept="ACCEPT" hidden @change="onPick" />
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 个人头像与群头像（v3.2.16）：在本机裁成 256 × 256 再上传。
import { computed, onBeforeUnmount, ref, watch } from "vue";
import ChatAvatar from "./ChatAvatar.vue";
import Modal from "./Modal.vue";
import { AVATAR_SIZE, clampCrop, coverScale, cropSource, MAX_ZOOM, zoomCrop, type CropState } from "../avatarCrop";
import { useChat } from "../composables/useChat";
import { errorMessage } from "../format";
import { modKeyLabel } from "../platform";

const ACCEPT = "image/png,image/jpeg,image/webp,image/gif,image/bmp";
const { avatarTarget, myAvatar, conversations, saveAvatar, removeAvatar } = useChat();

const isGroup = computed(() => Boolean(avatarTarget.value?.conversationId));
const currentAvatar = computed(() => {
  const id = avatarTarget.value?.conversationId;
  return id ? conversations.value.find(item => item.id === id)?.avatar : myAvatar.value;
});

const input = ref<HTMLInputElement | null>(null);
const stage = ref<HTMLElement | null>(null);
const image = ref<HTMLImageElement | null>(null);
const source = ref("");
const natural = ref({ width: 0, height: 0 });
const crop = ref<CropState>({ zoom: 1, x: 0, y: 0 });
const drag = ref<{ x: number; y: number } | null>(null);
const saving = ref(false);
const error = ref("");

const frameSize = () => stage.value?.clientWidth || AVATAR_SIZE;
const imageStyle = computed(() => {
  if (!natural.value.width) return { visibility: "hidden" as const };
  const scale = coverScale(natural.value, frameSize()) * crop.value.zoom;
  return {
    width: `${natural.value.width * scale}px`,
    height: `${natural.value.height * scale}px`,
    transform: `translate(-50%, -50%) translate(${crop.value.x}px, ${crop.value.y}px)`
  };
});

const setSource = (file: Blob | null) => {
  if (source.value) URL.revokeObjectURL(source.value);
  source.value = file ? URL.createObjectURL(file) : "";
  natural.value = { width: 0, height: 0 };
  crop.value = { zoom: 1, x: 0, y: 0 };
  error.value = "";
};

const measure = () => {
  const element = image.value;
  if (element) natural.value = { width: element.naturalWidth, height: element.naturalHeight };
};
const loadFailed = () => {
  setSource(null);
  error.value = "无法读取这张图片，请换一张试试";
};

const onPick = (event: Event) => {
  const element = event.target as HTMLInputElement;
  const file = element.files?.[0];
  // 清空后再次选择同一个文件也会触发。
  element.value = "";
  if (file) setSource(file);
};
const onPaste = (event: ClipboardEvent) => {
  const file = Array.from(event.clipboardData?.files ?? []).find(item => item.type.startsWith("image/"));
  if (!file) return;
  event.preventDefault();
  event.stopPropagation();
  setSource(file);
};
// 弹窗里没有获得焦点的输入框时，粘贴事件落在 body 上。
const onWindowPaste = (event: ClipboardEvent) => {
  if (!event.defaultPrevented) onPaste(event);
};

const grab = (event: PointerEvent) => {
  stage.value?.setPointerCapture(event.pointerId);
  drag.value = { x: event.clientX - crop.value.x, y: event.clientY - crop.value.y };
};
const move = (event: PointerEvent) => {
  if (!drag.value) return;
  crop.value = clampCrop(natural.value, frameSize(), {
    zoom: crop.value.zoom,
    x: event.clientX - drag.value.x,
    y: event.clientY - drag.value.y
  });
};
const wheel = (event: WheelEvent) => {
  const box = stage.value?.getBoundingClientRect();
  if (!box || !event.deltaY || !natural.value.width) return;
  crop.value = zoomCrop(
    natural.value,
    frameSize(),
    crop.value,
    crop.value.zoom * (event.deltaY < 0 ? 1.1 : 1 / 1.1),
    event.clientX - box.left - box.width / 2,
    event.clientY - box.top - box.height / 2
  );
};
const slide = (event: Event) => {
  crop.value = zoomCrop(natural.value, frameSize(), crop.value, Number((event.target as HTMLInputElement).value));
};

const render = async (): Promise<Uint8Array> => {
  const element = image.value;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = AVATAR_SIZE;
  const context = canvas.getContext("2d");
  if (!element || !context) throw new Error("无法处理图片");
  const { x, y, size } = cropSource(natural.value, frameSize(), crop.value);
  // 透明背景垫白底，深色主题下也看得清。
  context.fillStyle = "#ffffff";
  context.fillRect(0, 0, AVATAR_SIZE, AVATAR_SIZE);
  context.imageSmoothingQuality = "high";
  context.drawImage(element, x, y, size, size, 0, 0, AVATAR_SIZE, AVATAR_SIZE);
  const blob = await new Promise<Blob | null>(resolve => canvas.toBlob(resolve, "image/jpeg", 0.9));
  if (!blob) throw new Error("图片编码失败");
  return new Uint8Array(await blob.arrayBuffer());
};

const close = () => {
  avatarTarget.value = null;
};

const run = async (task: () => Promise<unknown>) => {
  if (saving.value) return;
  saving.value = true;
  error.value = "";
  try {
    await task();
    setSource(null);
  } catch (caught) {
    error.value = errorMessage(caught);
  } finally {
    saving.value = false;
  }
};

const save = () => {
  const id = avatarTarget.value?.conversationId ?? null;
  void run(async () => {
    await saveAvatar(await render(), id);
    close();
  });
};
const remove = () => {
  const id = avatarTarget.value?.conversationId ?? null;
  void run(() => removeAvatar(id));
};

watch(avatarTarget, target => {
  setSource(null);
  window.removeEventListener("paste", onWindowPaste);
  if (target) window.addEventListener("paste", onWindowPaste);
});
onBeforeUnmount(() => {
  window.removeEventListener("paste", onWindowPaste);
  setSource(null);
});
</script>

<style scoped>
.avatar-edit {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  text-align: center;
}

.avatar-edit p,
.avatar-zoom span {
  margin: 0;
  font-size: var(--font-meta);
}

.chat-avatar.is-huge {
  width: 112px;
  height: 112px;
  border-radius: var(--radius);
  font-size: 42px;
}

.avatar-crop {
  position: relative;
  width: 240px;
  height: 240px;
  overflow: hidden;
  border-radius: var(--radius);
  background: var(--bg-muted);
  cursor: grab;
  touch-action: none;
}

.avatar-crop:active {
  cursor: grabbing;
}

.avatar-crop img {
  position: absolute;
  top: 50%;
  left: 50%;
  max-width: none;
  user-select: none;
}

/* 提示实际显示的圆角范围。 */
.avatar-crop-ring {
  position: absolute;
  inset: 0;
  border: 2px solid var(--primary);
  border-radius: 33%;
  box-shadow: 0 0 0 80px color-mix(in srgb, var(--bg-content) 55%, transparent);
  pointer-events: none;
}

.avatar-zoom {
  display: flex;
  align-items: center;
  gap: 10px;
  width: 240px;
}

.avatar-zoom input {
  flex: 1;
  accent-color: var(--primary);
}

.avatar-edit-actions {
  display: flex;
  justify-content: center;
  gap: 8px;
  align-self: stretch;
}

.button.ghost.is-danger {
  color: var(--danger-text);
}
</style>
