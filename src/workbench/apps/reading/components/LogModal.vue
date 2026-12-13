<template>
  <Modal :open="ui.log.open" :title="editing ? '修改阅读记录' : `记录阅读 · ${readerName}`" hide-footer @close="close">
    <form class="rd-form" @submit.prevent="save">
      <label class="wba-field">
        <span class="wba-label">读的书</span>
        <select v-model="bookId" class="input">
          <option value="">自由阅读（不选书）</option>
          <option v-for="book in choices" :key="book.id" :value="book.id">
            {{ book.title }}{{ book.status === "finished" ? "（读完）" : "" }}
          </option>
        </select>
      </label>
      <div class="wba-field">
        <span class="wba-label">阅读时长（分钟）</span>
        <div class="rd-quick">
          <button
            v-for="value in QUICK_MINUTES"
            :key="value"
            type="button"
            class="rd-chip"
            :class="{ 'is-active': minutes === value }"
            @click="minutes = value"
          >
            {{ value }}
          </button>
          <input v-model.number="minutes" class="input rd-num" type="number" min="1" max="600" aria-label="阅读分钟数" />
        </div>
      </div>
      <div class="rd-form-row">
        <label class="wba-field">
          <span class="wba-label">日期</span>
          <input v-model="readOn" class="input" type="date" :min="editing ? undefined : minDate" :max="todayDate" />
        </label>
        <label class="wba-field">
          <span class="wba-label">读到第几页{{ book?.totalPages ? `（共 ${book.totalPages} 页）` : "" }}</span>
          <input v-model.number="pageTo" class="input" type="number" min="1" :max="book?.totalPages ?? undefined" placeholder="可不填" />
        </label>
      </div>
      <label class="wba-field">
        <span class="wba-label">感想</span>
        <textarea v-model="note" class="input rd-textarea" maxlength="500" rows="2" placeholder="一句话：最喜欢的情节、学到的词…（可不填）"></textarea>
      </label>
      <div class="rd-checks">
        <label class="wba-check"><input v-model="together" type="checkbox" /> 亲子共读</label>
        <label v-if="!editing && book && book.status !== 'finished'" class="wba-check">
          <input v-model="finishBook" type="checkbox" /> 读完了这本书
        </label>
      </div>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="rd-form-actions">
        <button v-if="editing && canDelete" type="button" class="button ghost is-danger" @click="remove">删除</button>
        <span class="rd-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving">{{ editing ? "保存" : "完成打卡" }}</button>
      </div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { addDays, newId, QUICK_MINUTES, statusOrder } from "../logic";
import { current, isOwner, myId, readerLabel, today, write } from "../store";
import { askConfirm, derived, run, toast, ui } from "../view";

const todayDate = today();
const minDate = addDays(todayDate, -30);
const bookId = ref("");
const minutes = ref(20);
const readOn = ref(todayDate);
const pageTo = ref<number | "">("");
const note = ref("");
const together = ref(false);
const finishBook = ref(false);
const error = ref("");
const saving = ref(false);

const editing = computed(() => ui.log.log);
const readerName = computed(() => (current.value ? readerLabel(current.value) : ""));
const book = computed(() => (bookId.value ? derived.bookById.value.get(bookId.value) ?? null : null));
const canDelete = computed(() => !!editing.value && (editing.value.recordedBy === myId.value || isOwner.value));
/** 在读的排前面，放弃的不列（编辑时保留原来的书）。 */
const choices = computed(() =>
  [...derived.books.value]
    .filter(item => item.status !== "abandoned" || item.id === bookId.value)
    .sort((a, b) => statusOrder[a.status] - statusOrder[b.status] || a.title.localeCompare(b.title, "zh-CN"))
);

watch(
  () => ui.log.open,
  open => {
    if (!open) return;
    const log = ui.log.log;
    error.value = "";
    finishBook.value = false;
    if (log) {
      bookId.value = log.bookId && derived.bookById.value.has(log.bookId) ? log.bookId : "";
      minutes.value = log.minutes;
      readOn.value = log.readOn;
      pageTo.value = log.pageTo ?? "";
      note.value = log.note;
      together.value = log.together;
    } else {
      const reading = choices.value.find(item => item.status === "reading");
      bookId.value = ui.log.bookId || reading?.id || "";
      minutes.value = ui.log.minutes || 20;
      readOn.value = todayDate;
      pageTo.value = "";
      note.value = "";
      together.value = false;
    }
  }
);

const close = () => (ui.log.open = false);

const save = async () => {
  const value = Number(minutes.value);
  if (!Number.isInteger(value) || value < 1 || value > 600) {
    error.value = "阅读时长须在 1–600 分钟之间";
    return;
  }
  if (!readOn.value) {
    error.value = "请选择日期";
    return;
  }
  const page = pageTo.value === "" ? null : Number(pageTo.value);
  saving.value = true;
  error.value = "";
  const finishing = finishBook.value && book.value ? book.value.title : "";
  const ok = await run(async () => {
    if (editing.value) {
      await write("PATCH", `logs/${editing.value.id}`, {
        bookId: bookId.value || null,
        readOn: readOn.value,
        minutes: value,
        pageTo: page,
        note: note.value,
        together: together.value
      });
    } else {
      await write("POST", "logs", {
        id: newId(),
        bookId: bookId.value || null,
        readOn: readOn.value,
        minutes: value,
        pageTo: page,
        note: note.value,
        together: together.value,
        finishBook: finishBook.value
      });
    }
  });
  saving.value = false;
  if (!ok) return;
  close();
  if (finishing) toast(`🎉 读完了《${finishing}》！又一本书放上了书墙`, "celebrate");
  else if (!editing.value) toast(`已记录 ${value} 分钟，连续阅读 ${derived.streak.value.days} 天`);
  else toast("已保存");
};

const remove = async () => {
  const log = editing.value;
  if (!log || !(await askConfirm("删除阅读记录", "删除这条阅读记录？"))) return;
  if (await run(() => write("DELETE", `logs/${log.id}`), "已删除记录")) close();
};
</script>
