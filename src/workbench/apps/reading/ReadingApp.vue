<template>
  <div class="rd-root">
    <!-- 本地模式 / 服务端不支持 / 加载失败 -->
    <div v-if="state.phase !== 'ready'" class="rd-gate">
      <span class="rd-hero"><Ico :d="ICONS.book" :size="30" /></span>
      <template v-if="state.phase === 'loading'">
        <h1 class="rd-title">正在加载…</h1>
      </template>
      <template v-else-if="state.phase === 'local'">
        <h1 class="rd-title">阅读成长需要云端模式</h1>
        <p class="rd-faint">读书计划与阅读记录保存在云端服务器上，可以和家人一起为孩子做计划、帮他打卡。登录云端账号后即可使用，本地模式下的待办数据不受影响。</p>
      </template>
      <template v-else-if="state.phase === 'unsupported'">
        <h1 class="rd-title">当前服务端版本不支持阅读成长</h1>
        <p class="rd-faint">请联系管理员把云端服务升级到 3.2.14 或更新的版本。</p>
      </template>
      <template v-else>
        <h1 class="rd-title">加载失败</h1>
        <p class="rd-faint">{{ state.error }}</p>
        <button type="button" class="button" @click="init()">重试</button>
      </template>
    </div>

    <div v-else class="rd-layout">
      <!-- 左栏：读者 -->
      <aside class="rd-rail" aria-label="读者">
        <span class="rd-rail-title rd-faint">读者</span>
        <nav class="rd-readers">
          <button
            v-for="reader in state.readers"
            :key="reader.id"
            type="button"
            class="rd-reader"
            :class="{ 'is-active': reader.id === state.currentId }"
            @click="openReader(reader.id)"
          >
            <span class="rd-avatar" :class="`tone-${reader.color}`">{{ readerLabel(reader).slice(0, 1) }}</span>
            <span class="rd-reader-name">
              {{ readerLabel(reader) }}
              <span v-if="reader.myRole === 'manager'" class="rd-faint rd-reader-sub">
                {{ reader.kind === "self" ? "帮他制定" : "共同管理" }}
              </span>
            </span>
            <span v-if="reader.lastReadOn === todayDate" class="rd-read-today" title="今天读过">✓</span>
          </button>
        </nav>
        <button type="button" class="button ghost rd-add-reader" :disabled="readonly" @click="ui.reader.open = true">
          <Ico :d="ICONS.plus" :size="14" />添加读者
        </button>

        <div v-if="state.invites.length" class="rd-invites">
          <span class="rd-rail-title rd-faint">待处理（{{ state.invites.length }}）</span>
          <div v-for="invite in state.invites" :key="invite.id" class="rd-invite-card">
            <p v-if="invite.kind === 'plan_for'"><strong>{{ invite.fromName }}</strong> 想为你制定读书计划</p>
            <p v-else><strong>{{ invite.fromName }}</strong> 邀请你一起管理「{{ invite.readerName }}」的阅读</p>
            <div class="rd-invite-actions">
              <button type="button" class="button rd-sm" :disabled="readonly" @click="run(() => acceptInvite(invite.id), '已同意')">同意</button>
              <button type="button" class="button ghost rd-sm" :disabled="readonly" @click="run(() => declineInvite(invite.id), '已拒绝')">拒绝</button>
            </div>
          </div>
        </div>
        <div v-if="state.sent.length" class="rd-invites">
          <span class="rd-rail-title rd-faint">等待对方同意</span>
          <div v-for="invite in state.sent" :key="invite.id" class="rd-invite-card is-sent">
            <p>为 <strong>{{ invite.toName }}</strong> 制定计划</p>
            <button type="button" class="rd-link" :disabled="readonly" @click="run(() => cancelInvite(invite.id), '已撤回')">撤回</button>
          </div>
        </div>
      </aside>

      <!-- 主区 -->
      <main class="rd-main">
        <header v-if="current" class="rd-head">
          <span class="rd-avatar is-large" :class="`tone-${current.color}`">{{ readerLabel(current).slice(0, 1) }}</span>
          <div class="rd-head-title">
            <h1>{{ readerLabel(current) === "我" ? "我的阅读" : current.name }}</h1>
            <span class="rd-faint">
              <template v-if="age !== null">{{ age }} 岁 · </template>
              <template v-if="current.kind === 'managed'">代管读者</template>
              <template v-else-if="current.myRole === 'manager'">帮他制定计划</template>
              <template v-else>我自己</template>
            </span>
          </div>
          <span class="rd-streak" :class="{ 'is-cold': !derived.streak.value.days }" :title="streakHint">
            <Ico :d="ICONS.flame" :size="16" />连续 {{ derived.streak.value.days }} 天
          </span>
          <span class="rd-spacer"></span>
          <div v-if="ui.timer" class="rd-timer" role="timer" :aria-label="`计时 ${clock}`">
            <span class="rd-timer-clock">{{ clock }}</span>
            <button type="button" class="button ghost rd-icon-btn" :aria-label="ui.timer.startedAt ? '暂停' : '继续'" @click="toggleTimer">
              <Ico :d="ui.timer.startedAt ? ICONS.pause : ICONS.play" :size="14" />
            </button>
            <button type="button" class="button rd-sm" @click="finishTimer()">读完了</button>
            <button type="button" class="button ghost rd-sm" @click="cancelTimer">放弃</button>
          </div>
          <button v-else type="button" class="button secondary" :disabled="readonly" @click="startTimer">
            <Ico :d="ICONS.timer" :size="14" />计时阅读
          </button>
          <button type="button" class="button" :disabled="readonly" @click="openLog()">
            <Ico :d="ICONS.plus" :size="14" />记录阅读
          </button>
        </header>
        <p v-if="ui.timer && ui.timer.readerId !== state.currentId" class="rd-faint rd-timer-note">
          计时属于「{{ timerReaderName }}」，结束时会切回该读者记录。
        </p>

        <div v-if="readonly" class="rd-offline" role="status">
          <Ico :d="ICONS.offline" />
          <span>离线，只能查看{{ syncedText }}的数据，连上后自动刷新。</span>
          <button type="button" class="button secondary rd-sm" @click="init()">立即重试</button>
        </div>
        <p v-else-if="state.error" class="wba-status is-error">{{ state.error }}</p>

        <nav class="rd-tabs" role="tablist" aria-label="阅读成长">
          <button
            v-for="tab in TABS"
            :key="tab.key"
            type="button"
            role="tab"
            class="rd-tab"
            :class="{ 'is-active': ui.tab === tab.key }"
            :aria-selected="ui.tab === tab.key"
            @click="setTab(tab.key)"
          >
            {{ tab.label }}
            <span v-if="tab.key === 'people' && (snapshot?.invites.length ?? 0) > 0" class="rd-dot"></span>
          </button>
        </nav>

        <div class="rd-main-scroll">
          <div v-if="!snapshot" class="rd-empty"><p class="rd-faint">{{ state.syncing ? "正在加载…" : "没有数据" }}</p></div>
          <OverviewPane v-else-if="ui.tab === 'overview'" />
          <PlansPane v-else-if="ui.tab === 'plans'" />
          <ShelfPane v-else-if="ui.tab === 'shelf'" />
          <LogsPane v-else-if="ui.tab === 'logs'" />
          <StatsPane v-else-if="ui.tab === 'stats'" />
          <PeoplePane v-else />
        </div>
      </main>
    </div>

    <LogModal />
    <BookModal />
    <PlanModal />
    <ReaderModal />
    <ReminderModal />
    <Modal :open="ui.confirm.open" :title="ui.confirm.title" hide-footer @close="answerConfirm(false)">
      <p class="rd-confirm-text">{{ ui.confirm.message }}</p>
      <div class="rd-form-actions">
        <span class="rd-spacer"></span>
        <button type="button" class="button secondary" @click="answerConfirm(false)">取消</button>
        <button type="button" class="button" :class="{ 'is-danger': ui.confirm.danger }" @click="answerConfirm(true)">确定</button>
      </div>
    </Modal>

    <div v-if="ui.toast" class="rd-toast" :class="`is-${ui.toast.tone}`" role="status">{{ ui.toast.text }}</div>
  </div>
</template>

<script setup lang="ts">
// 阅读成长（v3.2.14）：读书计划（每周 / 每月 / 自定义）与每日打卡；可为孩子代管、和家人共同管理、为有账号的人制定计划。
// 只在云端模式可用，数据只存服务端。
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import Modal from "../../../components/Modal.vue";
import { useOpenTarget } from "../../sdk";
import "./reading.css";
import { ICONS } from "./icons";
import { ageOf, formatClock } from "./logic";
import {
  acceptInvite,
  cancelInvite,
  current,
  declineInvite,
  dispose,
  init,
  openReader,
  readerLabel,
  readonly,
  snapshot,
  state,
  today
} from "./store";
import {
  answerConfirm,
  cancelTimer,
  derived,
  finishTimer,
  openLog,
  run,
  setTab,
  startTimer,
  TABS,
  timerElapsed,
  toggleTimer,
  ui
} from "./view";
import Ico from "./components/Ico.vue";
import BookModal from "./components/BookModal.vue";
import LogModal from "./components/LogModal.vue";
import PlanModal from "./components/PlanModal.vue";
import ReaderModal from "./components/ReaderModal.vue";
import ReminderModal from "./components/ReminderModal.vue";
import LogsPane from "./panes/LogsPane.vue";
import OverviewPane from "./panes/OverviewPane.vue";
import PeoplePane from "./panes/PeoplePane.vue";
import PlansPane from "./panes/PlansPane.vue";
import ShelfPane from "./panes/ShelfPane.vue";
import StatsPane from "./panes/StatsPane.vue";

const todayDate = today();
const age = computed(() => (current.value?.kind === "managed" ? ageOf(current.value.birthYear, todayDate) : null));
const streakHint = computed(() =>
  derived.streak.value.readToday ? "今天已经读过了" : derived.streak.value.days ? "今天读一下就能接上" : "今天开始第一天吧"
);

const now = ref(Date.now());
let ticker: ReturnType<typeof setInterval> | null = null;
const clock = computed(() => formatClock(timerElapsed(now.value)));
const timerReaderName = computed(() => {
  const reader = state.readers.find(item => item.id === ui.timer?.readerId);
  return reader ? readerLabel(reader) : "其他读者";
});

const syncedText = computed(() => {
  if (!state.syncedAt) return "上次同步";
  const date = new Date(state.syncedAt);
  const pad = (n: number) => String(n).padStart(2, "0");
  return ` ${date.getMonth() + 1}/${date.getDate()} ${pad(date.getHours())}:${pad(date.getMinutes())} 同步`;
});

// 从“今天”页打开（v3.2.26）：切到那位读者与页签；读者已不存在时停在现在的页面。
useOpenTarget(
  "reading",
  () => state.phase === "ready",
  async target => {
    if (!state.readers.some(reader => reader.id === target.readerId)) return;
    setTab(target.tab);
    if (state.currentId !== target.readerId) await openReader(target.readerId);
  }
);

const onOnline = () => {
  if (state.phase === "ready" && !state.online) void init();
};

onMounted(() => {
  void init();
  ticker = setInterval(() => (now.value = Date.now()), 1000);
  window.addEventListener("online", onOnline);
  window.addEventListener("focus", onOnline);
});

onBeforeUnmount(() => {
  dispose();
  if (ticker) clearInterval(ticker);
  window.removeEventListener("online", onOnline);
  window.removeEventListener("focus", onOnline);
});
</script>
