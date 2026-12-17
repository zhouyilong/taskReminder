<template>
  <Transition name="modal">
    <div v-if="open" class="modal-mask" @click.self="onClose">
      <div class="modal" :class="{ 'modal-wide': size === 'wide', 'modal-form': size === 'form' }">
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
        <!-- 固定在按钮上方、不随内容滚动的一行（如循环提醒的“接下来”预览）。 -->
        <slot name="footer" />
        <div v-if="!hideFooter" class="modal-actions">
          <span v-if="error" class="field-hint is-error modal-error" role="alert">{{ error }}</span>
          <button class="button secondary" type="button" @click="onClose">取消</button>
          <button class="button" type="button" :disabled="busy" @click="onConfirm">{{ busy ? "保存中…" : confirmText }}</button>
        </div>
      </div>
    </div>
  </Transition>
</template>

<script setup lang="ts">
import { onBeforeUnmount, watch } from "vue";
import { pushModal } from "../modalStack";
const props = withDefaults(defineProps<{
  open: boolean;
  title: string;
  showDelete?: boolean;
  hideFooter?: boolean;
  /** 确认的操作进行中：按钮不可点并显示“保存中…”（v3.2.19）。 */
  busy?: boolean;
  /** 显示在按钮左侧的错误（v3.2.19）。 */
  error?: string;
  /** 确认按钮的文字。 */
  confirmText?: string;
  /** `wide`：宽内容（管理列表），宽度随窗口伸缩，小窗口下贴边显示；`form`：左标签右控件的表单，略宽。 */
  size?: "default" | "wide" | "form";
}>(), { confirmText: "确认" });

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
