<template>
  <Modal :open="ui.sender.open" title="发到家庭待办" hide-footer size="form" @close="close">
    <form class="inv-form" @submit.prevent="save" @keydown.ctrl.enter.prevent="save">
      <p class="inv-send-lead">
        把 <strong>{{ purchaseNames(list) }}</strong> 合成一条待办发到“{{ store.space.value?.name }}”，家人都能看到，谁买到了勾掉就行。
      </p>
      <div class="form-grid">
        <span class="form-grid-label">哪天去买</span>
        <div class="form-grid-control">
          <input v-model="date" class="input inv-send-date" type="date" :min="todayString()" aria-label="哪天去买" />
          <template v-if="date">
            <DateTimeInput v-if="timed" v-model="time" type="time" label="时间" class="inv-send-time" />
            <label class="form-grid-check"><input v-model="timed" type="checkbox" />指定时间</label>
            <button type="button" class="button ghost inv-sm" @click="date = ''">清除日期</button>
          </template>
        </div>

        <span class="form-grid-label">谁去买</span>
        <div class="form-grid-control" role="group" aria-label="谁去买">
          <button
            v-for="member in store.members.value"
            :key="member.userId"
            type="button"
            class="chip inv-chip-btn"
            :class="{ 'is-primary': users.includes(member.userId) }"
            :aria-pressed="users.includes(member.userId)"
            @click="toggle(member.userId)"
          >
            {{ ownerName(member.userId) }}
          </button>
        </div>
      </div>
      <p class="inv-faint">{{ hint }}</p>
      <p class="inv-faint">勾完成后，这些东西会出现在采购页的“已买到，待入库”里，入库后才加到物品中。</p>
      <p v-if="error" class="wba-status is-error" role="alert">{{ error }}</p>
      <div class="inv-form-actions">
        <button type="button" class="button secondary" @click="close">取消</button>
        <button type="submit" class="button" :disabled="saving || !list.length">发送 {{ list.length }} 项 <span class="inv-kbd">{{ modKeyLabel }}+Enter</span></button>
      </div>
    </form>
  </Modal>
</template>

<script setup lang="ts">
// 采购发到家庭待办（v3.2.28）：多项合成一条清单，日期与谁去买可以改。
import { computed, ref, watch } from "vue";
import DateTimeInput from "../../../../components/DateTimeInput.vue";
import Modal from "../../../../components/Modal.vue";
import { newId, todayString } from "../logic";
import { defaultTodoDate, defaultTodoUsers, purchaseNames, sendableOf } from "../purchase";
import { errorText, useInventoryStore } from "../store";
import { openFamilyTodo, ownerName, toast, ui } from "../view";
import { modKeyLabel } from "../../../../platform";

const store = useInventoryStore();
const date = ref("");
const timed = ref(false);
const time = ref("18:00");
const users = ref<string[]>([]);
const saving = ref(false);
const error = ref("");
/** 打开时生成：失败后重试不会重复建待办。 */
let entryId = "";

/** 打开期间家人可能已经发送或买到，只留还能发的。 */
const list = computed(() => sendableOf(store.purchases.value).filter(p => ui.sender.ids.includes(p.id)));

const hint = computed(() => {
  const lead = users.value.length ? "" : "不选就是谁都可以买。";
  if (!date.value) return `${lead}没有日期，不提醒。`;
  return `${lead}会提醒：${users.value.length ? users.value.map(ownerName).join("、") : "全家"}`;
});

watch(
  () => ui.sender.open,
  open => {
    if (!open) return;
    entryId = newId();
    error.value = "";
    timed.value = false;
    time.value = "18:00";
    date.value = defaultTodoDate(list.value, todayString());
    users.value = defaultTodoUsers(list.value, store.members.value.map(m => m.userId));
  }
);

const close = () => {
  ui.sender.open = false;
};

const toggle = (id: string) => {
  users.value = users.value.includes(id) ? users.value.filter(v => v !== id) : [...users.value, id];
};

const save = async () => {
  if (saving.value || !list.value.length) return;
  saving.value = true;
  error.value = "";
  const id = entryId;
  try {
    const mutation = await store.sendPurchasesToFamily({
      id,
      ids: list.value.map(p => p.id),
      startDate: date.value || null,
      startTime: date.value && timed.value ? time.value : null,
      userIds: users.value
    });
    close();
    ui.purchaseSelection = [];
    toast(`已发到家庭待办（${mutation.purchases?.length ?? 0} 项）`, "ok", { label: "查看", run: () => openFamilyTodo(id) });
  } catch (err) {
    error.value = errorText(err);
  } finally {
    saving.value = false;
  }
};
</script>
