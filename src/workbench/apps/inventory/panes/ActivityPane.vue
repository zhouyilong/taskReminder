<template>
  <div class="inv-pane">
    <div class="inv-pane-head">
      <h1 class="inv-title">动态</h1>
      <span class="inv-faint">谁在什么时候新增、移动、修改、删除了什么（保留一年）</span>
      <span class="inv-spacer"></span>
      <select v-if="derived.isFamily.value" v-model="actor" class="input inv-select" aria-label="按成员筛选">
        <option value="">全部成员</option>
        <option v-for="member in store.members.value" :key="member.userId" :value="member.userId">{{ ownerName(member.userId) }}</option>
      </select>
    </div>
    <section class="inv-section">
      <ActivityRow v-for="entry in entries" :key="entry.id" :entry="entry" />
      <p v-if="!entries.length && !loading" class="inv-section-empty">{{ error || "还没有动态" }}</p>
      <div v-if="hasMore" class="inv-load-more">
        <button type="button" class="button secondary inv-sm" :disabled="loading" @click="load(true)">{{ loading ? "加载中…" : "加载更早的" }}</button>
      </div>
    </section>
  </div>
</template>

<script setup lang="ts">
import { ref, watch } from "vue";
import { errorText, useInventoryStore } from "../store";
import type { InventoryActivity } from "../types";
import { derived, ownerName } from "../view";
import ActivityRow from "../components/ActivityRow.vue";

const store = useInventoryStore();
const entries = ref<InventoryActivity[]>([]);
const hasMore = ref(false);
const loading = ref(false);
const error = ref("");
const actor = ref("");

const load = async (more = false) => {
  loading.value = true;
  error.value = "";
  try {
    const page = await store.activities({
      before: more ? entries.value[entries.value.length - 1]?.id : undefined,
      actorId: actor.value || undefined
    });
    entries.value = more ? [...entries.value, ...page.items] : page.items;
    hasMore.value = page.hasMore;
  } catch (err) {
    if (!more) entries.value = [];
    error.value = store.readonly.value ? "离线时看不到动态" : errorText(err);
  } finally {
    loading.value = false;
  }
};

watch([actor, () => store.space.value?.id, () => store.space.value?.seq], () => void load(), { immediate: true });
</script>
