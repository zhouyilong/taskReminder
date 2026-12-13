<template>
  <Modal :open="ui.reminder.open" title="设置每日阅读提醒" hide-footer @close="close">
    <form class="rd-form" @submit.prevent="save">
      <p class="rd-faint">
        在你自己的循环提醒里新建一条，到时间弹出提醒；计划结束（{{ plan ? shortDate(plan.endDate) : "" }}）后自动停止。之后可以在“循环提醒”页修改或删除。
      </p>
      <div class="rd-form-row">
        <label class="wba-field">
          <span class="wba-label">提醒时间</span>
          <input v-model="time" class="input" type="time" />
        </label>
        <label class="wba-check rd-align-end"><input v-model="workdayOnly" type="checkbox" /> 仅法定工作日</label>
      </div>
      <label class="wba-field">
        <span class="wba-label">提醒内容</span>
        <input v-model="text" class="input" maxlength="80" />
      </label>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="rd-form-actions">
        <span class="rd-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving">创建提醒</button>
      </div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { reading } from "../../../sdk";
import { shortDate } from "../logic";
import { current, errorText, readerLabel, today } from "../store";
import { toast, ui } from "../view";

const time = ref("20:00");
const workdayOnly = ref(false);
const text = ref("");
const error = ref("");
const saving = ref(false);
const plan = computed(() => ui.reminder.plan);

watch(
  () => ui.reminder.open,
  open => {
    if (!open || !plan.value) return;
    const who = current.value ? readerLabel(current.value) : "";
    const minutes = plan.value.dailyMinutes ? `读书 ${plan.value.dailyMinutes} 分钟` : "读书";
    text.value = `${who === "我" ? "" : who}${minutes}（${plan.value.title}）`;
    error.value = "";
  }
);

const close = () => (ui.reminder.open = false);

const save = async () => {
  if (!plan.value || !text.value.trim() || !/^\d{2}:\d{2}$/.test(time.value)) {
    error.value = "请填写提醒时间与内容";
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    await reading.createDailyReminder({
      description: text.value.trim(),
      time: time.value,
      workdayOnly: workdayOnly.value,
      endsOn: plan.value.endDate >= today() ? plan.value.endDate : null
    });
    toast(`已创建每日 ${time.value} 的阅读提醒`);
    close();
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
