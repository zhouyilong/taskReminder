<template>
  <div class="inv-pane">
    <div class="inv-pane-head">
      <h1 class="inv-title">概览</h1>
      <span class="inv-faint">{{ store.space.value?.name }}</span>
    </div>
    <div class="inv-stats">
      <div class="inv-stat">
        <span class="inv-faint">物品</span>
        <b>{{ store.items.value.length }}</b>
        <span class="inv-stat-sub is-ok">近 30 天新增 {{ recentCount }}</span>
      </div>
      <button v-if="derived.purchaseEnabled.value" type="button" class="inv-stat" @click="goto('purchases')">
        <span class="inv-faint">待采购</span>
        <b>{{ purchase.pending }}</b>
        <span class="inv-stat-sub">{{ derived.bought.value.length ? `${derived.bought.value.length} 项已买到，待入库` : `本月已花 ${moneyText(purchase.monthSpent)}` }}</span>
      </button>
      <div v-else class="inv-stat">
        <span class="inv-faint">位置</span>
        <b>{{ store.locations.value.length }}</b>
        <span class="inv-stat-sub">{{ rooms }} 个房间</span>
      </div>
      <button type="button" class="inv-stat is-warn" @click="goto('reminders')">
        <span class="inv-faint">需关注</span>
        <b>{{ derived.reminderCount.value }}</b>
        <span class="inv-stat-sub">{{ derived.reminders.value.expired.length }} 件已过期</span>
      </button>
      <div class="inv-stat">
        <span class="inv-faint">借出中</span>
        <b>{{ derived.reminders.value.lent.length }}</b>
        <span class="inv-stat-sub" :class="{ 'is-danger': overdue }">{{ overdue ? `${overdue} 件超期未还` : "都在约定时间内" }}</span>
      </div>
    </div>

    <div class="inv-overview-grid">
      <div class="inv-col">
        <section class="inv-section">
          <div class="inv-section-head">
            <h2>需关注</h2>
            <button type="button" class="inv-link" @click="goto('reminders')">全部提醒</button>
          </div>
          <ReminderRow v-for="entry in topAlerts" :key="`${entry.item.id}:${entry.kind}`" :entry="entry" />
          <p v-if="!topAlerts.length" class="inv-section-empty">没有需要处理的物品</p>
        </section>
        <section class="inv-section">
          <div class="inv-section-head">
            <h2>最近添加</h2>
            <button type="button" class="inv-link" @click="browse(null)">全部物品</button>
          </div>
          <div class="inv-recent">
            <button v-for="item in latest" :key="item.id" type="button" class="inv-recent-item" @click="openDetail(item.id)">
              <ItemCover :item="item" :icon-size="22" />
              <span>{{ item.name }}</span>
            </button>
          </div>
          <p v-if="!latest.length" class="inv-section-empty">还没有物品</p>
        </section>
      </div>
      <section class="inv-section">
        <div class="inv-section-head">
          <h2>最近动态</h2>
          <button type="button" class="inv-link" @click="goto('activity')">查看全部</button>
        </div>
        <ActivityRow v-for="entry in feed" :key="entry.id" :entry="entry" />
        <p v-if="!feed.length" class="inv-section-empty">{{ feedError || "还没有动态" }}</p>
      </section>
    </div>
  </div>
</template>

<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { daysBetween, sortItems, todayString } from "../logic";
import { moneyText, purchaseStats } from "../purchase";
import { errorText, useInventoryStore } from "../store";
import type { InventoryActivity } from "../types";
import { browse, derived, goto, openDetail } from "../view";
import ActivityRow from "../components/ActivityRow.vue";
import ItemCover from "../components/ItemCover.vue";
import ReminderRow from "../components/ReminderRow.vue";

const store = useInventoryStore();
const feed = ref<InventoryActivity[]>([]);
const feedError = ref("");
const today = todayString();

const recentCount = computed(() => store.items.value.filter(item => daysBetween(item.createdAt.slice(0, 10), today) <= 30).length);
const purchase = computed(() => purchaseStats(store.purchases.value, today));
const rooms = computed(() => store.locations.value.filter(l => !l.parentId).length);
const overdue = computed(() => derived.reminders.value.lent.filter(entry => (entry.days ?? 0) < 0).length);
const topAlerts = computed(() => {
  const groups = derived.reminders.value;
  return [...groups.expired, ...groups.lent.filter(e => (e.days ?? 0) < 0), ...groups.soon, ...groups.lowStock, ...groups.warranty].slice(0, 5);
});
const latest = computed(() => sortItems(store.items.value, "created").slice(0, 6));

const loadFeed = async () => {
  feedError.value = "";
  try {
    feed.value = (await store.activities()).items.slice(0, 8);
  } catch (error) {
    feed.value = [];
    feedError.value = store.readonly.value ? "离线时看不到动态" : errorText(error);
  }
};

watch(() => [store.space.value?.id, store.space.value?.seq], () => void loadFeed(), { immediate: true });
</script>
