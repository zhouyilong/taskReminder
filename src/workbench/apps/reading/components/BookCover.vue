<template>
  <div class="rd-cover" :class="[`tone-${tone}`, `is-${size}`]" :title="book.title">
    <img v-if="url" :src="url" :alt="book.title" draggable="false" @error="url = ''" />
    <template v-else>
      <span class="rd-cover-glyph">{{ glyph }}</span>
      <span v-if="size !== 'sm'" class="rd-cover-title">{{ book.title }}</span>
    </template>
  </div>
</template>

<script setup lang="ts">
// 书的封面：有图片时显示缩略图（大尺寸显示大图），没有时按书名生成色块。
import { computed, ref, watch } from "vue";
import { coverUrl } from "../covers";
import { coverGlyph, coverTone } from "../logic";
import { state } from "../store";
import type { ReadingBook } from "../types";

const props = withDefaults(defineProps<{ book: ReadingBook; size?: "sm" | "md" | "lg" }>(), { size: "md" });
const url = ref("");
const tone = computed(() => coverTone(props.book.title));
const glyph = computed(() => coverGlyph(props.book.title));

watch(
  () => [props.book.cover?.sha256, props.book.cover?.thumb, props.size],
  async () => {
    url.value = "";
    const cover = props.book.cover;
    if (!cover) return;
    const sha = props.size === "lg" ? cover.sha256 : cover.thumb;
    const readerId = state.currentId;
    try {
      const result = await coverUrl(readerId, sha);
      if (props.book.cover && (props.book.cover.sha256 === sha || props.book.cover.thumb === sha)) url.value = result;
    } catch {
      url.value = "";
    }
  },
  { immediate: true }
);
</script>
