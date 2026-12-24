<template>
  <div @keydown.esc.stop="close">
    <button
      ref="trigger"
      class="paper-note-color-trigger paper-note-text-color-trigger"
      type="button"
      title="文字颜色"
      aria-label="文字颜色"
      :aria-expanded="open"
      :disabled="!enabled"
      @mousedown.stop.prevent
      @click.stop="toggle"
    >A</button>
    <div
      v-if="open"
      ref="palette"
      class="paper-note-color-menu"
      role="group"
      aria-label="文字颜色选项"
      @mousedown.stop.prevent
    >
      <button class="paper-note-color-option" type="button" title="默认文字颜色" aria-label="默认文字颜色" @click="choose(null)">
        <span class="paper-note-text-color-swatch" aria-hidden="true">A</span>
      </button>
      <button
        v-for="option in NOTE_TEXT_COLORS"
        :key="option.value"
        class="paper-note-color-option"
        type="button"
        :title="option.label"
        :aria-label="option.label"
        @click="choose(option.value)"
      >
        <span class="paper-note-text-color-swatch" :data-note-color="option.value" aria-hidden="true">A</span>
      </button>
    </div>
  </div>
</template>

<script setup lang="ts">
// 便签页脚的“文字颜色”：选中文字后可用。
import { nextTick, ref } from "vue";
import { NOTE_TEXT_COLORS, type NoteTextColor } from "../noteTextColor";

defineProps<{ enabled: boolean }>();
const emit = defineEmits<{ toggle: []; choose: [color: NoteTextColor | null] }>();
const open = defineModel<boolean>("open", { required: true });

const trigger = ref<HTMLButtonElement | null>(null);
const palette = ref<HTMLDivElement | null>(null);

const toggle = async (event: MouseEvent) => {
  emit("toggle");
  open.value = !open.value;
  if (event.detail === 0 && open.value) {
    await nextTick();
    palette.value?.querySelector("button")?.focus();
  }
};

const close = () => {
  if (!open.value) return;
  open.value = false;
  trigger.value?.focus();
};

const choose = (color: NoteTextColor | null) => {
  open.value = false;
  emit("choose", color);
};
</script>
