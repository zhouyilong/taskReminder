<template>
  <div class="inv-pane">
    <div class="inv-pane-head">
      <h1 class="inv-title">采购</h1>
      <span class="inv-faint">要买的东西家人一起看，买到后入库，自动加到物品里</span>
      <span class="inv-spacer"></span>
      <button
        v-if="familyTodo"
        type="button"
        class="button secondary"
        :disabled="readonly || !sendable.length"
        :title="sendable.length ? '合成一条家庭待办，家人都能看到' : toBuy.length ? '要买的东西都已经在家庭待办里' : ''"
        @click="openSender(sendable.map(p => p.id))"
      >
        <Ico :d="UI_ICONS.todo" :size="14" />发到家庭待办
      </button>
      <button type="button" class="button" :disabled="readonly" @click="openPurchaseEditor(null)">
        <Ico :d="UI_ICONS.plus" :size="14" />添加采购
      </button>
    </div>

    <div class="inv-stats is-3">
      <button type="button" class="inv-stat" :class="{ 'is-warn': late > 0 }" @click="ui.purchaseTab = 'pending'">
        <span class="inv-faint">待购买</span>
        <b>{{ stats.pending }}</b>
        <span class="inv-stat-sub" :class="{ 'is-danger': late > 0 }">{{ late ? `${late} 项已过希望日期` : autoCount ? `${autoCount} 项因库存不足自动加入` : "按分类或渠道查看" }}</span>
      </button>
      <div class="inv-stat">
        <span class="inv-faint">预计花费</span>
        <b>{{ moneyText(stats.estimated) }}</b>
        <span class="inv-stat-sub">{{ priced }} 项填了预计单价</span>
      </div>
      <button type="button" class="inv-stat" @click="ui.purchaseTab = 'received'">
        <span class="inv-faint">本月已花</span>
        <b>{{ moneyText(stats.monthSpent) }}</b>
        <span class="inv-stat-sub is-ok">本月入库 {{ monthCount }} 项</span>
      </button>
    </div>

    <div v-if="unplaced.length" class="inv-notice" role="status">
      <Ico :d="UI_ICONS.pin" />
      <span>{{ unplaced.length }} 件刚买的东西还没放好：{{ unplacedNames }}</span>
      <span class="inv-spacer"></span>
      <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="openMover(unplaced.map(i => i.id))">放到…</button>
      <button type="button" class="inv-link" @click="browse(UNPLACED)">查看未放置</button>
    </div>

    <form class="inv-quick-add" @submit.prevent="quickAdd">
      <Ico :d="UI_ICONS.cart" />
      <input
        v-model="quick"
        class="input"
        maxlength="60"
        :disabled="readonly"
        placeholder="添加要买的东西，如“牛奶 ×2”，回车添加；与已有物品同名时自动关联补货"
        aria-label="快速添加采购"
      />
      <span v-if="quickMatch" class="chip is-success">补货：{{ quickMatch.name }}（现有 {{ quantityText(quickMatch) }}）</span>
      <button type="submit" class="button secondary" :disabled="readonly || !quick.trim()">添加</button>
    </form>

    <div class="inv-toolbar">
      <div class="segmented" role="radiogroup" aria-label="采购状态">
        <button type="button" role="radio" class="segmented-item" :class="{ active: ui.purchaseTab === 'pending' }" :aria-checked="ui.purchaseTab === 'pending'" @click="ui.purchaseTab = 'pending'">
          待购买 {{ toBuy.length }}
        </button>
        <button type="button" role="radio" class="segmented-item" :class="{ active: ui.purchaseTab === 'received' }" :aria-checked="ui.purchaseTab === 'received'" @click="ui.purchaseTab = 'received'">
          已入库
        </button>
      </div>
      <span class="inv-spacer"></span>
      <div v-if="ui.purchaseTab === 'pending'" class="segmented" role="radiogroup" aria-label="分组方式">
        <button
          v-for="(label, key) in GROUP_LABELS"
          :key="key"
          type="button"
          role="radio"
          class="segmented-item"
          :class="{ active: ui.purchaseGroup === key }"
          :aria-checked="ui.purchaseGroup === key"
          @click="setGroup(key)"
        >
          {{ label }}
        </button>
      </div>
    </div>

    <div v-if="ui.purchaseTab === 'pending' && selection.length" class="inv-batch">
      <span>已选 {{ selection.length }} 项</span>
      <button type="button" class="button inv-sm" :disabled="readonly" @click="openReceiver(selection)">入库</button>
      <button
        v-if="familyTodo"
        type="button"
        class="button secondary inv-sm"
        :disabled="readonly || !selectedSendable.length"
        :title="selectedSendable.length ? '' : '已经在家庭待办里'"
        @click="openSender(selectedSendable.map(p => p.id))"
      >
        发到家庭待办
      </button>
      <button type="button" class="button ghost is-danger inv-sm" :disabled="readonly" @click="remove(selection)">删除</button>
      <span class="inv-spacer"></span>
      <button type="button" class="inv-link" @click="ui.purchaseSelection = []">取消选择</button>
    </div>

    <template v-if="ui.purchaseTab === 'pending'">
      <section v-if="bought.length" class="inv-section">
        <div class="inv-section-head">
          <h2>已买到，待入库</h2>
          <span class="chip is-success">{{ bought.length }}</span>
          <span class="inv-spacer"></span>
          <button type="button" class="button inv-sm" :disabled="readonly" @click="openReceiver(bought.map(p => p.id))">全部入库</button>
        </div>
        <div v-for="p in bought" :key="p.id" class="inv-buy-row">
          <span class="inv-tile tone-green"><Ico :d="UI_ICONS.check" :size="16" /></span>
          <button type="button" class="inv-buy-main" :title="`编辑 ${p.name}`" @click="openPurchaseEditor(p)">
            <span class="inv-buy-name">
              <strong>{{ p.name }}</strong>
              <span class="inv-faint">×{{ formatQuantity(p.quantity) }}{{ p.unit }}</span>
            </span>
            <span class="inv-buy-tags">
              <span class="inv-faint">{{ boughtText(p) }}</span>
              <span v-if="p.channel" class="chip">{{ p.channel }}</span>
              <span v-if="placeText(p)" class="inv-faint">→ {{ placeText(p) }}</span>
            </span>
          </button>
          <button v-if="p.familyEntryId" type="button" class="chip is-family inv-chip-btn" title="打开这条家庭待办" @click="openFamilyTodo(p.familyEntryId)">家庭待办</button>
          <button type="button" class="button ghost inv-sm" :aria-label="`没买到 ${p.name}`" title="恢复为待购买，之后可以重新发送" :disabled="readonly" @click="notBought(p)">没买到</button>
          <button type="button" class="button inv-sm" :aria-label="`入库 ${p.name}`" :disabled="readonly" @click="openReceiver([p.id])">入库</button>
        </div>
      </section>
      <section v-for="group in groups" :key="group.key" class="inv-section">
        <div class="inv-section-head">
          <input
            type="checkbox"
            class="check-round"
            :checked="group.purchases.every(p => selection.includes(p.id))"
            :aria-label="`全选 ${group.label}`"
            @change="toggleGroup(group.purchases.map(p => p.id))"
          />
          <h2>{{ group.label }}</h2>
          <span class="chip">{{ group.purchases.length }}</span>
          <span class="inv-spacer"></span>
          <span v-if="groupTotal(group.purchases)" class="inv-faint">预计 {{ moneyText(groupTotal(group.purchases)) }}</span>
        </div>
        <div v-for="p in group.purchases" :key="p.id" class="inv-buy-row" :class="{ 'is-selected': selection.includes(p.id) }">
          <input type="checkbox" class="check-round" :checked="selection.includes(p.id)" :aria-label="`选择 ${p.name}`" @change="toggle(p.id)" />
          <button type="button" class="inv-buy-main" :title="`编辑 ${p.name}`" @click="openPurchaseEditor(p)">
            <span class="inv-buy-name">
              <strong>{{ p.name }}</strong>
              <span class="inv-faint">×{{ formatQuantity(p.quantity) }}{{ p.unit }}</span>
            </span>
            <span class="inv-buy-tags">
              <span v-if="p.source === 'lowstock'" class="chip is-warning">库存不足</span>
              <span v-else-if="p.itemId" class="chip is-primary">补货</span>
              <span v-if="p.channel" class="chip">{{ p.channel }}</span>
              <span v-if="needByText(p.needBy, today)" class="chip" :class="needByText(p.needBy, today)!.late ? 'is-danger' : 'is-violet'">{{ needByText(p.needBy, today)!.text }}</span>
              <span v-if="p.assigneeUserId" class="inv-faint">{{ ownerName(p.assigneeUserId) }}去买</span>
              <span v-if="placeText(p)" class="inv-faint">→ {{ placeText(p) }}</span>
              <span v-if="p.note" class="inv-faint inv-ellipsis">{{ p.note }}</span>
            </span>
          </button>
          <button v-if="p.familyEntryId" type="button" class="chip is-family inv-chip-btn" title="打开这条家庭待办" @click="openFamilyTodo(p.familyEntryId)">家庭待办</button>
          <span v-if="estimatedTotal(p) !== null" class="inv-buy-money">≈{{ moneyText(estimatedTotal(p)!) }}</span>
          <button v-if="p.link" type="button" class="button ghost inv-icon-btn" title="打开商品链接" aria-label="打开商品链接" @click="openLink(p.link)">
            <Ico :d="UI_ICONS.link" :size="15" />
          </button>
          <button type="button" class="button inv-sm" :disabled="readonly" @click="openReceiver([p.id])">买到了</button>
          <button type="button" class="button ghost is-danger inv-icon-btn" :aria-label="`删除 ${p.name}`" :disabled="readonly" @click="remove([p.id])">
            <Ico :d="UI_ICONS.trash" :size="15" />
          </button>
        </div>
      </section>
      <div v-if="!pending.length" class="table-empty">
        <span class="table-empty-title">采购清单是空的</span>
        <span class="table-empty-hint">在上面输入要买的东西；给物品设置“库存提醒”后，数量不足时会自动加进来</span>
      </div>
    </template>

    <template v-else>
      <section v-for="month in months" :key="month.month" class="inv-section">
        <div class="inv-section-head">
          <h2>{{ month.label }}</h2>
          <span class="chip">{{ month.purchases.length }}</span>
          <span class="inv-spacer"></span>
          <span class="inv-faint">实付 {{ moneyText(month.total) }}</span>
        </div>
        <div v-for="p in month.purchases" :key="p.id" class="inv-buy-row">
          <span class="inv-tile tone-green"><Ico :d="UI_ICONS.check" :size="16" /></span>
          <button type="button" class="inv-buy-main" :title="`修改 ${p.name} 的采购记录`" @click="openPurchaseEditor(p)">
            <span class="inv-buy-name">
              <strong>{{ p.name }}</strong>
              <span class="inv-faint">×{{ formatQuantity(p.receivedQuantity ?? p.quantity) }}{{ p.unit }}</span>
            </span>
            <span class="inv-buy-tags">
              <span class="inv-faint">{{ p.purchaseDate?.slice(5).replace("-", "/") }}</span>
              <span v-if="p.channel" class="chip">{{ p.channel }}</span>
              <span v-if="p.receivedBy" class="inv-faint">{{ ownerName(p.receivedBy) }}入库</span>
            </span>
          </button>
          <span class="inv-buy-money">{{ p.paidAmount === null ? "未填实付" : moneyText(p.paidAmount) }}</span>
          <template v-if="receivedItem(p)">
            <button
              v-if="receivedItem(p)!.locationId && derived.byId.value.has(receivedItem(p)!.locationId!)"
              type="button"
              class="inv-link inv-buy-place"
              :title="`查看 ${receivedItem(p)!.name}`"
              @click="openDetail(receivedItem(p)!.id)"
            >
              {{ locationPath(receivedItem(p)!.locationId) }}
            </button>
            <button v-else type="button" class="button secondary inv-sm" :disabled="readonly" @click="openMover([receivedItem(p)!.id])">去放置</button>
          </template>
          <span v-else class="inv-faint">物品已删除</span>
          <button type="button" class="button ghost is-danger inv-icon-btn" :aria-label="`删除 ${p.name} 的采购记录`" :disabled="readonly" @click="remove([p.id])">
            <Ico :d="UI_ICONS.trash" :size="15" />
          </button>
        </div>
      </section>
      <div v-if="!months.length" class="table-empty">
        <span class="table-empty-title">还没有入库记录</span>
        <span class="table-empty-hint">待购买的东西买到后点“买到了”，就会入库并出现在这里（保留近 400 天）</span>
      </div>
    </template>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { inventory } from "../../../sdk";
import { UI_ICONS } from "../icons";
import { formatQuantity, newId, parseNameQuantity, quantityText, todayString, UNPLACED } from "../logic";
import {
  estimatedTotal,
  GROUP_LABELS,
  groupByMonth,
  groupPending,
  matchItem,
  moneyText,
  needByText,
  purchaseStats,
  quickDraft,
  receivedOf,
  sendableOf,
  type PurchaseGroupBy
} from "../purchase";
import { errorText, useInventoryStore } from "../store";
import type { InventoryPurchase } from "../types";
import {
  browse,
  categoryName,
  derived,
  locationPath,
  openDetail,
  openFamilyTodo,
  openMover,
  openPurchaseEditor,
  openReceiver,
  openSender,
  ownerName,
  persistUi,
  run,
  toast,
  ui
} from "../view";
import Ico from "../components/Ico.vue";

const store = useInventoryStore();
const readonly = store.readonly;
const today = todayString();
const quick = ref("");

const pending = derived.pendingPurchases;
/** 还没买到的；已买到待入库的在最上面单独一组（v3.2.28）。 */
const toBuy = derived.toBuy;
const bought = derived.bought;
const familyTodo = derived.familyTodoEnabled;
const sendable = computed(() => sendableOf(toBuy.value));
const selectedSendable = computed(() => sendable.value.filter(p => selection.value.includes(p.id)));
const stats = computed(() => purchaseStats(store.purchases.value, today));
const priced = computed(() => toBuy.value.filter(p => p.estPrice !== null).length);
const late = computed(() => toBuy.value.filter(p => p.needBy && p.needBy < today).length);
const autoCount = computed(() => toBuy.value.filter(p => p.source === "lowstock").length);
const monthCount = computed(() => store.purchases.value.filter(p => p.status === "received" && p.purchaseDate?.startsWith(today.slice(0, 7))).length);
const selection = computed(() => ui.purchaseSelection.filter(id => toBuy.value.some(p => p.id === id)));

const categoryOrder = (id: string | null) => (id ? (derived.categoriesById.value.get(id)?.sortOrder ?? 9998) : 9999);
const groups = computed(() => groupPending(toBuy.value, ui.purchaseGroup, id => categoryName(id), categoryOrder));
const months = computed(() => groupByMonth(store.purchases.value));
const groupTotal = (list: InventoryPurchase[]) => list.reduce((sum, p) => sum + (estimatedTotal(p) ?? 0), 0);

const quickMatch = computed(() => {
  const { name } = parseNameQuantity(quick.value);
  return name ? matchItem(store.items.value, name) : null;
});

/** 近 7 天入库、现在还没放置的物品。 */
const unplaced = computed(() => {
  const since = new Date(Date.now() - 7 * 86_400_000).toISOString();
  const ids = new Set(
    receivedOf(store.purchases.value)
      .filter(p => (p.receivedAt ?? "") >= since && p.receivedItemId)
      .map(p => p.receivedItemId!)
  );
  return store.items.value.filter(item => ids.has(item.id) && !(item.locationId && derived.byId.value.has(item.locationId)));
});
const unplacedNames = computed(() => {
  const names = unplaced.value.slice(0, 3).map(i => i.name).join("、");
  return unplaced.value.length > 3 ? `${names} 等` : names;
});

const receivedItem = (p: InventoryPurchase) => (p.receivedItemId ? derived.itemsById.value.get(p.receivedItemId) : undefined);

/** 计划放到：补货显示物品现在的位置。 */
const placeText = (p: InventoryPurchase) => {
  const item = p.itemId ? derived.itemsById.value.get(p.itemId) : undefined;
  const id = item ? item.locationId : p.locationId;
  return id && derived.byId.value.has(id) ? locationPath(id) : "";
};

const setGroup = (key: PurchaseGroupBy) => {
  ui.purchaseGroup = key;
  persistUi();
};

const toggle = (id: string) => {
  ui.purchaseSelection = selection.value.includes(id) ? selection.value.filter(v => v !== id) : [...selection.value, id];
};

const toggleGroup = (ids: string[]) => {
  const all = ids.every(id => selection.value.includes(id));
  ui.purchaseSelection = all ? selection.value.filter(id => !ids.includes(id)) : [...new Set([...selection.value, ...ids])];
};

const quickAdd = async () => {
  const draft = quickDraft(quick.value, store.items.value);
  if (!draft?.name) return;
  const name = draft.name;
  if (await run(() => store.createPurchase({ ...draft, id: newId(), name }))) {
    quick.value = "";
    toast(draft.itemId ? `已加入采购（补货：${name}）` : `已加入采购：${name}`);
  }
};

const openLink = (url: string) => void inventory.openLink(url).catch(error => toast(errorText(error), "error"));

const remove = async (ids: string[]) => {
  const removed = store.purchases.value.filter(p => ids.includes(p.id));
  if (!removed.length) return;
  if (!(await run(() => store.deletePurchases(ids)))) return;
  ui.purchaseSelection = selection.value.filter(id => !ids.includes(id));
  const restorable = removed.filter(p => p.status === "pending");
  const text = removed.length === 1 ? `已删除“${removed[0].name}”` : `已删除 ${removed.length} 项`;
  toast(
    text,
    "ok",
    restorable.length
      ? {
          label: "撤销",
          run: () =>
            void run(async () => {
              for (const p of restorable) {
                await store.createPurchase({
                  id: newId(),
                  name: p.name,
                  itemId: p.itemId && derived.itemsById.value.has(p.itemId) ? p.itemId : null,
                  categoryId: p.categoryId,
                  quantity: p.quantity,
                  unit: p.unit,
                  estPrice: p.estPrice,
                  channel: p.channel,
                  link: p.link,
                  locationId: p.locationId && derived.byId.value.has(p.locationId) ? p.locationId : null,
                  assigneeUserId: p.assigneeUserId,
                  needBy: p.needBy,
                  note: p.note
                });
              }
            })
        }
      : undefined
  );
};

/** 谁在什么时候买到的，如“小红 12/24 18:05 买到”。 */
const boughtText = (p: InventoryPurchase) => {
  const at = new Date(p.boughtAt ?? "");
  const pad = (value: number) => String(value).padStart(2, "0");
  const when = Number.isNaN(at.getTime()) ? "" : ` ${pad(at.getMonth() + 1)}/${pad(at.getDate())} ${pad(at.getHours())}:${pad(at.getMinutes())}`;
  return `${p.boughtBy ? ownerName(p.boughtBy) : "家人"}${when} 买到`;
};

const notBought = (p: InventoryPurchase) => void run(() => store.markNotBought([p.id]), `“${p.name}”已恢复为待购买`);
</script>
