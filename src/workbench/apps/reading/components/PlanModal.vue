<template>
  <Modal :open="ui.plan.open" :title="heading" size="wide" hide-footer @close="close">
    <form class="rd-form" @submit.prevent="save">
      <div v-if="!editing && !ui.plan.next" class="wba-field">
        <span class="wba-label">从模板开始</span>
        <div class="rd-templates">
          <button
            v-for="item in PLAN_TEMPLATES"
            :key="item.key"
            type="button"
            class="rd-template"
            :class="{ 'is-active': template === item.key }"
            @click="applyTemplate(item.key)"
          >
            <strong>{{ item.label }}</strong>
            <span class="rd-faint">{{ item.hint }}</span>
          </button>
        </div>
      </div>

      <div class="rd-form-row">
        <div class="wba-field">
          <span class="wba-label">周期</span>
          <div class="segmented" role="radiogroup" aria-label="计划周期">
            <button
              v-for="(label, key) in PERIOD_LABELS"
              :key="key"
              type="button"
              role="radio"
              class="segmented-item"
              :class="{ active: period === key }"
              :aria-checked="period === key"
              @click="setPeriod(key)"
            >
              {{ label }}
            </button>
          </div>
        </div>
        <label class="wba-field">
          <span class="wba-label">开始</span>
          <input v-model="startDate" class="input" type="date" @change="onStartChange" />
        </label>
        <label class="wba-field">
          <span class="wba-label">结束</span>
          <input v-model="endDate" class="input" type="date" :disabled="period !== 'custom'" />
        </label>
      </div>

      <label class="wba-field">
        <span class="wba-label">计划名称 *</span>
        <input v-model="title" class="input" maxlength="40" @input="titleTouched = true" />
      </label>

      <div class="rd-form-row">
        <label class="wba-field">
          <span class="wba-label">每天读多久（分钟）</span>
          <input v-model.number="dailyMinutes" class="input" type="number" min="1" max="600" placeholder="不设定" />
        </label>
        <label class="wba-field">
          <span class="wba-label">每周至少读几天</span>
          <select v-model="weeklyDays" class="input">
            <option :value="null">不设定</option>
            <option v-for="n in 7" :key="n" :value="n">{{ n }} 天</option>
          </select>
        </label>
      </div>

      <div class="wba-field">
        <span class="wba-label">书目（{{ picked.length }} 本）</span>
        <ul v-if="picked.length" class="rd-pick-list">
          <li v-for="(item, index) in picked" :key="item.bookId">
            <span class="rd-pick-index">{{ index + 1 }}</span>
            <span class="rd-pick-title">{{ bookTitle(item.bookId) }}</span>
            <input v-model="item.due" class="input rd-pick-due" type="date" :min="startDate" :max="endDate" title="目标完成日期（可不填）" />
            <button type="button" class="button ghost rd-icon-btn" aria-label="上移" :disabled="index === 0" @click="move(index, -1)">↑</button>
            <button type="button" class="button ghost rd-icon-btn" aria-label="移除" @click="picked.splice(index, 1)">✕</button>
          </li>
        </ul>
        <div class="rd-pick-add">
          <select v-model="adding" class="input" aria-label="从书架选择" @change="addPicked">
            <option value="">从书架添加…</option>
            <option v-for="book in available" :key="book.id" :value="book.id">
              {{ book.title }}（{{ STATUS_LABELS[book.status] }}）
            </option>
          </select>
          <input v-model="quickTitle" class="input" maxlength="60" placeholder="或输入新书名，回车加入书架和计划" @keydown.enter.prevent="addNewBook" />
          <button type="button" class="button secondary" :disabled="!quickTitle.trim()" @click="addNewBook">添加</button>
        </div>
      </div>

      <label class="wba-field">
        <span class="wba-label">备注</span>
        <textarea v-model="note" class="input rd-textarea" maxlength="500" rows="2" placeholder="如：读完一本可以去书店挑一本新书（可不填）"></textarea>
      </label>

      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="rd-form-actions">
        <button v-if="editing" type="button" class="button ghost is-danger" @click="remove">删除计划</button>
        <span class="rd-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving">{{ editing ? "保存" : "创建计划" }}</button>
      </div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import {
  addDays,
  defaultPlanTitle,
  defaultRange,
  diffDays,
  newId,
  nextRange,
  PERIOD_LABELS,
  PLAN_TEMPLATES,
  STATUS_LABELS
} from "../logic";
import { current, readerLabel, today, write } from "../store";
import type { PlanPeriod, ReadingPlanBook } from "../types";
import { askConfirm, derived, run, ui } from "../view";

const template = ref("daily");
const period = ref<PlanPeriod>("month");
const startDate = ref("");
const endDate = ref("");
const title = ref("");
const titleTouched = ref(false);
const dailyMinutes = ref<number | "">("");
const weeklyDays = ref<number | null>(null);
const picked = ref<Array<{ bookId: string; due: string }>>([]);
const note = ref("");
const adding = ref("");
const quickTitle = ref("");
const error = ref("");
const saving = ref(false);
/** 本次新建、还没保存计划的书（取消时保留在书架上，不回滚）。 */
const pendingBooks = ref<Array<{ id: string; title: string }>>([]);

const editing = computed(() => (ui.plan.next ? null : ui.plan.plan));
const heading = computed(() => {
  const name = current.value ? readerLabel(current.value) : "";
  if (editing.value) return "编辑计划";
  return ui.plan.next ? `开始下一期 · ${name}` : `新建读书计划 · ${name}`;
});
const available = computed(() =>
  derived.books.value.filter(book => book.status !== "abandoned" && !picked.value.some(item => item.bookId === book.id))
);
const bookTitle = (id: string) =>
  derived.bookById.value.get(id)?.title ?? pendingBooks.value.find(item => item.id === id)?.title ?? "（已删除）";

const autoTitle = () => {
  if (!titleTouched.value) title.value = defaultPlanTitle(period.value, startDate.value, endDate.value);
};

const setPeriod = (value: PlanPeriod) => {
  period.value = value;
  if (value === "custom") {
    if (!endDate.value || endDate.value < startDate.value) endDate.value = addDays(startDate.value, 29);
  } else {
    const range = defaultRange(value, startDate.value || today());
    startDate.value = range.start;
    endDate.value = range.end;
  }
  autoTitle();
};

const onStartChange = () => {
  if (!startDate.value) return;
  if (period.value === "custom") {
    if (endDate.value < startDate.value) endDate.value = addDays(startDate.value, 29);
  } else {
    const range = defaultRange(period.value, startDate.value);
    startDate.value = range.start;
    endDate.value = range.end;
  }
  autoTitle();
};

const applyTemplate = (key: string) => {
  const item = PLAN_TEMPLATES.find(t => t.key === key);
  if (!item) return;
  template.value = key;
  titleTouched.value = false;
  dailyMinutes.value = item.dailyMinutes ?? "";
  weeklyDays.value = item.weeklyDays;
  period.value = item.period;
  if (item.period === "custom") {
    startDate.value = today();
    endDate.value = addDays(today(), (item.days ?? 30) - 1);
  } else {
    const range = defaultRange(item.period, today());
    startDate.value = range.start;
    endDate.value = range.end;
  }
  autoTitle();
  if (item.title) {
    title.value = item.title;
  }
};

watch(
  () => ui.plan.open,
  open => {
    if (!open) return;
    error.value = "";
    adding.value = "";
    quickTitle.value = "";
    pendingBooks.value = [];
    const source = ui.plan.plan;
    if (source && !ui.plan.next) {
      period.value = source.period;
      startDate.value = source.startDate;
      endDate.value = source.endDate;
      title.value = source.title;
      titleTouched.value = true;
      dailyMinutes.value = source.dailyMinutes ?? "";
      weeklyDays.value = source.weeklyDays;
      picked.value = source.books.map(item => ({ bookId: item.bookId, due: item.due ?? "" }));
      note.value = source.note;
    } else if (source) {
      // 下一期：周期顺延，带上没读完的书，目标日期按同样的偏移顺延。
      const range = nextRange(source);
      const shift = diffDays(source.startDate, range.start);
      period.value = source.period;
      startDate.value = range.start;
      endDate.value = range.end;
      titleTouched.value = false;
      autoTitle();
      if (source.period === "custom") {
        title.value = source.title;
        titleTouched.value = true;
      }
      dailyMinutes.value = source.dailyMinutes ?? "";
      weeklyDays.value = source.weeklyDays;
      picked.value = source.books
        .filter(item => {
          const book = derived.bookById.value.get(item.bookId);
          return book && book.status !== "finished" && book.status !== "abandoned";
        })
        .map(item => ({ bookId: item.bookId, due: item.due ? addDays(item.due, shift) : "" }));
      note.value = source.note;
    } else {
      picked.value = [];
      note.value = "";
      applyTemplate("daily");
    }
  }
);

const move = (index: number, delta: number) => {
  const [item] = picked.value.splice(index, 1);
  picked.value.splice(index + delta, 0, item);
};

const addPicked = () => {
  if (adding.value) picked.value.push({ bookId: adding.value, due: "" });
  adding.value = "";
};

const addNewBook = async () => {
  const name = quickTitle.value.trim();
  if (!name) return;
  const id = newId();
  const ok = await run(() => write("POST", "books", { id, title: name, status: "want", category: "children" }));
  if (ok) {
    pendingBooks.value.push({ id, title: name });
    picked.value.push({ bookId: id, due: "" });
    quickTitle.value = "";
  }
};

const close = () => (ui.plan.open = false);

const save = async () => {
  const name = title.value.trim();
  if (!name) {
    error.value = "请填写计划名称";
    return;
  }
  if (!startDate.value || !endDate.value || endDate.value < startDate.value) {
    error.value = "请检查开始与结束日期";
    return;
  }
  const daily = dailyMinutes.value === "" ? null : Number(dailyMinutes.value);
  if (daily !== null && (!Number.isInteger(daily) || daily < 1 || daily > 600)) {
    error.value = "每天的时长须在 1–600 分钟之间";
    return;
  }
  const books: ReadingPlanBook[] = picked.value.map(item => ({ bookId: item.bookId, due: item.due || null }));
  const body = {
    title: name,
    period: period.value,
    startDate: startDate.value,
    endDate: endDate.value,
    dailyMinutes: daily,
    weeklyDays: weeklyDays.value,
    books,
    note: note.value
  };
  saving.value = true;
  error.value = "";
  const plan = editing.value;
  const ok = await run(
    () => (plan ? write("PATCH", `plans/${plan.id}`, body) : write("POST", "plans", { id: newId(), ...body })),
    plan ? "已保存计划" : `已创建「${name}」`
  );
  saving.value = false;
  if (ok) close();
};

const remove = async () => {
  const plan = editing.value;
  if (!plan || !(await askConfirm("删除计划", `删除计划「${plan.title}」？阅读记录不受影响。`))) return;
  if (await run(() => write("DELETE", `plans/${plan.id}`), "已删除计划")) close();
};
</script>
