<template>
  <Modal :open="ui.purchaseEditor.open" :title="title" hide-footer size="wide" @close="close">
    <form class="inv-form inv-editor" @submit.prevent="save" @keydown.ctrl.enter.prevent="save">
      <template v-if="received">
        <p class="inv-faint">
          {{ received.purchaseDate }} 入库 ×{{ formatQuantity(received.receivedQuantity ?? received.quantity) }}{{ received.unit }}
          <template v-if="receivedItem">，现在在 {{ locationPath(receivedItem.locationId) }}</template>。已入库的记录只能修改实付、购买日期、渠道与备注。
        </p>
        <div class="inv-buy-grid">
          <label class="wba-field">
            <span class="wba-label">实付合计（元）</span>
            <input v-model="form.paidText" class="input" type="number" min="0" step="0.01" />
          </label>
          <label class="wba-field">
            <span class="wba-label">购买日期</span>
            <input v-model="form.purchaseDate" class="input" type="date" required />
          </label>
          <label class="wba-field">
            <span class="wba-label">购买渠道</span>
            <input v-model="form.channel" class="input" maxlength="20" list="inv-channel-list" placeholder="京东、超市…" />
          </label>
        </div>
      </template>

      <template v-else>
        <label class="wba-field">
          <span class="wba-label">名称 *</span>
          <input ref="nameInput" v-model="form.name" class="input" maxlength="40" placeholder="要买什么，如：牛奶、5 号电池" />
        </label>
        <div class="wba-field">
          <span class="wba-label">补货</span>
          <div v-if="linked" class="inv-chips">
            <span class="chip is-primary">关联：{{ linked.name }} · {{ locationPath(linked.locationId) }} · 现有 {{ quantityText(linked) }}</span>
            <button type="button" class="inv-link" @click="form.itemId = null">取消关联</button>
          </div>
          <div v-else-if="suggestions.length" class="inv-chips">
            <span class="inv-faint">是给已有物品补货？</span>
            <button v-for="item in suggestions" :key="item.id" type="button" class="chip inv-chip-btn" @click="link(item)">
              {{ item.name }}（{{ locationPath(item.locationId) }}）
            </button>
          </div>
          <span v-else class="inv-faint">不关联：入库时新建一件物品。名称与已有物品相同时可以关联，入库时数量直接加上去。</span>
        </div>

        <div class="inv-buy-grid">
          <label class="wba-field">
            <span class="wba-label">数量</span>
            <input v-model.number="form.quantity" class="input" type="number" min="0.01" step="any" />
          </label>
          <label class="wba-field">
            <span class="wba-label">单位</span>
            <input v-model="form.unit" class="input" maxlength="8" placeholder="盒、包、件…" />
          </label>
          <label class="wba-field">
            <span class="wba-label">分类</span>
            <select v-model="form.categoryId" class="input">
              <option :value="null">未分类</option>
              <option v-for="category in store.categories.value" :key="category.id" :value="category.id">{{ category.name }}</option>
            </select>
          </label>
          <label class="wba-field">
            <span class="wba-label">预计单价（元）</span>
            <input v-model="form.estText" class="input" type="number" min="0" step="0.01" placeholder="选填" />
          </label>
          <label class="wba-field">
            <span class="wba-label">购买渠道</span>
            <input v-model="form.channel" class="input" maxlength="20" list="inv-channel-list" placeholder="京东、超市…" />
          </label>
          <label class="wba-field">
            <span class="wba-label">希望在这天前买到</span>
            <input v-model="form.needBy" class="input" type="date" />
          </label>
        </div>

        <div v-if="derived.isFamily.value" class="wba-field">
          <span class="wba-label">谁去买</span>
          <div class="segmented inv-owner-seg" role="radiogroup" aria-label="谁去买">
            <button type="button" role="radio" class="segmented-item" :class="{ active: !form.assigneeUserId }" :aria-checked="!form.assigneeUserId" @click="form.assigneeUserId = null">不指定</button>
            <button
              v-for="member in store.members.value"
              :key="member.userId"
              type="button"
              role="radio"
              class="segmented-item"
              :class="{ active: form.assigneeUserId === member.userId }"
              :aria-checked="form.assigneeUserId === member.userId"
              @click="form.assigneeUserId = member.userId"
            >
              {{ ownerName(member.userId) }}
            </button>
          </div>
        </div>

        <div class="wba-field">
          <span class="wba-label">买回来放到</span>
          <button v-if="!linked" type="button" class="input inv-picker-btn" @click="pickerOpen = true">
            <Ico :d="UI_ICONS.pin" />
            <span>{{ form.locationId ? locationPath(form.locationId) : "还没想好（入库时再选）" }}</span>
            <Ico :d="UI_ICONS.chevronDown" :size="14" />
          </button>
          <span v-else class="inv-faint">补货默认放回 {{ locationPath(linked.locationId) }}，入库时可以改</span>
        </div>

        <label class="wba-field">
          <span class="wba-label">商品链接</span>
          <input v-model="form.link" class="input" maxlength="500" placeholder="https://…（选填，点击可在浏览器打开）" />
        </label>
      </template>

      <label class="wba-field">
        <span class="wba-label">备注</span>
        <textarea v-model="form.note" class="wba-textarea inv-note-input" maxlength="500" placeholder="规格、口味、型号…"></textarea>
      </label>
      <datalist id="inv-channel-list">
        <option v-for="channel in channels" :key="channel" :value="channel"></option>
      </datalist>

      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="inv-form-actions">
        <label v-if="!editing" class="wba-check"><input v-model="continuous" type="checkbox" />连续添加 <span class="inv-faint">保存后保留分类、渠道与谁去买</span></label>
        <span class="inv-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving">保存 <span class="inv-kbd">{{ modKeyLabel }}+Enter</span></button>
      </div>
    </form>
  </Modal>

  <LocationPicker
    :open="pickerOpen"
    title="买回来放到"
    :initial="form.locationId ?? ''"
    hint="入库时默认放到这里；“未放置”表示入库时再决定。"
    @close="pickerOpen = false"
    @pick="(_space, id) => ((form.locationId = id), (pickerOpen = false))"
  />
</template>

<script setup lang="ts">
// 采购项的新建与编辑（v3.2.24）；已入库的只能改实付、购买日期、渠道与备注。
import { computed, nextTick, reactive, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { appStorage } from "../../../sdk";
import { UI_ICONS } from "../icons";
import { formatQuantity, newId, quantityText, searchTerms } from "../logic";
import { matchItem } from "../purchase";
import { errorText, useInventoryStore } from "../store";
import type { InventoryItem, InventoryPurchase, PurchaseDraft } from "../types";
import { derived, locationPath, ownerName, toast, ui } from "../view";
import Ico from "./Ico.vue";
import LocationPicker from "./LocationPicker.vue";
import { modKeyLabel } from "../../../../platform";

const store = useInventoryStore();
const storage = appStorage("inventory");
const nameInput = ref<HTMLInputElement | null>(null);
const pickerOpen = ref(false);
const saving = ref(false);
const error = ref("");
const continuous = ref(storage.get("purchaseContinuous", false));

const empty = () => ({
  name: "",
  itemId: null as string | null,
  quantity: 1,
  unit: "",
  categoryId: null as string | null,
  estText: "",
  channel: "",
  needBy: "",
  assigneeUserId: null as string | null,
  locationId: null as string | null,
  link: "",
  note: "",
  paidText: "",
  purchaseDate: ""
});

const form = reactive(empty());
const editing = computed(() => ui.purchaseEditor.purchase);
const received = computed(() => (editing.value?.status === "received" ? editing.value : null));
const receivedItem = computed(() =>
  received.value?.receivedItemId ? derived.itemsById.value.get(received.value.receivedItemId) : undefined
);
const title = computed(() => (received.value ? "修改采购记录" : editing.value ? "编辑采购" : "添加采购"));
const linked = computed(() => (form.itemId ? derived.itemsById.value.get(form.itemId) ?? null : null));

/** 名称相近的已有物品（最多 4 个），完全同名的排最前。 */
const suggestions = computed(() => {
  const terms = searchTerms(form.name);
  if (!terms.length) return [];
  const exact = matchItem(store.items.value, form.name);
  const hits = store.items.value.filter(
    item => item.status !== "disposed" && item.id !== exact?.id && terms.every(term => item.name.toLowerCase().includes(term))
  );
  return [...(exact ? [exact] : []), ...hits].slice(0, 4);
});

/** 用过的渠道（最近的在前）。 */
const channels = computed(() => {
  const seen = new Set<string>();
  for (const p of [...store.purchases.value].sort((a, b) => b.updatedAt.localeCompare(a.updatedAt))) {
    if (p.channel.trim()) seen.add(p.channel.trim());
  }
  return [...seen].slice(0, 20);
});

const optionalNumber = (text: string) => {
  const trimmed = String(text ?? "").trim();
  if (!trimmed) return null;
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
};

const fill = (purchase: InventoryPurchase | null, draft: PurchaseDraft | null) => {
  Object.assign(form, empty());
  error.value = "";
  const source = purchase ?? draft;
  if (!source) return;
  Object.assign(form, {
    name: source.name ?? "",
    itemId: source.itemId ?? null,
    quantity: source.quantity ?? 1,
    unit: source.unit ?? "",
    categoryId: source.categoryId ?? null,
    estText: source.estPrice === null || source.estPrice === undefined ? "" : String(source.estPrice),
    channel: source.channel ?? "",
    needBy: source.needBy ?? "",
    assigneeUserId: source.assigneeUserId ?? null,
    locationId: source.locationId ?? null,
    link: source.link ?? "",
    note: source.note ?? "",
    paidText: source.paidAmount === null || source.paidAmount === undefined ? "" : String(source.paidAmount),
    purchaseDate: source.purchaseDate ?? ""
  });
};

watch(
  () => ui.purchaseEditor.open,
  async open => {
    if (!open) return;
    fill(ui.purchaseEditor.purchase, ui.purchaseEditor.draft);
    await nextTick();
    nameInput.value?.focus();
  }
);

const close = () => {
  ui.purchaseEditor.open = false;
};

const link = (item: InventoryItem) => {
  form.itemId = item.id;
  if (!form.unit) form.unit = item.unit;
  if (!form.categoryId) form.categoryId = item.categoryId;
  if (!form.estText && item.price !== null) form.estText = String(item.price);
};

const draft = (): PurchaseDraft => {
  if (received.value) {
    return {
      paidAmount: optionalNumber(form.paidText),
      purchaseDate: form.purchaseDate || received.value.purchaseDate,
      channel: form.channel.trim(),
      note: form.note.trim()
    };
  }
  return {
    name: form.name.trim(),
    itemId: form.itemId,
    quantity: Number(form.quantity) || 0,
    unit: form.unit.trim(),
    categoryId: form.categoryId,
    estPrice: optionalNumber(form.estText),
    channel: form.channel.trim(),
    needBy: form.needBy || null,
    assigneeUserId: derived.isFamily.value ? form.assigneeUserId : null,
    // 补货时位置跟着物品走，不单独计划。
    locationId: form.itemId ? null : form.locationId,
    link: form.link.trim(),
    note: form.note.trim()
  };
};

/** 编辑时只提交改动过的字段。 */
const changedFields = (current: InventoryPurchase, next: PurchaseDraft): PurchaseDraft => {
  const patch: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(next)) {
    const before = current[key as keyof InventoryPurchase];
    if (JSON.stringify(before ?? null) !== JSON.stringify(value ?? null)) patch[key] = value;
  }
  return patch as PurchaseDraft;
};

const save = async () => {
  if (saving.value) return;
  error.value = "";
  const next = draft();
  if (!received.value) {
    if (!next.name) {
      error.value = "请填写名称";
      return;
    }
    if (!((next.quantity ?? 0) > 0)) {
      error.value = "数量须大于 0";
      return;
    }
    if (next.link && !/^https?:\/\/\S+$/i.test(next.link)) {
      error.value = "商品链接须以 http:// 或 https:// 开头";
      return;
    }
  }
  saving.value = true;
  try {
    const current = editing.value;
    if (current) {
      const patch = changedFields(current, next);
      if (Object.keys(patch).length) await store.updatePurchase(current.id, patch);
      toast("已保存");
      close();
    } else {
      const name = next.name ?? "";
      await store.createPurchase({ ...next, id: newId(), name });
      storage.set("purchaseContinuous", continuous.value);
      toast(`已加入采购：${name}`);
      if (continuous.value) {
        const keep = { categoryId: form.categoryId, channel: form.channel, assigneeUserId: form.assigneeUserId, needBy: form.needBy };
        Object.assign(form, empty(), keep);
        await nextTick();
        nameInput.value?.focus();
      } else {
        close();
      }
    }
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};

</script>
