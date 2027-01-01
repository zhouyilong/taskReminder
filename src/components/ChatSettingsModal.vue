<template>
  <Modal :open="open" title="聊天设置" hide-footer @close="emit('close')">
    <div class="chat-settings">
      <section class="chat-settings-section">
        <div class="chat-settings-head">新消息</div>
        <label class="chat-settings-row">
          <input type="checkbox" :checked="preferences.notificationEnabled" @change="toggle('notificationEnabled')" />
          <span class="chat-settings-text">
            新消息弹出提醒
            <span class="field-hint">不在应用里时，在屏幕右下角弹出提醒框；是否同时发系统通知跟随“设置 → 提醒”</span>
          </span>
        </label>
        <label class="chat-settings-row is-child" :class="{ 'is-disabled': !preferences.notificationEnabled }">
          <input
            type="checkbox"
            :checked="preferences.showContent"
            :disabled="!preferences.notificationEnabled"
            @change="toggle('showContent')"
          />
          <span class="chat-settings-text">
            在提醒框中显示消息内容
            <span class="field-hint">关闭时只显示谁发来了几条新消息，不显示文字和图片；系统通知同样处理</span>
          </span>
        </label>
        <label class="chat-settings-row">
          <input type="checkbox" :checked="preferences.openInMain" @change="toggle('openInMain')" />
          <span class="chat-settings-text">
            从提醒打开聊天时使用主窗口
            <span class="field-hint">不勾选时，点提醒框里的消息或闪动的{{ trayLabel }}图标会打开独立聊天窗口</span>
          </span>
        </label>
        <label class="chat-settings-row">
          <input type="checkbox" :checked="preferences.soundEnabled" @change="toggle('soundEnabled')" />
          <span class="chat-settings-text">
            新消息提示音
            <span class="field-hint">语音通话的来电铃声也跟随这一项</span>
          </span>
        </label>
      </section>
      <section class="chat-settings-section">
        <div class="chat-settings-head">聊天窗口</div>
        <label class="chat-settings-row">
          <input type="checkbox" :checked="effectsEnabled" @change="setEffectsEnabled(!effectsEnabled)" />
          <span class="chat-settings-text">
            聊天特效
            <span class="field-hint">消息里提到“下雪”等词时播放动画</span>
          </span>
        </label>
      </section>
    </div>
    <div class="chat-settings-foot">
      <span class="field-hint" :class="{ 'is-error': error }" :role="error ? 'alert' : undefined">{{ error || "只影响本机，改动立即生效" }}</span>
      <button type="button" class="button" @click="emit('close')">完成</button>
    </div>
  </Modal>
</template>

<script setup lang="ts">
// 聊天设置（v3.2.19）：原来在聊天页标题栏的开关都集中到这里，主窗口与独立聊天窗口共用。
import { ref, watch } from "vue";
import Modal from "./Modal.vue";
import { useChat } from "../composables/useChat";
import { errorMessage } from "../format";
import type { ChatPreferences } from "../types";
import { trayLabel } from "../platform";

const props = defineProps<{ open: boolean }>();
const emit = defineEmits<{ close: [] }>();

const { preferences, savePreferences, effectsEnabled, setEffectsEnabled } = useChat();

const error = ref("");
watch(
  () => props.open,
  () => (error.value = "")
);

const toggle = async (key: keyof ChatPreferences) => {
  error.value = "";
  try {
    await savePreferences({ ...preferences.value, [key]: !preferences.value[key] });
  } catch (reason) {
    error.value = `保存失败：${errorMessage(reason)}`;
  }
};
</script>

<style scoped>
.chat-settings {
  display: flex;
  flex-direction: column;
  gap: 18px;
}

.chat-settings-section {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.chat-settings-head {
  color: var(--text-title);
  font-size: var(--font-meta);
  font-weight: var(--weight-semibold);
}

.chat-settings-row {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  color: var(--text-base);
  font-size: var(--font-body);
  cursor: pointer;
}

.chat-settings-row input {
  flex-shrink: 0;
  width: 14px;
  height: 14px;
  margin: 2px 0 0;
}

.chat-settings-row.is-child {
  padding-left: 24px;
}

.chat-settings-row.is-disabled {
  opacity: 0.55;
  cursor: not-allowed;
}

.chat-settings-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.chat-settings-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-top: 18px;
}
</style>
