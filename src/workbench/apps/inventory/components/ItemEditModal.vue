<template>
  <Modal :open="ui.editor.open" :title="editing ? '编辑物品' : '添加物品'" hide-footer size="wide" @close="close">
    <form class="inv-form inv-editor" @submit.prevent="save" @paste="onPaste" @keydown.ctrl.enter.prevent="save">
      <!-- 照片 -->
      <div class="inv-photo-row">
        <div v-for="(photo, index) in form.photos" :key="photo.sha256" class="inv-photo-slot">
          <ItemCover
            v-if="previewItem"
            class="is-zoomable"
            :item="previewItem"
            :index="index"
            :icon-size="22"
            role="button"
            tabindex="0"
            title="点击查看大图"
            :aria-label="`查看第 ${index + 1} 张照片`"
            @click="openPhotos(form.name, form.photos, index)"
            @keydown.enter.prevent.stop="openPhotos(form.name, form.photos, index)"
          />
          <span v-if="index === 0" class="inv-photo-cover">封面</span>
          <div class="inv-photo-tools">
            <button v-if="index > 0" type="button" title="设为封面" aria-label="设为封面" @click="makeCover(index)"><Ico :d="UI_ICONS.image" :size="13" /></button>
            <button type="button" title="移除" aria-label="移除照片" @click="form.photos.splice(index, 1)"><Ico :d="UI_ICONS.close" :size="13" /></button>
          </div>
        </div>
        <div v-for="n in uploading" :key="`up-${n}`" class="inv-photo-slot is-busy"><span class="inv-faint">压缩上传中…</span></div>
        <button v-if="form.photos.length + uploading < MAX_PHOTOS" type="button" class="inv-photo-add" @click="fileInput?.click()">
          <span><Ico :d="UI_ICONS.plus" />添加照片（最多 {{ MAX_PHOTOS }} 张）</span>
          <span class="inv-faint">选择文件 · 粘贴截图 {{ modKeyLabel }}+V · 拖入图片；上传前自动压缩</span>
        </button>
        <input ref="fileInput" type="file" accept="image/*" multiple hidden @change="onPick" />
      </div>
      <p v-if="photoError" class="wba-status is-error">{{ photoError }}</p>

      <label class="wba-field">
        <span class="wba-label">名称 *</span>
        <input ref="nameInput" v-model="form.name" class="input" maxlength="60" placeholder="如：护照、5 号电池 ×4" />
        <span v-if="!editing && parsed.quantity" class="inv-faint"><span class="chip is-success">识别到数量 {{ parsed.quantity }}</span> 名称后写“×数量”可直接填数量</span>
      </label>

      <div class="wba-field">
        <span class="wba-label">位置</span>
        <button type="button" class="input inv-picker-btn" @click="pickerOpen = true">
          <Ico :d="UI_ICONS.pin" />
          <span>{{ locationPath(form.locationId) }}</span>
          <Ico :d="UI_ICONS.chevronDown" :size="14" />
        </button>
        <div v-if="recent.length" class="inv-chips">
          <span class="inv-faint">最近：</span>
          <button v-for="id in recent" :key="id" type="button" class="chip inv-chip-btn" :class="{ 'is-primary': form.locationId === id }" @click="form.locationId = id">
            {{ locationPath(id) }}
          </button>
        </div>
      </div>

      <div class="inv-form-grid-3">
        <label class="wba-field">
          <span class="wba-label">数量</span>
          <input v-model.number="form.quantity" class="input" type="number" min="0" step="any" />
        </label>
        <label class="wba-field">
          <span class="wba-label">单位</span>
          <input v-model="form.unit" class="input" maxlength="8" placeholder="件、个、盒…" />
        </label>
        <label class="wba-field">
          <span class="wba-label">分类</span>
          <select v-model="form.categoryId" class="input">
            <option :value="null">未分类</option>
            <option v-for="category in store.categories.value" :key="category.id" :value="category.id">{{ category.name }}</option>
          </select>
        </label>
      </div>

      <div v-if="derived.isFamily.value" class="wba-field">
        <span class="wba-label">归属</span>
        <div class="segmented inv-owner-seg" role="radiogroup" aria-label="归属">
          <button type="button" role="radio" class="segmented-item" :class="{ active: !form.ownerUserId }" :aria-checked="!form.ownerUserId" @click="form.ownerUserId = null">家庭公共</button>
          <button
            v-for="member in store.members.value"
            :key="member.userId"
            type="button"
            role="radio"
            class="segmented-item"
            :class="{ active: form.ownerUserId === member.userId }"
            :aria-checked="form.ownerUserId === member.userId"
            @click="form.ownerUserId = member.userId"
          >
            {{ ownerName(member.userId) }}
          </button>
        </div>
      </div>

      <button type="button" class="inv-more-toggle" :aria-expanded="more" @click="more = !more">
        <Ico :d="more ? UI_ICONS.chevronDown : UI_ICONS.chevronRight" :size="14" />更多信息
        <span class="inv-faint">状态、标签、到期、购买、保修、借出、库存提醒、备注</span>
      </button>
      <div v-if="more" class="inv-form-grid-2">
        <label class="wba-field">
          <span class="wba-label">状态</span>
          <select v-model="form.status" class="input">
            <option v-for="status in STATUS_ORDER" :key="status" :value="status">{{ STATUS_LABELS[status] }}</option>
          </select>
        </label>
        <label class="wba-field">
          <span class="wba-label">标签（逗号分隔）</span>
          <input v-model="form.tagsText" class="input" placeholder="换季, 消耗品" />
        </label>
        <template v-if="form.status === 'lent'">
          <label class="wba-field">
            <span class="wba-label">借给 *</span>
            <input v-model="form.lentTo" class="input" maxlength="30" placeholder="谁借走了" />
          </label>
          <label class="wba-field">
            <span class="wba-label">应还日期</span>
            <input v-model="form.lentDue" class="input" type="date" />
          </label>
        </template>
        <label class="wba-field">
          <span class="wba-label">到期日（保质期 / 有效期）</span>
          <input v-model="form.expireDate" class="input" type="date" />
        </label>
        <label class="wba-field">
          <span class="wba-label">库存提醒：少于等于</span>
          <input v-model="form.minQuantityText" class="input" type="number" min="0" step="any" :placeholder="`不提醒（单位：${form.unit || '件'}）`" />
        </label>
        <label class="wba-field">
          <span class="wba-label">购买日期</span>
          <input v-model="form.purchaseDate" class="input" type="date" />
        </label>
        <label class="wba-field">
          <span class="wba-label">价格（元）</span>
          <input v-model="form.priceText" class="input" type="number" min="0" step="0.01" />
        </label>
        <label class="wba-field">
          <span class="wba-label">保修截止</span>
          <input v-model="form.warrantyUntil" class="input" type="date" />
        </label>
        <label class="wba-field inv-span-2">
          <span class="wba-label">备注</span>
          <textarea v-model="form.note" class="wba-textarea inv-note-input" maxlength="2000"></textarea>
        </label>
      </div>

      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="inv-form-actions">
        <label v-if="!editing" class="wba-check"><input v-model="continuous" type="checkbox" />连续添加 <span class="inv-faint">保存后保留位置与分类</span></label>
        <span class="inv-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving || uploading > 0">保存 <span class="inv-kbd">{{ modKeyLabel }}+Enter</span></button>
      </div>
    </form>
  </Modal>

  <LocationPicker
    :open="pickerOpen"
    title="选择位置"
    :initial="form.locationId ?? ''"
    hint="双击位置直接确定；“未放置”表示还没想好放哪。"
    @close="pickerOpen = false"
    @pick="(_space, id) => ((form.locationId = id), (pickerOpen = false))"
  />
</template>

<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, reactive, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { appStorage, inventory } from "../../../sdk";
import { UI_ICONS } from "../icons";
import { MAX_PHOTOS, newId, parseNameQuantity, STATUS_LABELS, STATUS_ORDER } from "../logic";
import { uploadPhoto } from "../photos";
import { errorText, useInventoryStore } from "../store";
import type { InventoryItem, InventoryPhoto, ItemDraft, ItemStatus } from "../types";
import { derived, locationPath, openPhotos, ownerName, toast, ui } from "../view";
import Ico from "./Ico.vue";
import ItemCover from "./ItemCover.vue";
import LocationPicker from "./LocationPicker.vue";
import { modKeyLabel } from "../../../../platform";

const store = useInventoryStore();
const storage = appStorage("inventory");
const fileInput = ref<HTMLInputElement | null>(null);
const nameInput = ref<HTMLInputElement | null>(null);
const pickerOpen = ref(false);
const more = ref(false);
const continuous = ref(storage.get("continuous", false));
const saving = ref(false);
const uploading = ref(0);
const error = ref("");
const photoError = ref("");

const empty = () => ({
  name: "",
  locationId: null as string | null,
  categoryId: null as string | null,
  quantity: 1,
  unit: "",
  ownerUserId: null as string | null,
  status: "stored" as ItemStatus,
  tagsText: "",
  expireDate: "",
  purchaseDate: "",
  priceText: "",
  warrantyUntil: "",
  lentTo: "",
  lentDue: "",
  minQuantityText: "",
  note: "",
  photos: [] as InventoryPhoto[]
});

const form = reactive(empty());
const editing = computed(() => ui.editor.item);
const parsed = computed(() => parseNameQuantity(form.name));
const recent = computed(() =>
  storage.get<string[]>(`recent:${store.state.currentId}`, []).filter(id => derived.byId.value.has(id)).slice(0, 4)
);

/** 封面预览用的临时物品（照片在 ItemCover 里按哈希取对象 URL）。 */
const previewItem = computed<InventoryItem | null>(() =>
  ({ ...(editing.value ?? ({} as InventoryItem)), photos: form.photos, categoryId: form.categoryId }) as InventoryItem
);

const fill = (item: InventoryItem | null, locationId: string | null) => {
  Object.assign(form, empty());
  error.value = "";
  photoError.value = "";
  if (!item) {
    form.locationId = locationId;
    more.value = false;
    return;
  }
  Object.assign(form, {
    name: item.name,
    locationId: item.locationId,
    categoryId: item.categoryId,
    quantity: item.quantity,
    unit: item.unit,
    ownerUserId: item.ownerUserId,
    status: item.status,
    tagsText: item.tags.join(", "),
    expireDate: item.expireDate ?? "",
    purchaseDate: item.purchaseDate ?? "",
    priceText: item.price === null ? "" : String(item.price),
    warrantyUntil: item.warrantyUntil ?? "",
    lentTo: item.lentTo ?? "",
    lentDue: item.lentDue ?? "",
    minQuantityText: item.minQuantity === null ? "" : String(item.minQuantity),
    note: item.note,
    photos: [...item.photos]
  });
  more.value = !!(item.expireDate || item.purchaseDate || item.warrantyUntil || item.note || item.tags.length || item.status !== "stored" || item.minQuantity !== null);
};

watch(
  () => ui.editor.open,
  async open => {
    if (!open) return;
    fill(ui.editor.item, ui.editor.locationId);
    await nextTick();
    nameInput.value?.focus();
  }
);

const close = () => {
  ui.editor.open = false;
};

const makeCover = (index: number) => {
  const [photo] = form.photos.splice(index, 1);
  form.photos.unshift(photo);
};

const addFiles = async (files: Blob[]) => {
  photoError.value = "";
  const room = MAX_PHOTOS - form.photos.length - uploading.value;
  for (const file of files.slice(0, Math.max(0, room))) {
    uploading.value += 1;
    try {
      const photo = await uploadPhoto(file);
      if (!form.photos.some(p => p.sha256 === photo.sha256)) form.photos.push(photo);
    } catch (err) {
      photoError.value = errorText(err);
    } finally {
      uploading.value -= 1;
    }
  }
  if (files.length > room) photoError.value = `每件物品最多 ${MAX_PHOTOS} 张照片`;
};

const onPick = (event: Event) => {
  const input = event.target as HTMLInputElement;
  const files = [...(input.files ?? [])];
  input.value = "";
  void addFiles(files);
};

const onPaste = (event: ClipboardEvent) => {
  const images = [...(event.clipboardData?.items ?? [])]
    .filter(item => item.kind === "file" && item.type.startsWith("image/"))
    .map(item => item.getAsFile())
    .filter((file): file is File => !!file);
  if (images.length) {
    event.preventDefault();
    void addFiles(images);
  }
};

// 拖入图片（Windows WebView 只给路径）。
let unlistenDrop: (() => void) | null = null;
watch(
  () => ui.editor.open,
  async open => {
    unlistenDrop?.();
    unlistenDrop = null;
    if (!open) return;
    try {
      unlistenDrop = await inventory.onFileDrop(async paths => {
        const blobs: Blob[] = [];
        for (const path of paths) {
          try {
            blobs.push(new Blob([await inventory.readImage(path)]));
          } catch (err) {
            photoError.value = errorText(err);
          }
        }
        void addFiles(blobs);
      });
    } catch {
      unlistenDrop = null;
    }
  }
);
onBeforeUnmount(() => unlistenDrop?.());

const optionalNumber = (text: string) => {
  const trimmed = String(text ?? "").trim();
  if (!trimmed) return null;
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
};

const draft = (): ItemDraft => {
  const name = editing.value ? form.name.trim() : parsed.value.name;
  return {
    name,
    locationId: form.locationId,
    categoryId: form.categoryId,
    quantity: !editing.value && parsed.value.quantity ? parsed.value.quantity : Number(form.quantity) || 0,
    unit: form.unit.trim(),
    ownerUserId: derived.isFamily.value ? form.ownerUserId : null,
    status: form.status,
    tags: form.tagsText.split(/[,，、\s]+/).map(t => t.replace(/^#/, "").trim()).filter(Boolean),
    expireDate: form.expireDate || null,
    purchaseDate: form.purchaseDate || null,
    price: optionalNumber(form.priceText),
    warrantyUntil: form.warrantyUntil || null,
    lentTo: form.status === "lent" ? form.lentTo.trim() || null : null,
    lentDue: form.status === "lent" ? form.lentDue || null : null,
    minQuantity: optionalNumber(form.minQuantityText),
    note: form.note.trim(),
    photos: form.photos
  };
};

/** 编辑时只提交改动过的字段（家人同时改不同字段互不覆盖）。 */
const changedFields = (item: InventoryItem, next: ItemDraft): ItemDraft => {
  const patch: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(next)) {
    const current = item[key as keyof InventoryItem];
    if (JSON.stringify(current ?? null) !== JSON.stringify(value ?? null)) patch[key] = value;
  }
  return patch as ItemDraft;
};

const rememberLocation = (id: string | null) => {
  if (!id) return;
  const key = `recent:${store.state.currentId}`;
  storage.set(key, [id, ...storage.get<string[]>(key, []).filter(value => value !== id)].slice(0, 8));
};

const save = async () => {
  if (saving.value || uploading.value) return;
  error.value = "";
  const next = draft();
  if (!next.name) {
    error.value = "请填写名称";
    return;
  }
  if (next.status === "lent" && !next.lentTo) {
    error.value = "借出时请填写借给谁";
    return;
  }
  saving.value = true;
  try {
    const item = editing.value;
    if (item) {
      const patch = changedFields(item, next);
      if (Object.keys(patch).length) await store.updateItem(item.id, patch);
      toast("已保存");
      close();
    } else {
      const id = newId();
      await store.createItem({ id, ...next });
      rememberLocation(next.locationId ?? null);
      storage.set("continuous", continuous.value);
      toast(`已添加“${next.name}”到 ${locationPath(next.locationId)}`);
      if (continuous.value) {
        const keep = { locationId: form.locationId, categoryId: form.categoryId, ownerUserId: form.ownerUserId };
        Object.assign(form, empty(), keep);
        await nextTick();
        nameInput.value?.focus();
      } else {
        close();
        ui.detailId = id;
      }
    }
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
