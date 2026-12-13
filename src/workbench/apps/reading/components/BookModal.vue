<template>
  <Modal :open="ui.book.open" :title="editing ? '编辑书' : '加入书架'" hide-footer @close="close">
    <form class="rd-form rd-book-form" @submit.prevent="save" @paste="onPaste">
      <div class="rd-book-top">
        <div class="rd-cover-edit">
          <button type="button" class="rd-cover-pick" :title="coverHint" @click="fileInput?.click()">
            <img v-if="preview" :src="preview" alt="封面" />
            <span v-else class="rd-cover-empty"><Ico :d="ICONS.image" :size="22" />{{ uploading ? "正在上传…" : "封面" }}</span>
          </button>
          <button v-if="cover" type="button" class="rd-link" @click="clearCover">移除封面</button>
          <input ref="fileInput" type="file" accept="image/*" hidden @change="onPick" />
        </div>
        <div class="rd-book-fields">
          <label class="wba-field">
            <span class="wba-label">书名 *</span>
            <input ref="titleInput" v-model="title" class="input" maxlength="60" placeholder="如：小王子" />
          </label>
          <div class="rd-form-row">
            <label class="wba-field">
              <span class="wba-label">作者</span>
              <input v-model="author" class="input" maxlength="40" placeholder="可不填" />
            </label>
            <label class="wba-field rd-narrow">
              <span class="wba-label">总页数</span>
              <input v-model.number="totalPages" class="input" type="number" min="1" placeholder="可不填" />
            </label>
          </div>
          <label class="wba-field">
            <span class="wba-label">分类</span>
            <select v-model="category" class="input">
              <option v-for="(label, key) in CATEGORY_LABELS" :key="key" :value="key">{{ label }}</option>
            </select>
          </label>
        </div>
      </div>
      <p class="rd-faint rd-hint">点击封面选择图片，也可以直接粘贴截图或把图片拖进窗口。</p>
      <div class="wba-field">
        <span class="wba-label">状态</span>
        <div class="segmented" role="radiogroup" aria-label="书的状态">
          <button
            v-for="(label, key) in STATUS_LABELS"
            :key="key"
            type="button"
            role="radio"
            class="segmented-item"
            :class="{ active: status === key }"
            :aria-checked="status === key"
            @click="status = key"
          >
            {{ label }}
          </button>
        </div>
      </div>
      <div v-if="status !== 'want'" class="rd-form-row">
        <label class="wba-field">
          <span class="wba-label">开始日期</span>
          <input v-model="startedOn" class="input" type="date" />
        </label>
        <label v-if="status === 'finished'" class="wba-field">
          <span class="wba-label">读完日期</span>
          <input v-model="finishedOn" class="input" type="date" />
        </label>
      </div>
      <div v-if="status === 'finished' || status === 'reading'" class="wba-field">
        <span class="wba-label">评分</span>
        <div class="rd-stars" role="radiogroup" aria-label="评分">
          <button
            v-for="n in 5"
            :key="n"
            type="button"
            role="radio"
            class="rd-star"
            :class="{ 'is-on': (rating ?? 0) >= n }"
            :aria-checked="rating === n"
            :aria-label="`${n} 星`"
            @click="rating = rating === n ? null : n"
          >
            <Ico :d="ICONS.star" :size="18" />
          </button>
        </div>
      </div>
      <label class="wba-field">
        <span class="wba-label">短评</span>
        <textarea v-model="review" class="input rd-textarea" maxlength="500" rows="2" placeholder="可不填"></textarea>
      </label>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="rd-form-actions">
        <button v-if="editing" type="button" class="button ghost is-danger" @click="remove">删除</button>
        <span class="rd-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving || uploading">保存</button>
      </div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { reading } from "../../../sdk";
import { coverUrl, uploadCover } from "../covers";
import { ICONS } from "../icons";
import { CATEGORY_LABELS, newId, STATUS_LABELS } from "../logic";
import { errorText, state, write } from "../store";
import type { BookCategory, BookStatus, ReadingCover } from "../types";
import { askConfirm, derived, run, ui } from "../view";
import Ico from "./Ico.vue";

const title = ref("");
const author = ref("");
const totalPages = ref<number | "">("");
const category = ref<BookCategory>("children");
const status = ref<BookStatus>("want");
const startedOn = ref("");
const finishedOn = ref("");
const rating = ref<number | null>(null);
const review = ref("");
const cover = ref<ReadingCover | null>(null);
const preview = ref("");
const uploading = ref(false);
const error = ref("");
const saving = ref(false);
const fileInput = ref<HTMLInputElement | null>(null);
const titleInput = ref<HTMLInputElement | null>(null);
const coverHint = "选择封面图片";

const editing = computed(() => ui.book.book);

const showPreview = async (value: ReadingCover | null) => {
  preview.value = "";
  if (!value) return;
  try {
    preview.value = await coverUrl(state.currentId, value.thumb);
  } catch {
    preview.value = "";
  }
};

watch(
  () => ui.book.open,
  open => {
    if (!open) return;
    const book = ui.book.book;
    error.value = "";
    title.value = book?.title ?? "";
    author.value = book?.author ?? "";
    totalPages.value = book?.totalPages ?? "";
    category.value = book?.category ?? "children";
    status.value = book?.status ?? ui.book.status;
    startedOn.value = book?.startedOn ?? "";
    finishedOn.value = book?.finishedOn ?? "";
    rating.value = book?.rating ?? null;
    review.value = book?.review ?? "";
    cover.value = book?.cover ?? null;
    void showPreview(cover.value);
    void nextTick(() => titleInput.value?.focus());
  }
);

const addImage = async (blob: Blob) => {
  uploading.value = true;
  error.value = "";
  try {
    cover.value = await uploadCover(blob);
    await showPreview(cover.value);
  } catch (err) {
    error.value = errorText(err);
  } finally {
    uploading.value = false;
  }
};

const onPick = (event: Event) => {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (file) void addImage(file);
};

const onPaste = (event: ClipboardEvent) => {
  const image = [...(event.clipboardData?.items ?? [])].find(item => item.kind === "file" && item.type.startsWith("image/"));
  const file = image?.getAsFile();
  if (file) {
    event.preventDefault();
    void addImage(file);
  }
};

const clearCover = () => {
  cover.value = null;
  preview.value = "";
};

// 拖入图片（Windows WebView 只给路径）。
let unlistenDrop: (() => void) | null = null;
watch(
  () => ui.book.open,
  async open => {
    unlistenDrop?.();
    unlistenDrop = null;
    if (!open) return;
    try {
      unlistenDrop = await reading.onFileDrop(async paths => {
        if (!paths[0]) return;
        try {
          await addImage(new Blob([await reading.readImage(paths[0])]));
        } catch (err) {
          error.value = errorText(err);
        }
      });
    } catch {
      unlistenDrop = null;
    }
  }
);
onBeforeUnmount(() => unlistenDrop?.());

const close = () => (ui.book.open = false);

const save = async () => {
  const name = title.value.trim();
  if (!name) {
    error.value = "请填写书名";
    return;
  }
  const pages = totalPages.value === "" ? null : Number(totalPages.value);
  if (pages !== null && (!Number.isInteger(pages) || pages < 1)) {
    error.value = "总页数须为正整数";
    return;
  }
  const duplicate = derived.books.value.find(
    book => book.id !== editing.value?.id && book.title === name && book.author === author.value.trim()
  );
  if (duplicate && !editing.value && !(await askConfirm("书架上已有这本书", `书架上已经有《${name}》了，仍要再添加一本？`, false))) {
    return;
  }
  const body = {
    title: name,
    author: author.value.trim(),
    totalPages: pages,
    category: category.value,
    status: status.value,
    startedOn: status.value === "want" ? null : startedOn.value || null,
    finishedOn: status.value === "finished" ? finishedOn.value || null : null,
    rating: rating.value,
    review: review.value,
    cover: cover.value
  };
  saving.value = true;
  error.value = "";
  const book = editing.value;
  const ok = await run(
    () => (book ? write("PATCH", `books/${book.id}`, body) : write("POST", "books", { id: newId(), ...body })),
    book ? "已保存" : `已把《${name}》加入书架`
  );
  saving.value = false;
  if (ok) close();
};

const remove = async () => {
  const book = editing.value;
  if (!book) return;
  if (!(await askConfirm("删除书", `从书架删除《${book.title}》？阅读记录会保留书名。`))) return;
  if (await run(() => write("DELETE", `books/${book.id}`), "已删除")) close();
};

</script>
