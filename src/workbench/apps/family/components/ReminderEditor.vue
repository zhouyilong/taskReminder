<template>
  <div class="fam-reminders">
    <span v-for="value in model" :key="value" class="chip is-task fam-reminder">
      {{ reminderLabel(value, allDay) }}
      <button v-if="!disabled" type="button" :aria-label="`移除提醒：${reminderLabel(value, allDay)}`" @click="model = model.filter(item => item !== value)">
        <Ico :d="ICONS.close" :size="11" />
      </button>
    </span>
    <span v-if="!model.length" class="fam-faint">不提醒</span>
    <template v-if="!disabled && model.length < MAX_REMINDERS">
      <select v-if="!custom" class="input fam-select" aria-label="添加提醒" :value="''" @change="pick">
        <option value="" disabled>添加提醒</option>
        <option v-for="value in presets" :key="value" :value="value">{{ reminderLabel(value, allDay) }}</option>
        <option value="custom">自定义…</option>
      </select>
      <span v-else class="fam-reminder-custom">
        提前
        <input v-model.number="amount" class="input fam-num" type="number" :min="allDay ? 0 : 1" :max="limit" aria-label="提前多少" />
        <template v-if="allDay">
          天
          <DateTimeInput v-model="time" type="time" label="提醒时间" class="fam-time" />
        </template>
        <select v-else v-model.number="unit" class="input fam-select" aria-label="单位">
          <option :value="1">分钟</option>
          <option :value="60">小时</option>
          <option :value="1440">天</option>
        </select>
        <button type="button" class="button secondary fam-sm" :disabled="!valid" @click="addCustom">添加</button>
        <button type="button" class="button ghost fam-sm" @click="custom = false">取消</button>
      </span>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import DateTimeInput from "../../../../components/DateTimeInput.vue";
import { ICONS } from "../icons";
import { allDayReminder, MAX_REMIND_MINUTES, MAX_REMINDERS, normalizeReminders, reminderLabel, reminderPresets } from "../logic";
import Ico from "./Ico.vue";

const props = defineProps<{ allDay: boolean; disabled?: boolean }>();
const model = defineModel<number[]>({ required: true });

const custom = ref(false);
const amount = ref<number>(1);
const unit = ref(60);
const time = ref("09:00");
watch(() => props.allDay, () => (custom.value = false));

const presets = computed(() => reminderPresets(props.allDay).filter(value => !model.value.includes(value)));
const limit = computed(() => Math.floor(MAX_REMIND_MINUTES / (props.allDay ? 1440 : unit.value)));
const valid = computed(() => Number.isInteger(amount.value) && amount.value >= (props.allDay ? 0 : 1) && amount.value <= limit.value);

const add = (value: number) => (model.value = normalizeReminders([...model.value, value]));
const pick = (event: Event) => {
  const select = event.target as HTMLSelectElement;
  if (select.value === "custom") custom.value = true;
  else if (select.value) add(Number(select.value));
  select.value = "";
};
const addCustom = () => {
  add(props.allDay ? allDayReminder(amount.value, time.value) : amount.value * unit.value);
  custom.value = false;
};
</script>
