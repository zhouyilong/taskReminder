<template>
  <Modal :open="ui.receiver.open" :title="title" hide-footer size="wide" @close="close">
    <form class="inv-form" @submit.prevent="save" @keydown.ctrl.enter.prevent="save">
      <div class="inv-receive-head">
        <label class="wba-field">
          <span class="wba-label">购买日期</span>
          <input v-model="purchaseDate" class="input" type="date" required />
        </label>
        <p class="inv-faint">
          补货的加到原物品上（数量相加，单价按这次更新）；没关联的新建一件物品。位置选“未放置”的，入库后可以再放。
        </p>
      </div>
      <div class="inv-receive-list">
        <div v-for="row in rows" :key="row.purchase.id" class="inv-receive-row">
          <div class="inv-receive-title">
            <strong>{{ row.purchase.name }}</strong>
            <span v-if="row.item" class="chip is-primary">补货 · 现有 {{ quantityText(row.item) }}</span>
            <span v-else class="chip is-success">新物品</span>
          </div>
          <div class="inv-receive-fields">
            <label class="wba-field">
              <span class="wba-label">实际数量{{ row.purchase.unit ? `（${row.purchase.unit}）` : "" }}</span>
              <input v-model.number="row.quantity" class="input" type="number" min="0.01" step="any" />
            </label>
            <label class="wba-field">
              <span class="wba-label">实付合计（元）</span>
              <input v-model="row.paidText" class="input" type="number" min="0" step="0.01" :placeholder="paidHint(row)" />
            </label>
            <label class="wba-field">
              <span class="wba-label">保质期至</span>
              <input v-model="row.expireDate" class="input" type="date" />
            </label>
            <div class="wba-field">
              <span class="wba-label">放到</span>
              <button type="button" class="input inv-picker-btn" @click="picking = row.purchase.id">
                <Ico :d="UI_ICONS.pin" />
                <span>{{ row.locationId ? locationPath(row.locationId) : "未放置" }}</span>
                <Ico :d="UI_ICONS.chevronDown" :size="14" />
              </button>
            </div>
          </div>
        </div>
      </div>
      <p v-if="error" class="wba-status is-error">{{ error }}</p>
      <div class="inv-form-actions">
        <span class="inv-faint">{{ summary }}</span>
        <span class="inv-spacer"></span>
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving || !rows.length">入库 <span class="inv-kbd">{{ modKeyLabel }}+Enter</span></button>
      </div>
    </form>
  </Modal>

  <LocationPicker
    :open="picking !== null"
    title="放到"
    :initial="pickingRow?.locationId ?? ''"
    hint="双击位置直接确定；“未放置”表示入库后再放。"
    @close="picking = null"
    @pick="pick"
  />
</template>

<script setup lang="ts">
// 采购入库（v3.2.24）：一次入库一项或多项，补货合并到原物品，其余新建物品。
import { computed, ref, watch } from "vue";
import Modal from "../../../../components/Modal.vue";
import { UI_ICONS } from "../icons";
import { quantityText, todayString } from "../logic";
import { defaultReceiveLocation, estimatedTotal, moneyText, receiveTarget } from "../purchase";
import { errorText, useInventoryStore } from "../store";
import type { InventoryItem, InventoryPurchase, ReceiveEntry } from "../types";
import { derived, goto, locationPath, openMover, toast, ui } from "../view";
import Ico from "./Ico.vue";
import LocationPicker from "./LocationPicker.vue";
import { modKeyLabel } from "../../../../platform";

interface Row {
  purchase: InventoryPurchase;
  item: InventoryItem | null;
  quantity: number;
  paidText: string;
  expireDate: string;
  locationId: string | null;
}

const store = useInventoryStore();
const rows = ref<Row[]>([]);
const purchaseDate = ref(todayString());
const picking = ref<string | null>(null);
const saving = ref(false);
const error = ref("");

const title = computed(() => (rows.value.length === 1 ? `入库：${rows.value[0].purchase.name}` : `入库 ${rows.value.length} 项`));
const pickingRow = computed(() => rows.value.find(row => row.purchase.id === picking.value));
const summary = computed(() => {
  const merged = rows.value.filter(row => row.item).length;
  const created = rows.value.length - merged;
  return [merged ? `补货 ${merged} 项` : "", created ? `新增 ${created} 件物品` : ""].filter(Boolean).join("，");
});

watch(
  () => ui.receiver.open,
  open => {
    if (!open) return;
    error.value = "";
    purchaseDate.value = todayString();
    const live = derived.pendingPurchases.value;
    rows.value = ui.receiver.ids.flatMap(id => {
      const purchase = live.find(p => p.id === id);
      if (!purchase) return [];
      const location = defaultReceiveLocation(purchase, derived.itemsById.value);
      return [
        {
          purchase,
          item: receiveTarget(purchase, derived.itemsById.value).item,
          quantity: purchase.quantity,
          paidText: "",
          expireDate: "",
          locationId: location && derived.byId.value.has(location) ? location : null
        }
      ];
    });
  }
);

const close = () => {
  ui.receiver.open = false;
};

const paidHint = (row: Row) => {
  const estimate = estimatedTotal({ estPrice: row.purchase.estPrice, quantity: row.quantity || 0 });
  return estimate === null ? "选填" : `预计 ${moneyText(estimate)}`;
};

const pick = (_space: string, id: string | null) => {
  const row = pickingRow.value;
  if (row) row.locationId = id;
  picking.value = null;
};

const save = async () => {
  if (saving.value || !rows.value.length) return;
  error.value = "";
  const entries: ReceiveEntry[] = [];
  for (const row of rows.value) {
    const quantity = Number(row.quantity);
    if (!(quantity > 0)) {
      error.value = `“${row.purchase.name}”的数量须大于 0`;
      return;
    }
    const paid = String(row.paidText ?? "").trim();
    if (paid && !(Number(paid) >= 0)) {
      error.value = `“${row.purchase.name}”的实付金额不对`;
      return;
    }
    entries.push({
      id: row.purchase.id,
      quantity,
      ...(paid ? { paidAmount: Number(paid) } : {}),
      ...(row.expireDate ? { expireDate: row.expireDate } : {}),
      locationId: row.locationId
    });
  }
  saving.value = true;
  try {
    const mutation = await store.receivePurchases(entries, purchaseDate.value || todayString());
    close();
    ui.purchaseSelection = ui.purchaseSelection.filter(id => !entries.some(entry => entry.id === id));
    const unplaced = (mutation.items ?? []).filter(item => !(item.locationId && derived.byId.value.has(item.locationId)));
    const text = entries.length === 1 ? `“${rows.value[0].purchase.name}”已入库` : `已入库 ${entries.length} 项`;
    if (unplaced.length) {
      toast(`${text}，${unplaced.length} 件还没放好`, "ok", { label: "去放置", run: () => openMover(unplaced.map(item => item.id)) });
    } else {
      toast(text, "ok", { label: "看已入库", run: () => ((ui.purchaseTab = "received"), goto("purchases")) });
    }
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
