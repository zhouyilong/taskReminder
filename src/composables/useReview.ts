// 今日回顾 / 每周回顾（v3.2.2，模块级单例）：判断是否弹出、整理卡片数据与记下“已看过”。
import { ref, shallowRef } from "vue";
import { api } from "../api";
import { addDays, dateKey } from "../format";
import { buildReview, isReviewEmpty, pendingReview, planRange, reviewTitle, type ReviewData, type ReviewRequest } from "../review";
import { weekStart } from "../stats";
import type { ReviewStatus } from "../types";
import { useAppData } from "./useAppData";

const open = ref(false);
const request = shallowRef<ReviewRequest | null>(null);
const data = shallowRef<ReviewData | null>(null);
const title = ref("");
const reviewStatus = shallowRef<ReviewStatus | null>(null);
let checking = false;

const loadStatus = async () => {
  reviewStatus.value = await api.getReviewStatus();
  return reviewStatus.value;
};

const build = async (next: ReviewRequest) => {
  const { tasks, completedTasks, recurringTasks, reminderRecords, timeSessions } = useAppData();
  const now = new Date();
  let previews: Awaited<ReturnType<typeof api.previewRecurringTriggers>> = [];
  try {
    previews = await api.previewRecurringTriggers(`${planRange(next).endKey}T23:59:59`);
  } catch (error) {
    console.error("[review] 读取循环提醒预估失败", error);
  }
  return buildReview(next, {
    now,
    tasks: tasks.value,
    completedTasks: completedTasks.value,
    recurringTasks: recurringTasks.value,
    records: reminderRecords.value,
    sessions: timeSessions.value,
    previews,
  });
};

/** 记下看过的回顾；周回顾同时记下昨天，免得同一天再弹昨日回顾。 */
const markShown = async (shown: ReviewRequest) => {
  try {
    if (shown.scope === "week") {
      await api.markReviewShown("day", dateKey(addDays(new Date(), -1)));
    }
    reviewStatus.value = await api.markReviewShown(shown.scope, shown.key);
  } catch (error) {
    console.error("[review] 记录已看过的回顾失败", error);
  }
};

const show = async (next: ReviewRequest) => {
  data.value = await build(next);
  request.value = next;
  title.value = reviewTitle(next, new Date());
  open.value = true;
};

/** 启动、主窗口获得焦点或下班时间到点时调用：有该弹的回顾且有内容就弹出。没有内容的直接记为看过。 */
const maybeShowReview = async () => {
  if (open.value || checking) return;
  checking = true;
  try {
    const status = await loadStatus();
    const next = pendingReview(status, new Date());
    if (!next) return;
    const review = await build(next);
    if (isReviewEmpty(review)) {
      await markShown(next);
      return;
    }
    data.value = review;
    request.value = next;
    title.value = reviewTitle(next, new Date());
    open.value = true;
  } catch (error) {
    console.error("[review] 判断是否弹出回顾失败", error);
  } finally {
    checking = false;
  }
};

/** 手动打开今天或本周的回顾（不影响自动弹出的记录）。 */
const openReview = (scope: "day" | "week") =>
  show({ scope, key: scope === "week" ? dateKey(weekStart(new Date())) : dateKey(new Date()) });

const closeReview = async () => {
  open.value = false;
  if (request.value) {
    await markShown(request.value);
  }
};

const saveReviewPrefs = async (prefs: ReviewStatus["prefs"]) => {
  reviewStatus.value = await api.saveReviewPrefs(prefs);
};

export const useReview = () => ({
  open,
  request,
  data,
  title,
  reviewStatus,
  loadStatus,
  maybeShowReview,
  openReview,
  closeReview,
  saveReviewPrefs,
});
