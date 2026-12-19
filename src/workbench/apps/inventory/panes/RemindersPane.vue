<template>
  <div class="inv-pane">
    <div class="inv-pane-head">
      <h1 class="inv-title">提醒</h1>
      <span class="inv-faint">需要处理的物品，可一键加入你的待办</span>
      <span class="inv-spacer"></span>
      <div class="segmented" role="radiogroup" aria-label="提醒类型">
        <button
          v-for="tab in tabs"
          :key="tab.key"
          type="button"
          role="radio"
          class="segmented-item"
          :class="{ active: filter === tab.key }"
          :aria-checked="filter === tab.key"
          @click="filter = tab.key"
        >
          {{ tab.label }} {{ tab.count }}
        </button>
      </div>
    </div>

    <div class="inv-reminder-grid">
      <div class="inv-col">
        <section v-if="show('expire') && groups.expired.length" class="inv-section">
          <div class="inv-section-head"><h2>已过期</h2><span class="chip is-danger">{{ groups.expired.length }}</span></div>
          <ReminderRow v-for="entry in groups.expired" :key="entry.item.id" :entry="entry" />
        </section>
        <section v-if="show('expire') && groups.soon.length" class="inv-section">
          <div class="inv-section-head"><h2>{{ SOON_DAYS }} 天内到期</h2><span class="chip is-warning">{{ groups.soon.length }}</span></div>
          <ReminderRow v-for="entry in groups.soon" :key="entry.item.id" :entry="entry" />
        </section>
        <section v-if="show('warranty') && groups.warranty.length" class="inv-section">
          <div class="inv-section-head"><h2>保修将到期</h2><span class="chip is-primary">{{ groups.warranty.length }}</span></div>
          <ReminderRow v-for="entry in groups.warranty" :key="entry.item.id" :entry="entry" />
        </section>
      </div>
      <div class="inv-col">
        <section v-if="show('lowstock') && groups.lowStock.length" class="inv-section">
          <div class="inv-section-head">
            <h2>库存不足</h2>
            <span class="chip is-warning">{{ groups.lowStock.length }}</span>
            <span class="inv-spacer"></span>
            <button v-if="purchase" type="button" class="button inv-sm" :disabled="readonly || !restock.length" @click="addToPurchase">
              加入采购清单（{{ restock.length }}）
            </button>
            <button v-else type="button" class="button inv-sm" :disabled="!shopping.length" @click="makeShoppingList">生成购物清单（{{ shopping.length }}）</button>
          </div>
          <ReminderRow v-for="entry in groups.lowStock" :key="entry.item.id" :entry="entry" hide-todo>
            <template #lead>
              <input
                v-if="!(purchase && inPurchase(entry.item.id))"
                type="checkbox"
                :checked="!unchecked.includes(entry.item.id)"
                :aria-label="`${entry.item.name} 加入${purchase ? '采购清单' : '购物清单'}`"
                @change="toggle(entry.item.id)"
              />
              <span v-else class="inv-check-placeholder" aria-hidden="true"></span>
            </template>
            <template #actions>
              <button v-if="purchase && inPurchase(entry.item.id)" type="button" class="chip is-success inv-chip-btn" title="查看采购清单" @click="goto('purchases')">
                已在采购清单
              </button>
              <div class="inv-stepper is-small">
                <button type="button" aria-label="减一" :disabled="readonly || entry.item.quantity < 1" @click="step(entry.item.id, entry.item.quantity, -1)"><Ico :d="UI_ICONS.minus" :size="12" /></button>
                <span>{{ formatQuantity(entry.item.quantity) }}</span>
                <button type="button" aria-label="加一" :disabled="readonly" @click="step(entry.item.id, entry.item.quantity, 1)"><Ico :d="UI_ICONS.plus" :size="12" /></button>
              </div>
            </template>
          </ReminderRow>
        </section>
        <section v-if="show('lent') && groups.lent.length" class="inv-section">
          <div class="inv-section-head"><h2>借出未还</h2><span class="chip is-violet">{{ groups.lent.length }}</span></div>
          <ReminderRow v-for="entry in groups.lent" :key="entry.item.id" :entry="entry">
            <template #actions>
              <button type="button" class="button secondary inv-sm" :disabled="readonly" @click="returned(entry.item.id)">已归还</button>
            </template>
          </ReminderRow>
        </section>
        <p class="inv-faint inv-reminder-note">
          “加入待办”写入你自己的待办（标签 <span class="chip">物品</span>，截止 = 那一天 17:30）；同一物品同一日期只会生成一条，多台设备也不会重复。
        </p>
      </div>
    </div>
    <div v-if="!derived.reminderCount.value" class="table-empty">
      <span class="table-empty-title">没有需要处理的物品</span>
      <span class="table-empty-hint">给物品填上到期日、保修、借出或库存提醒后，会出现在这里</span>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref } from "vue";
import { openStickyNote, inventory } from "../../../sdk";
import { UI_ICONS } from "../icons";
import { formatQuantity, shoppingList, SOON_DAYS, todayString } from "../logic";
import { errorText, useInventoryStore } from "../store";
import { restockCandidates } from "../purchase";
import { addRestock, derived, goto, run, toast } from "../view";
import Ico from "../components/Ico.vue";
import ReminderRow from "../components/ReminderRow.vue";

type Filter = "all" | "expire" | "warranty" | "lowstock" | "lent";

const store = useInventoryStore();
const readonly = store.readonly;
const filter = ref<Filter>("all");
const unchecked = ref<string[]>([]);
const groups = derived.reminders;

const tabs = computed(() => [
  { key: "all" as Filter, label: "全部", count: derived.reminderCount.value },
  { key: "expire" as Filter, label: "到期", count: groups.value.expired.length + groups.value.soon.length },
  { key: "warranty" as Filter, label: "保修", count: groups.value.warranty.length },
  { key: "lowstock" as Filter, label: "库存不足", count: groups.value.lowStock.length },
  { key: "lent" as Filter, label: "借出", count: groups.value.lent.length }
]);

const show = (kind: Filter) => filter.value === "all" || filter.value === kind;

const shopping = computed(() => groups.value.lowStock.map(e => e.item).filter(item => !unchecked.value.includes(item.id)));

/** 服务端支持采购时，库存不足的物品改为加入采购清单（v3.2.24）。 */
const purchase = derived.purchaseEnabled;
const inPurchase = (id: string) => derived.pendingItems.value.has(id);
const restock = computed(() =>
  restockCandidates(
    groups.value.lowStock.map(e => e.item),
    store.purchases.value
  ).filter(item => !unchecked.value.includes(item.id))
);
const addToPurchase = () => void addRestock(restock.value);

const toggle = (id: string) => {
  unchecked.value = unchecked.value.includes(id) ? unchecked.value.filter(v => v !== id) : [...unchecked.value, id];
};

const step = (id: string, quantity: number, delta: number) =>
  void run(() => store.updateItem(id, { quantity: Math.max(0, Math.round((quantity + delta) * 100) / 100) }));

const returned = (id: string) => void run(() => store.updateItem(id, { status: "stored" }), "已标记为归还");

const makeShoppingList = async () => {
  const today = todayString();
  const list = shoppingList(shopping.value, today);
  try {
    const result = await inventory.createTodo({
      itemId: shopping.value.map(item => item.id).sort().join(",").slice(0, 400),
      kind: "shopping",
      date: today,
      title: list.title,
      content: list.content
    });
    toast(result.created ? `已生成购物清单（${shopping.value.length} 项）` : "今天已经生成过同样的购物清单", "ok", {
      label: "打开便签",
      run: () => void openStickyNote(result.taskId)
    });
  } catch (error) {
    toast(errorText(error), "error");
  }
};
</script>
