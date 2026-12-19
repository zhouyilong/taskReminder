<template>
  <aside v-if="item" class="inv-detail" aria-label="物品详情">
    <div class="inv-detail-body">
      <div class="inv-detail-head">
        <span class="inv-faint">物品详情</span>
        <button type="button" class="button ghost inv-icon-btn" aria-label="关闭详情" @click="ui.detailId = ''">
          <Ico :d="UI_ICONS.close" />
        </button>
      </div>

      <ItemCover
        :item="item"
        :index="photoIndex"
        large
        class="inv-detail-cover"
        :class="{ 'is-zoomable': item.photos.length }"
        :icon-size="46"
        :role="item.photos.length ? 'button' : undefined"
        :tabindex="item.photos.length ? 0 : undefined"
        :title="item.photos.length ? '点击查看大图' : undefined"
        :aria-label="item.photos.length ? `查看 ${item.name} 的照片` : undefined"
        @click="openPhotos(item.name, item.photos, photoIndex)"
        @keydown.enter.self="openPhotos(item.name, item.photos, photoIndex)"
      >
        <div v-if="item.photos.length > 1" class="inv-dots">
          <button
            v-for="(photo, index) in item.photos"
            :key="photo.sha256"
            type="button"
            class="inv-dot-btn"
            :class="{ 'is-active': index === photoIndex }"
            :aria-label="`第 ${index + 1} 张照片`"
            @click.stop="photoIndex = index"
          ></button>
        </div>
      </ItemCover>

      <div class="inv-detail-title">
        <h2>{{ item.name }}</h2>
        <span class="chip" :class="statusTone">{{ STATUS_LABELS[item.status] ?? item.status }}</span>
      </div>
      <p v-if="item.status === 'lent'" class="inv-lent">
        借给 <strong>{{ item.lentTo }}</strong>
        <template v-if="item.lentDue"> · 应还 {{ item.lentDue }}（{{ relativeDays(daysBetween(today, item.lentDue)) }}）</template>
        <button v-if="!readonly" type="button" class="inv-link" @click="patch({ status: 'stored' }, '已标记为归还')">已归还</button>
      </p>

      <div class="inv-where">
        <Ico :d="UI_ICONS.pin" />
        <button type="button" class="inv-where-path" @click="item.locationId ? browse(item.locationId) : browse(UNPLACED)">
          {{ locationPath(item.locationId) }}
        </button>
        <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="openMover([item.id])">移动到…</button>
      </div>

      <div class="inv-qty">
        <span class="inv-faint">数量</span>
        <div class="inv-stepper">
          <button type="button" aria-label="减一" :disabled="readonly || item.quantity < 1" @click="step(-1)"><Ico :d="UI_ICONS.minus" /></button>
          <span>{{ formatQuantity(item.quantity) }}</span>
          <button type="button" aria-label="加一" :disabled="readonly" @click="step(1)"><Ico :d="UI_ICONS.plus" /></button>
        </div>
        <span>{{ item.unit }}</span>
        <span v-if="item.minQuantity !== null" class="inv-faint">· 少于等于 {{ formatQuantity(item.minQuantity) }} 时提醒</span>
      </div>

      <dl class="inv-fields">
        <div><dt>分类</dt><dd>{{ categoryName(item.categoryId) }}</dd></div>
        <div v-if="derived.isFamily.value"><dt>归属</dt><dd>{{ item.ownerUserId ? ownerName(item.ownerUserId) : "家庭公共" }}</dd></div>
        <div v-if="item.expireDate"><dt>到期日</dt><dd :class="{ 'is-danger': item.expireDate < today }">{{ item.expireDate }}</dd></div>
        <div v-if="item.warrantyUntil"><dt>保修至</dt><dd>{{ item.warrantyUntil }}</dd></div>
        <div v-if="item.purchaseDate"><dt>购买日期</dt><dd>{{ item.purchaseDate }}</dd></div>
        <div v-if="item.price !== null"><dt>价格</dt><dd>¥{{ item.price.toFixed(2) }}</dd></div>
      </dl>
      <div v-if="item.tags.length" class="inv-chips">
        <span v-for="tag in item.tags" :key="tag" class="chip">#{{ tag }}</span>
      </div>
      <p v-if="item.note" class="inv-note">{{ item.note }}</p>

      <div v-if="pendingPurchase || purchases.length" class="inv-history">
        <span class="inv-faint">采购记录</span>
        <button v-if="pendingPurchase" type="button" class="inv-buy-mini is-pending" @click="openPurchaseEditor(pendingPurchase)">
          <Ico :d="UI_ICONS.cart" :size="14" />
          <span>待购买 ×{{ formatQuantity(pendingPurchase.quantity) }}{{ pendingPurchase.unit }}{{ pendingPurchase.channel ? ` · ${pendingPurchase.channel}` : "" }}</span>
        </button>
        <div v-for="p in purchases.slice(0, 6)" :key="p.id" class="inv-buy-mini">
          <Ico :d="UI_ICONS.check" :size="14" />
          <span>{{ p.purchaseDate }} ×{{ formatQuantity(p.receivedQuantity ?? p.quantity) }}{{ p.unit }}{{ p.channel ? ` · ${p.channel}` : "" }}</span>
          <span class="inv-spacer"></span>
          <span class="inv-faint">{{ p.paidAmount === null ? "" : moneyText(p.paidAmount) }}</span>
        </div>
        <span v-if="avgPrice !== null" class="inv-faint">平均单价 {{ moneyText(avgPrice) }}（共 {{ purchases.length }} 次）</span>
      </div>

      <div class="inv-history">
        <span class="inv-faint">位置与修改记录</span>
        <div v-for="entry in history" :key="entry.id" class="inv-history-row">
          <span class="inv-avatar" :class="`tone-${avatarColor(entry.actorId ?? entry.actorName)}`">{{ avatarText(entry.actorName) }}</span>
          <span class="inv-history-text">
            <span>{{ entry.summary || ACTION_LABELS[entry.action] || entry.action }}</span>
            <span class="inv-faint">{{ entry.actorName }} · {{ formatTime(entry.createdAt) }} · {{ ACTION_LABELS[entry.action] ?? "" }}</span>
          </span>
        </div>
        <span v-if="historyError" class="inv-faint">{{ historyError }}</span>
      </div>
    </div>
    <div class="inv-detail-actions">
      <button type="button" class="button secondary" :disabled="readonly" @click="openEditor(item)"><Ico :d="UI_ICONS.edit" />编辑</button>
      <button type="button" class="button secondary" :disabled="!todoEntry" :title="todoEntry ? '' : '设置了到期日、保修、借出或库存提醒后可加入待办'" @click="todoEntry && addTodo(todoEntry)">
        <Ico :d="UI_ICONS.todo" />加入待办
      </button>
      <button
        v-if="derived.purchaseEnabled.value && item.status !== 'disposed'"
        type="button"
        class="button secondary"
        :disabled="readonly"
        :aria-label="pendingPurchase ? '采购中' : '加入采购'"
        :title="pendingPurchase ? '已在采购清单，点击查看' : '加入采购清单（补货）'"
        @click="pendingPurchase ? goto('purchases') : addRestock([item])"
      >
        <Ico :d="UI_ICONS.cart" />{{ pendingPurchase ? "采购中" : "采购" }}
      </button>
      <button type="button" class="button ghost is-danger inv-icon-btn" aria-label="删除" :disabled="readonly" @click="remove"><Ico :d="UI_ICONS.trash" /></button>
    </div>
  </aside>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { UI_ICONS } from "../icons";
import {
  avatarColor,
  avatarText,
  daysBetween,
  formatQuantity,
  reminderGroups,
  relativeDays,
  STATUS_LABELS,
  todayString,
  UNPLACED
} from "../logic";
import { itemHistory, moneyText } from "../purchase";
import { errorText, useInventoryStore } from "../store";
import type { InventoryActivity, ItemDraft } from "../types";
import {
  addRestock,
  addTodo,
  browse,
  categoryName,
  derived,
  locationPath,
  openEditor,
  openMover,
  openPhotos,
  openPurchaseEditor,
  goto,
  ownerName,
  run,
  toast,
  ui
} from "../view";
import Ico from "./Ico.vue";
import ItemCover from "./ItemCover.vue";

const ACTION_LABELS: Record<string, string> = {
  "item.create": "新增",
  "item.update": "修改",
  "item.move": "移动",
  "item.delete": "删除",
  "item.restore": "恢复",
  "item.transfer_in": "移入",
  "item.transfer_out": "移出",
  "item.purchase": "采购入库"
};

const store = useInventoryStore();
const readonly = store.readonly;
const today = todayString();
const photoIndex = ref(0);
const history = ref<InventoryActivity[]>([]);
const historyError = ref("");

const item = computed(() => store.items.value.find(i => i.id === ui.detailId) ?? null);

const statusTone = computed(() => {
  switch (item.value?.status) {
    case "lent":
      return "is-violet";
    case "in_use":
      return "is-success";
    case "stored":
      return "is-primary";
    default:
      return "";
  }
});

/** 采购（v3.2.24）：待购买的那一项与已入库的记录。 */
const pendingPurchase = computed(() =>
  item.value ? (derived.pendingPurchases.value.find(p => p.itemId === item.value!.id) ?? null) : null
);
const purchases = computed(() => (item.value ? itemHistory(store.purchases.value, item.value.id) : []));
const avgPrice = computed(() => {
  const priced = purchases.value.filter(p => p.paidAmount !== null && (p.receivedQuantity ?? p.quantity) > 0);
  if (priced.length < 2) return null;
  const paid = priced.reduce((sum, p) => sum + (p.paidAmount ?? 0), 0);
  const quantity = priced.reduce((sum, p) => sum + (p.receivedQuantity ?? p.quantity), 0);
  return quantity > 0 ? paid / quantity : null;
});

/** 这件物品当前最该提醒的一条（加入待办用）。 */
const todoEntry = computed(() => {
  if (!item.value) return null;
  const groups = reminderGroups([item.value], today, 3650);
  return groups.expired[0] ?? groups.lent[0] ?? groups.soon[0] ?? groups.warranty[0] ?? groups.lowStock[0] ?? null;
});

const formatTime = (iso: string) => {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getMonth() + 1} 月 ${date.getDate()} 日 ${pad(date.getHours())}:${pad(date.getMinutes())}`;
};

const loadHistory = async (id: string) => {
  historyError.value = "";
  try {
    const page = await store.activities({ targetId: id });
    if (ui.detailId === id) history.value = page.items.slice(0, 12);
  } catch (error) {
    history.value = [];
    historyError.value = store.readonly.value ? "离线时看不到修改记录" : errorText(error);
  }
};

watch(
  () => [ui.detailId, item.value?.seq] as const,
  ([id], previous) => {
    if (!id) return;
    if (previous?.[0] !== id) photoIndex.value = 0;
    void loadHistory(id);
  },
  { immediate: true }
);

const patch = (body: ItemDraft, success?: string) => {
  const target = item.value;
  if (target) void run(() => store.updateItem(target.id, body), success);
};

const step = (delta: number) => {
  const target = item.value;
  if (!target) return;
  patch({ quantity: Math.max(0, Math.round((target.quantity + delta) * 100) / 100) });
};

const remove = async () => {
  const target = item.value;
  if (!target) return;
  if (await run(() => store.deleteItems([target.id]))) {
    ui.detailId = "";
    toast(`已删除“${target.name}”`, "ok", { label: "撤销", run: () => void run(() => store.restoreItems([target.id])) });
  }
};
</script>
