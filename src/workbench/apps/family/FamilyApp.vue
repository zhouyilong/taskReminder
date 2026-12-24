<template>
  <div class="fam-root">
    <!-- 本地模式 / 服务端不支持 / 连不上 / 没有家庭 -->
    <div v-if="phase !== 'ready'" class="fam-gate">
      <span class="fam-hero"><Ico :d="ICONS.people" :size="30" /></span>
      <h1 v-if="phase === 'loading'" class="fam-title">正在加载…</h1>
      <template v-else-if="phase === 'local'">
        <h1 class="fam-title">家庭日历需要云端模式</h1>
        <p class="fam-faint">家里的日程和待办保存在云端服务器上，全家共用一份。登录云端账号后即可使用，本地模式下的待办不受影响。</p>
      </template>
      <template v-else-if="phase === 'unsupported'">
        <h1 class="fam-title">当前服务端不支持家庭日历</h1>
        <p class="fam-faint">请联系管理员把云端服务升级到 3.2.27 或更新的版本，并确认没有关闭这项功能。</p>
        <button type="button" class="button secondary" @click="retry">重新检查</button>
      </template>
      <template v-else-if="phase === 'unreachable'">
        <h1 class="fam-title">连不上服务器</h1>
        <p class="fam-faint">这台电脑上还没有家庭日历的内容，连上后会自动加载。</p>
        <button type="button" class="button secondary" @click="retry">重试</button>
      </template>
      <template v-else>
        <h1 class="fam-title">和家人共用一份日历</h1>
        <p class="fam-faint">谁都能加、能改，到点提醒相关的人；一个人做完，其他人的提醒自动消失。家庭与“物品管理”共用。</p>
        <InviteCards />
        <form class="fam-row fam-create" @submit.prevent="create">
          <input v-model="familyName" class="input" maxlength="20" aria-label="家庭名称" />
          <button type="submit" class="button" :disabled="creating || !familyName.trim() || readonly">创建家庭</button>
        </form>
      </template>
    </div>

    <div v-else class="fam-layout">
      <aside class="fam-rail" aria-label="家庭日历">
        <select v-if="boards.length > 1" class="input fam-space" aria-label="切换家庭" :value="board?.spaceId" @change="switchSpace(($event.target as HTMLSelectElement).value)">
          <option v-for="item in boards" :key="item.spaceId" :value="item.spaceId">{{ item.spaceName }}</option>
        </select>
        <nav class="fam-nav">
          <button v-for="page in PAGES" :key="page.key" type="button" class="fam-nav-item" :class="{ 'is-active': ui.page === page.key }" :aria-current="ui.page === page.key ? 'page' : undefined" @click="setPage(page.key)">
            <Ico :d="ICONS[page.key]" /><span>{{ page.label }}</span>
            <span v-if="page.key === 'todos' && due" class="fam-count" :title="`${due} 条到期或逾期`">{{ due }}</span>
          </button>
        </nav>
        <template v-if="ui.page === 'calendar' || ui.page === 'todos'">
          <span class="fam-rail-title">只看某个人的</span>
          <div class="fam-filter">
            <button v-for="person in active" :key="person.id" type="button" class="fam-nav-item" :class="{ 'is-active': ui.person === person.id }" :aria-pressed="ui.person === person.id" @click="ui.person = ui.person === person.id ? '' : person.id">
              <span aria-hidden="true" class="fam-avatar" :class="`tone-${person.color}`">{{ person.name.slice(0, 1) }}</span><span>{{ person.id === board?.me ? "我" : person.name }}</span>
            </button>
          </div>
        </template>
        <span class="fam-spacer"></span>
        <InviteCards />
        <button type="button" class="fam-nav-item" :disabled="readonly" @click="ui.trash = true"><Ico :d="ICONS.trash" /><span>最近删除</span></button>
      </aside>

      <main class="fam-main">
        <div v-if="readonly" class="fam-offline" role="status">
          <Ico :d="ICONS.offline" />
          <span>离线，只能查看。提醒照常，连上后自动刷新。</span>
          <button type="button" class="button secondary fam-sm" @click="retry">立即重试</button>
        </div>
        <CalendarPane v-if="ui.page === 'calendar'" :key="board?.spaceId" />
        <TodoPane v-else-if="ui.page === 'todos'" :key="board?.spaceId" />
        <ActivityPane v-else-if="ui.page === 'activity'" />
        <PeoplePane v-else />
      </main>
    </div>

    <EntryModal />
    <QuickEditModal />
    <RemoveModal />
    <TrashModal />
    <Modal :open="ui.confirm.open" :title="ui.confirm.title" @close="answerConfirm(false)" @confirm="answerConfirm(true)"><p class="fam-confirm">{{ ui.confirm.message }}</p></Modal>

    <div v-if="ui.toast" class="fam-toast" :class="`is-${ui.toast.tone}`" role="status">
      <span>{{ ui.toast.text }}</span>
      <button v-if="ui.toast.action" type="button" class="fam-link" @click="runToast">{{ ui.toast.action.label }}</button>
    </div>
  </div>
</template>

<script setup lang="ts">
// 家庭日历（v3.2.27）：全家共用的日程与待办。只在云端模式可用；离线时显示本机镜像，不能修改。
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import Modal from "../../../components/Modal.vue";
import { useOpenTarget } from "../../sdk";
import "./family.css";
import EntryModal from "./components/EntryModal.vue";
import Ico from "./components/Ico.vue";
import InviteCards from "./components/InviteCards.vue";
import QuickEditModal from "./components/QuickEditModal.vue";
import RemoveModal from "./components/RemoveModal.vue";
import TrashModal from "./components/TrashModal.vue";
import { ICONS } from "./icons";
import { addDays, daysBetween, isActive, ONCE } from "./logic";
import ActivityPane from "./panes/ActivityPane.vue";
import CalendarPane from "./panes/CalendarPane.vue";
import PeoplePane from "./panes/PeoplePane.vue";
import TodoPane from "./panes/TodoPane.vue";
import { board, boards, createFamily, dispose, entryOf, init, onDayChanged, openSpace, phase, readonly, retry as refresh, today, todos } from "./store";
import { answerConfirm, closeToast, onFocus, openEntry, openNew, PAGES, run, setPage, ui } from "./view";

const active = computed(() => (board.value?.people ?? []).filter(isActive));
const due = computed(() => todos.value.filter(row => row.overdue || row.date === today.value).length);

const switchSpace = (id: string) => {
  ui.person = "";
  openSpace(id);
};
const retry = () => void run(async () => (await refresh(), true));

const familyName = ref("我家");
const creating = ref(false);
const create = async () => {
  creating.value = true;
  if (await run(async () => (await createFamily(familyName.value.trim()), true), "家庭已创建，现在可以邀请家人了")) setPage("people");
  creating.value = false;
};

const runToast = () => {
  const action = ui.toast?.action;
  closeToast();
  action?.run();
};

// 筛选的人退出或被移除后取消筛选。
watch(active, people => {
  if (ui.person && !people.some(person => person.id === ui.person)) ui.person = "";
});
watch(today, onDayChanged);

// 从“今天”、日历、便签或提醒打开：切到对应家庭、页面与内容。
useOpenTarget(
  "family",
  () => phase.value === "ready",
  target => {
    if (target.spaceId && boards.value.some(item => item.spaceId === target.spaceId)) openSpace(target.spaceId);
    ui.person = "";
    setPage(target.page);
    if (target.date) ui.selected = target.date;
    if (target.add) return openNew(target.page === "todos" ? "todo" : "event", target.date);
    const entry = target.entryId ? entryOf(target.entryId) : undefined;
    if (!entry) return;
    const occurrence = target.occurrence ?? (entry.rule ? (entry.startDate ?? ONCE) : ONCE);
    const start = occurrence === ONCE ? entry.startDate : occurrence;
    const span = entry.startDate && entry.endDate ? daysBetween(entry.startDate, entry.endDate) : 0;
    openEntry({ entry, occurrence, startDate: start, endDate: start ? addDays(start, span) : null });
  }
);

onMounted(() => {
  void run(async () => (await init(), true));
  window.addEventListener("focus", onFocus);
});
onBeforeUnmount(() => {
  dispose();
  window.removeEventListener("focus", onFocus);
});
</script>
