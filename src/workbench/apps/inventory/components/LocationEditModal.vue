<template>
  <Modal :open="ui.locationEditor.open" :title="editing ? '编辑位置' : '新建位置'" hide-footer @close="close">
    <form class="inv-form" @submit.prevent="save">
      <label class="wba-field">
        <span class="wba-label">名称 *</span>
        <input ref="nameInput" v-model="name" class="input" maxlength="30" placeholder="如：主卧、衣柜、第二层、收纳箱 A" />
      </label>
      <div class="wba-field">
        <span class="wba-label">类型</span>
        <div class="segmented" role="radiogroup" aria-label="位置类型">
          <button
            v-for="(label, key) in LOCATION_KIND_LABELS"
            :key="key"
            type="button"
            role="radio"
            class="segmented-item"
            :class="{ active: kind === key }"
            :aria-checked="kind === key"
            @click="kind = key"
          >
            {{ label }}
          </button>
        </div>
      </div>
      <div class="wba-field">
        <span class="wba-label">放在</span>
        <button type="button" class="input inv-picker-btn" @click="pickerOpen = true">
          <Ico :d="UI_ICONS.pin" />
          <span>{{ parentId ? locationPath(parentId) : "顶层（房间）" }}</span>
          <Ico :d="UI_ICONS.chevronDown" :size="14" />
        </button>
      </div>
      <label class="wba-field">
        <span class="wba-label">备注</span>
        <input v-model="note" class="input" maxlength="200" placeholder="可选" />
      </label>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="inv-form-actions">
        <span class="inv-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving">保存</button>
      </div>
    </form>
  </Modal>
  <LocationPicker
    :open="pickerOpen"
    title="放在哪个位置下"
    :exclude="excluded"
    :initial="parentId ?? ''"
    hint="选“未放置”即放在顶层。"
    @close="pickerOpen = false"
    @pick="(_space, id) => ((parentId = id), (pickerOpen = false))"
  />
</template>

<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { UI_ICONS } from "../icons";
import { canMoveLocation, descendantIds, LOCATION_KIND_LABELS, newId } from "../logic";
import { errorText, useInventoryStore } from "../store";
import type { LocationKind } from "../types";
import { derived, locationPath, toast, ui } from "../view";
import Ico from "./Ico.vue";
import LocationPicker from "./LocationPicker.vue";

const store = useInventoryStore();
const name = ref("");
const kind = ref<LocationKind>("room");
const note = ref("");
const parentId = ref<string | null>(null);
const pickerOpen = ref(false);
const saving = ref(false);
const error = ref("");
const nameInput = ref<HTMLInputElement | null>(null);

const editing = computed(() => ui.locationEditor.location);
const excluded = computed(() =>
  editing.value ? [editing.value.id, ...descendantIds(derived.children.value, editing.value.id)] : []
);

watch(
  () => ui.locationEditor.open,
  async open => {
    if (!open) return;
    const location = ui.locationEditor.location;
    error.value = "";
    name.value = location?.name ?? "";
    note.value = location?.note ?? "";
    parentId.value = location ? location.parentId : ui.locationEditor.parentId;
    const parent = parentId.value ? derived.byId.value.get(parentId.value) : undefined;
    kind.value = location?.kind ?? (!parent ? "room" : parent.kind === "room" ? "furniture" : parent.kind === "furniture" ? "area" : "container");
    await nextTick();
    nameInput.value?.focus();
  }
);

const close = () => {
  ui.locationEditor.open = false;
};

const save = async () => {
  if (!name.value.trim()) {
    error.value = "请填写名称";
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    const location = editing.value;
    if (location) {
      if (parentId.value !== location.parentId && !canMoveLocation(derived.byId.value, derived.children.value, location.id, parentId.value)) {
        throw new Error("位置最多 6 层，不能移到这里");
      }
      const patch: Record<string, unknown> = {};
      if (name.value.trim() !== location.name) patch.name = name.value.trim();
      if (kind.value !== location.kind) patch.kind = kind.value;
      if (note.value.trim() !== location.note) patch.note = note.value.trim();
      if (parentId.value !== location.parentId) patch.parentId = parentId.value;
      if (Object.keys(patch).length) await store.updateLocation(location.id, patch);
      toast("已保存位置");
    } else {
      const id = newId();
      await store.createLocation({ id, parentId: parentId.value, name: name.value.trim(), kind: kind.value, note: note.value.trim() });
      if (parentId.value && !ui.expanded.includes(parentId.value)) ui.expanded.push(parentId.value);
      toast(`已新建“${name.value.trim()}”`);
    }
    close();
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
