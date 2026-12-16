<template>
  <Transition name="modal">
    <div v-if="open" class="modal-mask" @click.self="onClose">
      <div class="modal" :class="size === 'wide' ? 'modal-wide' : ''">
        <div class="modal-header">
          <span>{{ title }}</span>
          <div class="modal-header-actions">
            <button
              v-if="showDelete"
              class="modal-delete"
              type="button"
              @click="onDelete"
            >
              删除
            </button>
          </div>
        </div>
        <div class="modal-body">
          <slot />
        </div>
        <div v-if="!hideFooter" class="modal-actions">
          <span v-if="error" class="field-hint is-error modal-error" role="alert">{{ error }}</span>
          <button class="button secondary" type="button" @click="onClose">取消</button>
          <button class="button" type="button" :disabled="busy" @click="onConfirm">{{ busy ? "保存中…" : "确认" }}</button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { onBeforeUnmount, watch } from "vue";
import { pushModal } from "../modalStack";
const props = defineProps<{
  open: boolean;
  title: string;
  showDelete?: boolean;
  hideFooter?: boolean;
  /** 确认的操作进行中：按钮不可点并显示“保存中…”（v3.2.19）。 */
  busy?: boolean;
  /** 显示在按钮左侧的错误（v3.2.19）。 */
  error?: string;
  /** `wide`：宽内容（管理列表），宽度随窗口伸缩，小窗口下贴边显示。 */
  size?: "default" | "wide";
}>();

const emit = defineEmits(["close", "confirm", "delete"]);

const onClose = () => emit("close");
const onConfirm = () => emit("confirm");
const onDelete = () => emit("delete");

// 打开时登记到弹窗栈，Esc（App.vue 的快捷键）关闭最上层的弹窗。
let release: (() => void) | null = null;
watch(
  () => props.open,
  open => {
    release?.();
    release = open ? pushModal(onClose) : null;
  },
  { immediate: true }
);
onBeforeUnmount(() => release?.());
</script>
