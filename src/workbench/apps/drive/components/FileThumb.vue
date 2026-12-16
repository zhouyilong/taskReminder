<template>
  <span class="drv-thumb" :class="[`tone-${tone}`, { 'is-image': url }]" aria-hidden="true">
    <img v-if="url" :src="url" alt="" draggable="false" @error="url = ''" />
    <Ico v-else-if="folder" :d="ICONS.folder" :size="18" />
    <template v-else>{{ fileBadge(name) }}</template>
  </span>
</template>

<script setup lang="ts">
// 列表左侧的图标：文件夹、图片缩略图（进入可视区域才加载）或扩展名。
import { computed, getCurrentInstance, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { drive } from "../../../sdk";
import type { ChatAttachment, ChatFileSource } from "../../../../types";
import { ICONS } from "../icons";
import { fileBadge, fileTone } from "../logic";
import Ico from "./Ico.vue";

const props = defineProps<{ name: string; folder?: boolean; source?: ChatFileSource; file?: ChatAttachment | null }>();
const tone = computed(() => (props.folder ? "blue" : fileTone(props.name)));
const url = ref("");
const image = computed(() => Boolean(props.source && props.file?.available && props.file.mime.startsWith("image/")));

let visible = false;
const load = async () => {
  const { source, file } = props;
  if (!visible || !image.value || !source || !file) return;
  try {
    const loaded = await drive.fileUrl(source, file, true);
    if (props.file?.sha256 === file.sha256) url.value = loaded;
  } catch {
    // 取不到缩略图时显示扩展名。
  }
};

watch(
  () => props.file?.sha256,
  () => {
    url.value = "";
    void load();
  }
);

let observer: IntersectionObserver | null = null;
const instance = getCurrentInstance();
onMounted(() => {
  if (typeof IntersectionObserver === "undefined") {
    visible = true;
    void load();
    return;
  }
  observer = new IntersectionObserver(entries => {
    if (!entries.some(entry => entry.isIntersecting)) return;
    observer?.disconnect();
    visible = true;
    void load();
  });
  observer.observe(instance!.proxy!.$el as Element);
});
onBeforeUnmount(() => observer?.disconnect());
</script>
