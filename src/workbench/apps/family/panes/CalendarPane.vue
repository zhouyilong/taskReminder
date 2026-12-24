<template>
  <div class="fam-pane">
    <header class="fam-head">
      <h1 class="fam-title">{{ heading }}</h1>
      <span class="fam-spacer"></span>
      <div class="segmented" role="tablist" aria-label="日历视图">
        <button v-for="option in MODES" :key="option.value" type="button" class="segmented-item" role="tab" :class="{ active: mode === option.value }" :aria-selected="mode === option.value" @click="setMode(option.value)">
          {{ option.label }}
        </button>
      </div>
      <button type="button" class="button secondary fam-icon-btn" :title="mode === 'week' ? '上一周' : '上个月'" :aria-label="mode === 'week' ? '上一周' : '上个月'" @click="shift(-1)"><Ico :d="ICONS.left" /></button>
      <button type="button" class="button secondary" @click="goToday">今天</button>
      <button type="button" class="button secondary fam-icon-btn" :title="mode === 'week' ? '下一周' : '下个月'" :aria-label="mode === 'week' ? '下一周' : '下个月'" @click="shift(1)"><Ico :d="ICONS.right" /></button>
      <button v-if="lunarSupported && mode === 'month'" type="button" class="button secondary" :aria-pressed="showLunar" @click="toggleLunar">{{ showLunar ? "隐藏农历" : "显示农历" }}</button>
      <button type="button" class="button" :disabled="readonly" @click="openNew('event', selectedDay)"><Ico :d="ICONS.plus" :size="14" />新建</button>
    </header>

    <div class="fam-calendar" :class="{ 'is-dragging': drag.active }">
      <!-- 月视图 -->
      <div v-if="mode === 'month'" class="table-card calendar-card fam-calendar-main">
        <div class="calendar-weekdays"><span v-for="name in WEEKDAY_NAMES" :key="name">{{ name }}</span></div>
        <div ref="gridEl" class="calendar-grid">
          <div
            v-for="day in days"
            :key="day.key"
            class="calendar-cell"
            :class="{
              'is-outside': !day.inMonth,
              'is-weekend': day.isWeekend,
              'is-today': day.key === today,
              'is-selected': day.key === selectedDay,
              'is-drop-target': drag.active && drag.over === day.key
            }"
            :data-drop-day="day.key"
            role="button"
            tabindex="0"
            :aria-label="`${dayTitle(day.key)}，${itemsOf(day.key).length} 项`"
            @click="select(day.key)"
            @dblclick="!readonly && openNew('event', day.key)"
            @keydown.enter.self.prevent="select(day.key)"
          >
            <div class="calendar-date-row">
              <span class="calendar-date">{{ day.date.getDate() }}</span>
              <span v-if="lunar.get(day.key)" class="calendar-lunar" :class="{ 'is-festival': lunar.get(day.key)?.festival }">{{ lunar.get(day.key)?.text }}</span>
            </div>
            <div class="calendar-items">
              <DayPill v-for="item in itemsOf(day.key).slice(0, cellLimit(day.key))" :key="item.key" :item="item" @grab="grab($event, item, day.key)" />
              <span v-if="itemsOf(day.key).length > cellLimit(day.key)" class="calendar-more">还有 {{ itemsOf(day.key).length - cellLimit(day.key) }} 项</span>
            </div>
          </div>
        </div>
      </div>

      <!-- 周视图 -->
      <div v-else class="table-card calendar-card fam-calendar-main">
        <div ref="weekEl" class="calendar-week-body">
          <div class="fam-week-top">
            <div class="calendar-week-header">
              <span></span>
              <button v-for="day in days" :key="day.key" type="button" class="calendar-week-day" :class="{ 'is-weekend': day.isWeekend, 'is-today': day.key === today, 'is-selected': day.key === selectedDay }" @click="select(day.key)">
                <span>周{{ WEEKDAY_NAMES[weekdayOf(day.key) - 1] }}</span><span class="calendar-week-day-date">{{ day.date.getDate() }}</span>
              </button>
            </div>
            <div class="calendar-week-row fam-week-allday">
              <span class="calendar-week-hour">全天</span>
              <div
                v-for="day in days"
                :key="day.key"
                class="calendar-week-slot"
                :class="{ 'is-drop-target': drag.active && drag.over === `${day.key}|all` }"
                :data-drop-day="`${day.key}|all`"
                @click="select(day.key)"
              >
                <DayPill v-for="item in itemsOf(day.key).filter(entry => entry.allDay)" :key="item.key" :item="item" @grab="grab($event, item, day.key)" />
              </div>
            </div>
          </div>
          <div v-for="hour in 24" :key="hour" class="calendar-week-row fam-week-row">
            <span class="calendar-week-hour">{{ clock(hour - 1) }}</span>
            <div
              v-for="day in days"
              :key="day.key"
              class="calendar-week-slot"
              :class="{ 'is-now': day.key === today && nowTime.slice(0, 2) === clock(hour - 1).slice(0, 2), 'is-drop-target': drag.active && drag.over === `${day.key}|${hour - 1}` }"
              :data-drop-day="`${day.key}|${hour - 1}`"
              @click="select(day.key)"
              @dblclick="newAt(day.key, hour - 1)"
            >
              <DayPill v-for="item in slot(day.key, hour - 1)" :key="item.key" :item="item" @grab="grab($event, item, day.key)" />
            </div>
          </div>
        </div>
      </div>

      <!-- 选中的那天 -->
      <aside class="table-card fam-day" :aria-label="dayTitle(selectedDay)">
        <header class="calendar-day-header">
          <span class="calendar-day-title">{{ dayTitle(selectedDay) }}</span>
          <span v-if="selectedLunar" class="fam-faint">{{ selectedLunar.text }}</span>
        </header>
        <QuickAdd class="fam-day-add" :date="selectedDay" />
        <div class="fam-day-list">
          <p v-if="!itemsOf(selectedDay).length" class="table-empty">{{ ui.person ? "这天没有此人的安排" : "这天没有安排" }}</p>
          <EntryRow
            v-for="item in itemsOf(selectedDay)"
            :key="item.key"
            :entry="item.entry"
            :occurrence="item.row.occurrence"
            :start-date="item.row.startDate"
            :end-date="item.row.endDate"
            :time="timeText(item)"
            :done-at="item.row.doneAt"
            :done-by="item.row.doneBy"
            :missed="item.row.missed"
          />
        </div>
      </aside>
    </div>

    <div v-if="drag.active" class="fam-drag" :style="{ left: `${drag.x + 12}px`, top: `${drag.y + 10}px` }">{{ drag.label }}</div>
  </div>
</template>

<script setup lang="ts">
// 日历页（v3.2.27）：月 / 周视图，右侧为选中那天的内容与快速添加；可拖到另一天或另一个时段改期。
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from "vue";
import { buildMonthGrid, buildWeekDays, formatWeekRange } from "../../../../calendar";
import { lunarDayLabel } from "../../../../lunar";
import { appStorage, lunarPreference } from "../../../sdk";
import DayPill from "../components/DayPill.vue";
import EntryRow from "../components/EntryRow.vue";
import Ico from "../components/Ico.vue";
import QuickAdd from "../components/QuickAdd.vue";
import { beginDrag, drag } from "../drag";
import { ICONS } from "../icons";
import { addDays, bucketByDay, clockRange, dayTitle, daysBetween, emptyDraft, toDate, WEEKDAY_NAMES, weekdayOf, whenText, ymd, type DayItem } from "../logic";
import { board, entryOf, errorText, nowTime, occurrences, readonly, today, version } from "../store";
import type { FamilyOccurrenceRow } from "../types";
import { matchesPerson, moveTarget, openNew, selectedDay, toast, ui } from "../view";

const storage = appStorage("family");
const MODES = [
  { value: "month", label: "月" },
  { value: "week", label: "周" }
] as const;
const mode = ref<"month" | "week">(storage.get("calendarMode", "month"));
const setMode = (value: "month" | "week") => {
  mode.value = value;
  storage.set("calendarMode", value);
  if (value === "week") void scrollWeek();
};

/** 显示哪个月 / 周：跟着选中的那天，翻页时单独移动。 */
const anchor = ref(selectedDay.value);
const days = computed(() => {
  const date = toDate(anchor.value);
  return mode.value === "week" ? buildWeekDays(date) : buildMonthGrid(date.getFullYear(), date.getMonth());
});
const heading = computed(() => {
  const date = toDate(anchor.value);
  return mode.value === "week" ? formatWeekRange(days.value) : `${date.getFullYear()} 年 ${date.getMonth() + 1} 月`;
});
const shift = (step: number) => {
  const date = toDate(anchor.value);
  anchor.value = mode.value === "week" ? addDays(anchor.value, step * 7) : ymd(new Date(date.getFullYear(), date.getMonth() + step, 1));
};
const goToday = () => {
  ui.selected = "";
  anchor.value = today.value;
};
const select = (key: string) => {
  if (!drag.suppressClick) ui.selected = key;
};
// 从别处跳到某一天、或过了零点时跟着翻页。
watch(selectedDay, key => {
  if (!days.value.some(day => day.key === key && day.inMonth)) anchor.value = key;
});

// ---------- 农历：与主日历共用本机开关 ----------

const lunarSupported = lunarDayLabel(new Date()) !== null;
const showLunar = ref(lunarSupported && lunarPreference.get());
const toggleLunar = () => {
  showLunar.value = !showLunar.value;
  lunarPreference.set(showLunar.value);
};
const lunar = computed(() => new Map(showLunar.value && mode.value === "month" ? days.value.map(day => [day.key, lunarDayLabel(day.date)] as const) : []));
const selectedLunar = computed(() => (showLunar.value ? lunarDayLabel(toDate(selectedDay.value)) : null));

// ---------- 内容 ----------

const rows = shallowRef<FamilyOccurrenceRow[]>([]);
const range = computed(() => ({ from: days.value[0].key, to: days.value[days.value.length - 1].key }));
let request = 0;
watch(
  [() => range.value.from, () => range.value.to, selectedDay, version, () => board.value?.spaceId],
  async () => {
    const current = ++request;
    // 选中的那天可能已经翻出当前页，也要能看到它的内容。
    const outside = selectedDay.value < range.value.from || selectedDay.value > range.value.to;
    try {
      const result = await occurrences(range.value.from, range.value.to);
      const extra = outside ? await occurrences(selectedDay.value, selectedDay.value) : [];
      if (current !== request) return;
      const seen = new Set(result.map(row => `${row.entryId}|${row.occurrence}`));
      rows.value = [...result, ...extra.filter(row => !seen.has(`${row.entryId}|${row.occurrence}`))];
    } catch (error) {
      if (current === request) toast(errorText(error), "error");
    }
  },
  { immediate: true }
);
const buckets = computed(() => {
  const from = selectedDay.value < range.value.from ? selectedDay.value : range.value.from;
  const to = selectedDay.value > range.value.to ? selectedDay.value : range.value.to;
  return bucketByDay(
    rows.value.filter(row => {
      const entry = entryOf(row.entryId);
      return entry && matchesPerson(entry);
    }),
    entryOf,
    from,
    to
  );
});
const NONE: DayItem[] = [];
const itemsOf = (key: string) => buckets.value.get(key) ?? NONE;
const clock = (hour: number) => `${String(hour).padStart(2, "0")}:00`;
const slot = (key: string, hour: number) => itemsOf(key).filter(item => !item.allDay && Number(item.time.slice(0, 2)) === hour);
const timeText = (item: DayItem) =>
  item.row.endDate === item.row.startDate
    ? clockRange(item.entry) || (item.entry.kind === "event" ? "全天" : "当天内")
    : whenText(item.entry, item.row.startDate, item.row.endDate, today.value);

// 月视图每格能放几条：跟着格子高度走，放不下时留一行写“还有几项”。
const gridEl = ref<HTMLElement | null>(null);
const capacity = ref(3);
const cellLimit = (key: string) => (itemsOf(key).length > capacity.value ? Math.max(1, capacity.value - 1) : capacity.value);
const measure = () => {
  const cell = gridEl.value?.firstElementChild as HTMLElement | null;
  if (cell) capacity.value = Math.max(1, Math.floor((cell.clientHeight - 36) / 20));
};
let observer: ResizeObserver | null = null;
watch(gridEl, element => {
  observer?.disconnect();
  if (element) observer?.observe(element);
});

const weekEl = ref<HTMLElement | null>(null);
/** 周视图打开时滚到早上 8 点附近。 */
const scrollWeek = async () => {
  await nextTick();
  const row = weekEl.value?.querySelectorAll<HTMLElement>(".fam-week-row")[8];
  const top = weekEl.value?.querySelector<HTMLElement>(".fam-week-top");
  if (weekEl.value && row && top) weekEl.value.scrollTop += row.getBoundingClientRect().top - top.getBoundingClientRect().bottom;
};

onMounted(() => {
  observer = new ResizeObserver(measure);
  if (gridEl.value) observer.observe(gridEl.value);
  if (mode.value === "week") void scrollWeek();
});
onBeforeUnmount(() => observer?.disconnect());

// ---------- 新建与拖动 ----------

const newAt = (key: string, hour: number) => {
  if (readonly.value) return;
  const end = hour < 23 ? clock(hour + 1) : "23:59";
  openNew("event", key, { ...emptyDraft("event", key), allDay: false, startTime: clock(hour), endTime: end, reminders: [30] });
};

const grab = (event: PointerEvent, item: DayItem, day: string) => {
  if (readonly.value) return;
  beginDrag(event, item.entry.title, target => {
    const [key, slotName] = target.split("|");
    const hour = slotName === undefined ? undefined : slotName === "all" ? null : Number(slotName);
    const { entry, row } = item;
    void moveTarget({ entry, occurrence: row.occurrence, startDate: row.startDate, endDate: row.endDate }, daysBetween(day, key), hour);
  });
};
</script>
