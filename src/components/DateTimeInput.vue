<template>
  <span ref="anchor" class="date-time-input">
    <slot :toggle="toggle" :open="open">
      <input
        v-bind="$attrs"
        class="input date-time-edit"
        :type="type"
        :aria-label="label"
        :value="modelValue"
        :disabled="disabled"
        @input="update(($event.target as HTMLInputElement).value)"
      />
      <button type="button" class="date-time-trigger" :disabled="disabled"
        :aria-label="`选择${label}`" aria-haspopup="dialog" :aria-expanded="open" @click="toggle">
        <svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round">
          <circle cx="12" cy="12" r="8" />
          <path d="M12 7v5l3 2" />
        </svg>
      </button>
    </slot>
  </span>
  <Teleport to="body">
    <div v-if="open" ref="panel" class="date-time-panel" role="dialog" :aria-label="`选择${label}`"
      tabindex="-1" @keydown.esc.stop.prevent="close(true)">
      <label v-if="type === 'datetime-local'" class="date-time-date">
        日期
        <input v-model="date" class="input" type="date" required />
      </label>
      <div class="date-time-options">
        <div v-for="column in columns" :key="column.label" class="date-time-column" role="group" :aria-label="column.label">
          <span aria-hidden="true">{{ column.label }}</span>
          <div class="date-time-values">
            <button v-for="value in column.values" :key="value" type="button" :aria-pressed="value === column.selected"
              :disabled="column.disabled"
              @click="column.select(value)">{{ value }}</button>
          </div>
        </div>
      </div>
    </div>
  </Teleport>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { toLocalDateTimeString } from "../format";

defineOptions({ inheritAttrs: false });
const props = defineProps<{ label: string; type: "datetime-local" | "time"; disabled?: boolean }>();
const modelValue = defineModel<string>({ required: true });
const emit = defineEmits<{ input: [] }>();
const anchor = ref<HTMLElement | null>(null);
const panel = ref<HTMLElement | null>(null);
const open = ref(false);
const date = ref("");
const hour = ref("");
const minute = ref("");
let trigger: HTMLElement | null = null;

const values = (length: number) => Array.from({ length }, (_, index) => String(index).padStart(2, "0"));
const hours = values(24);
const minutes = values(60);
const columns = computed(() => [
  { label: "小时", selected: hour.value, values: hours, select: pickHour },
  { label: "分钟", selected: minute.value, values: minutes, select: pickMinute, disabled: props.type === "datetime-local" && !date.value }
]);

function update(value: string) {
  modelValue.value = value;
  emit("input");
}

function pickHour(value: string) {
  hour.value = value;
}

function pickMinute(value: string) {
  const time = `${hour.value}:${value}`;
  update(props.type === "datetime-local" ? `${date.value}T${time}` : time);
  close(true);
}

function placePanel() {
  if (!anchor.value || !panel.value) return;
  const rect = anchor.value.getBoundingClientRect();
  const gap = 6;
  const { offsetWidth: width, offsetHeight: height } = panel.value;
  const edge = (position: number, limit: number) => Math.max(gap, Math.min(position, limit - gap));
  if (rect.bottom < 0 || rect.top > window.innerHeight) {
    close();
    return;
  }
  const top = rect.bottom + gap + height <= window.innerHeight ? rect.bottom + gap : rect.top - height - gap;
  panel.value.style.left = `${edge(rect.left, window.innerWidth - width)}px`;
  panel.value.style.top = `${edge(top, window.innerHeight - height)}px`;
}

function outsidePointer(event: PointerEvent) {
  if (!(event.target instanceof Node)) return;
  if (!anchor.value?.contains(event.target) && !panel.value?.contains(event.target)) close();
}

async function toggle(event: MouseEvent) {
  if (open.value) {
    close(true);
    return;
  }
  trigger = event.currentTarget as HTMLElement;
  const current = toLocalDateTimeString(new Date());
  const [today, currentTime] = current.split("T");
  const [selectedDate, selectedTime] = modelValue.value.split("T");
  date.value = props.type === "datetime-local" ? selectedDate || today : "";
  const time = props.type === "datetime-local" ? selectedTime : selectedDate;
  [hour.value, minute.value] = (time || currentTime).split(":");
  open.value = true;
  await nextTick();
  if (!panel.value) return;
  placePanel();
  if (!open.value) return;
  for (const selected of panel.value.querySelectorAll<HTMLElement>("button[aria-pressed='true']")) {
    const list = selected.parentElement!;
    list.scrollTop = selected.offsetTop - (list.clientHeight - selected.offsetHeight) / 2;
  }
  panel.value.focus({ preventScroll: true });
  window.addEventListener("pointerdown", outsidePointer, true);
  window.addEventListener("resize", placePanel);
  window.addEventListener("scroll", placePanel, true);
}

function close(restoreFocus = false) {
  open.value = false;
  window.removeEventListener("pointerdown", outsidePointer, true);
  window.removeEventListener("resize", placePanel);
  window.removeEventListener("scroll", placePanel, true);
  if (restoreFocus) trigger?.focus({ preventScroll: true });
  trigger = null;
}

watch(() => props.disabled, disabled => { if (disabled) close(); });
onBeforeUnmount(() => close());
</script>

<style scoped>
.date-time-input {
  display: inline-flex;
  align-items: stretch;
  position: relative;
  max-width: 100%;
}

.date-time-edit {
  min-width: 0;
  padding-right: 32px;
}

.date-time-edit::-webkit-calendar-picker-indicator {
  display: none;
}

.date-time-trigger {
  position: absolute;
  inset: 2px 2px 2px auto;
  display: grid;
  place-items: center;
  width: 28px;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-muted);
  cursor: pointer;
}

.date-time-trigger:disabled {
  opacity: 0.5;
  cursor: default;
}

.date-time-trigger:not(:disabled):hover {
  background: var(--bg-muted);
  color: var(--text-title);
}

.date-time-trigger svg {
  width: 17px;
  height: 17px;
}

.date-time-panel {
  position: fixed;
  z-index: 10000;
  width: min(220px, calc(100vw - 12px));
  max-height: calc(100vh - 12px);
  overflow: auto;
  padding: 8px;
  border: 1px solid var(--border-strong);
  border-radius: var(--radius-sm);
  outline: none;
  background: var(--bg-elevated);
  box-shadow: var(--shadow-float);
  color: var(--text-base);
  font-family: var(--font-sans);
  font-size: var(--font-meta);
}

.date-time-date {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.date-time-date .input {
  flex: 1;
  min-width: 0;
}

.date-time-options {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 6px;
  text-align: center;
}

.date-time-column > span {
  color: var(--text-muted);
}

.date-time-values {
  position: relative;
  display: grid;
  align-content: start;
  max-height: clamp(54px, calc(100vh - 106px), 158px);
  overflow-y: auto;
  margin-top: 3px;
}

.date-time-values button {
  min-height: 28px;
  border: 0;
  border-radius: var(--radius-xs);
  background: transparent;
  color: var(--text-base);
  font: inherit;
  font-variant-numeric: tabular-nums;
  cursor: pointer;
}

.date-time-values button:hover {
  background: var(--bg-muted);
}

.date-time-values button[aria-pressed='true'] {
  background: var(--primary-soft);
  color: var(--primary-text);
}
</style>
