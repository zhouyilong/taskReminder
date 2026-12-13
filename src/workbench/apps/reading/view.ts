// 阅读成长的界面状态（v3.2.14）：当前页签、弹窗、计时器与提示；由快照派生的统计。
import { computed, reactive } from "vue";
import { appStorage } from "../../sdk";
import { addDays, minutesBetween, daysBetween, planProgress, streakOf, timerMinutes } from "./logic";
import { errorText, openReader, snapshot, state, today } from "./store";
import type { ReadingBook, ReadingLog, ReadingPlan } from "./types";

export type Tab = "overview" | "plans" | "shelf" | "logs" | "stats" | "people";

export const TABS: Array<{ key: Tab; label: string }> = [
  { key: "overview", label: "概览" },
  { key: "plans", label: "计划" },
  { key: "shelf", label: "书架" },
  { key: "logs", label: "记录" },
  { key: "stats", label: "统计" },
  { key: "people", label: "管理人" }
];

const storage = appStorage("reading");

interface TimerState {
  readerId: string;
  /** 本段开始的时间（毫秒）；暂停时为 0。 */
  startedAt: number;
  /** 之前各段累计的毫秒。 */
  accumulated: number;
}

export const ui = reactive({
  tab: storage.get<Tab>("tab", "overview"),
  toast: null as null | { text: string; tone: "ok" | "error" | "celebrate" },
  log: { open: false, log: null as ReadingLog | null, bookId: "" as string, minutes: 0 },
  book: { open: false, book: null as ReadingBook | null, status: "want" as ReadingBook["status"] },
  plan: { open: false, plan: null as ReadingPlan | null, next: false },
  reader: { open: false },
  reminder: { open: false, plan: null as ReadingPlan | null },
  confirm: { open: false, title: "", message: "", danger: true, resolve: null as null | ((ok: boolean) => void) },
  /** 计时阅读：存在本机，关闭窗口后再打开继续计时。 */
  timer: storage.get<TimerState | null>("timer", null)
});

export const setTab = (tab: Tab) => {
  ui.tab = tab;
  storage.set("tab", tab);
};

let toastTimer: ReturnType<typeof setTimeout> | null = null;
export const toast = (text: string, tone: "ok" | "error" | "celebrate" = "ok") => {
  ui.toast = { text, tone };
  if (toastTimer) clearTimeout(toastTimer);
  toastTimer = setTimeout(() => (ui.toast = null), tone === "celebrate" ? 4200 : 2600);
};

/** 执行写操作：成功提示 `okText`，失败提示错误。返回是否成功。 */
export const run = async (task: () => Promise<unknown>, okText?: string) => {
  try {
    await task();
    if (okText) toast(okText);
    return true;
  } catch (error) {
    toast(errorText(error), "error");
    return false;
  }
};

/** 确认框（子应用可能在独立窗口里运行，不依赖主窗口的全局弹窗）。 */
export const askConfirm = (title: string, message: string, danger = true) =>
  new Promise<boolean>(resolve => {
    ui.confirm.resolve?.(false);
    ui.confirm = { open: true, title, message, danger, resolve };
  });

export const answerConfirm = (ok: boolean) => {
  const resolve = ui.confirm.resolve;
  ui.confirm = { open: false, title: "", message: "", danger: true, resolve: null };
  resolve?.(ok);
};

// ---------- 计时 ----------

const saveTimer = () => storage.set("timer", ui.timer);

export const timerElapsed = (now: number) =>
  ui.timer ? ui.timer.accumulated + (ui.timer.startedAt ? now - ui.timer.startedAt : 0) : 0;

export const startTimer = () => {
  ui.timer = { readerId: state.currentId, startedAt: Date.now(), accumulated: 0 };
  saveTimer();
};

export const toggleTimer = () => {
  if (!ui.timer) return;
  if (ui.timer.startedAt) {
    ui.timer = { ...ui.timer, accumulated: timerElapsed(Date.now()), startedAt: 0 };
  } else {
    ui.timer = { ...ui.timer, startedAt: Date.now() };
  }
  saveTimer();
};

export const cancelTimer = () => {
  ui.timer = null;
  saveTimer();
};

/** 结束计时并打开打卡表单（分钟数带入，记到开始计时时的读者名下）。 */
export const finishTimer = async () => {
  if (!ui.timer) return;
  const minutes = timerMinutes(timerElapsed(Date.now()));
  const readerId = ui.timer.readerId;
  ui.timer = null;
  saveTimer();
  if (readerId && readerId !== state.currentId && state.readers.some(reader => reader.id === readerId)) {
    await openReader(readerId);
  }
  openLog({ minutes });
};

// ---------- 弹窗 ----------

export const openLog = (options: { log?: ReadingLog | null; bookId?: string; minutes?: number } = {}) => {
  ui.log = { open: true, log: options.log ?? null, bookId: options.bookId ?? "", minutes: options.minutes ?? 0 };
};

export const openBook = (book: ReadingBook | null = null, status: ReadingBook["status"] = "want") => {
  ui.book = { open: true, book, status };
};

export const openPlan = (plan: ReadingPlan | null = null, next = false) => {
  ui.plan = { open: true, plan, next };
};

// ---------- 派生 ----------

export const derived = {
  books: computed(() => snapshot.value?.books ?? []),
  logs: computed(() => snapshot.value?.logs ?? []),
  plans: computed(() => snapshot.value?.plans ?? []),
  bookById: computed(() => new Map((snapshot.value?.books ?? []).map(book => [book.id, book]))),
  streak: computed(() => streakOf(snapshot.value?.logs ?? [], today())),
  todayMinutes: computed(() => minutesBetween(snapshot.value?.logs ?? [], today(), today())),
  monthStats: computed(() => {
    const t = today();
    const from = `${t.slice(0, 7)}-01`;
    const logs = snapshot.value?.logs ?? [];
    return { minutes: minutesBetween(logs, from, t), days: daysBetween(logs, from, t) };
  }),
  yearFinished: computed(() => {
    const year = today().slice(0, 4);
    return (snapshot.value?.books ?? []).filter(b => b.status === "finished" && b.finishedOn?.startsWith(year)).length;
  }),
  last7: computed(() => {
    const t = today();
    return minutesBetween(snapshot.value?.logs ?? [], addDays(t, -6), t);
  }),
  /** 进行中与未开始的计划（按结束日期），以及已结束的计划。 */
  activePlans: computed(() =>
    (snapshot.value?.plans ?? [])
      .filter(plan => plan.endDate >= today())
      .sort((a, b) => a.startDate.localeCompare(b.startDate) || a.endDate.localeCompare(b.endDate))
  ),
  endedPlans: computed(() => (snapshot.value?.plans ?? []).filter(plan => plan.endDate < today()))
};

export const progressOf = (plan: ReadingPlan) =>
  planProgress(plan, derived.logs.value, derived.books.value, today());
