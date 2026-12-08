import { describe, expect, it } from "vitest";
import { buildReview, isReviewEmpty, pendingReview, planRange, reviewTitle, type ReviewInput } from "./review";
import type { ReviewStatus, Task } from "./types";

const status = (extra: Partial<ReviewStatus["prefs"]> = {}, state: Partial<ReviewStatus["state"]> = {}, workday = true): ReviewStatus => ({
  prefs: { onFirstOpen: true, weekly: true, offworkTime: "", workdaysOnly: true, ...extra },
  state: { daily: "", weekly: "", ...state },
  todayIsWorkday: workday,
  today: "2026-12-08",
});

// 2026-12-08 是周二。
const TUESDAY_MORNING = new Date(2026, 11, 8, 9, 0);
const TUESDAY_EVENING = new Date(2026, 11, 8, 18, 30);

describe("pendingReview", () => {
  it("先弹上周回顾", () => {
    expect(pendingReview(status(), TUESDAY_MORNING)).toEqual({ scope: "week", key: "2026-11-30" });
  });

  it("上周看过后，早上弹昨日回顾，看过后不再弹", () => {
    const seenWeek = { weekly: "2026-11-30" };
    expect(pendingReview(status({}, seenWeek), TUESDAY_MORNING)).toEqual({ scope: "day", key: "2026-12-07" });
    expect(pendingReview(status({}, { ...seenWeek, daily: "2026-12-07" }), TUESDAY_MORNING)).toBeNull();
    expect(pendingReview(status({ onFirstOpen: false, weekly: false }), TUESDAY_MORNING)).toBeNull();
  });

  it("过了下班时间弹今日回顾，看过今日的次日不再弹昨日回顾", () => {
    const seen = { weekly: "2026-11-30", daily: "2026-12-07" };
    const offwork = { offworkTime: "18:00" };
    expect(pendingReview(status(offwork, seen), TUESDAY_MORNING)).toBeNull();
    expect(pendingReview(status(offwork, seen), TUESDAY_EVENING)).toEqual({ scope: "day", key: "2026-12-08" });
    // 只在工作日：今天休息时不弹下班回顾。
    expect(pendingReview(status(offwork, seen, false), TUESDAY_EVENING)).toBeNull();
    expect(pendingReview(status({ ...offwork, workdaysOnly: false }, seen, false), TUESDAY_EVENING)).toEqual({
      scope: "day",
      key: "2026-12-08",
    });
    // 次日早上：今天（12-08）的已看过，不再弹昨日回顾。
    const nextMorning = new Date(2026, 11, 9, 9, 0);
    expect(pendingReview(status(offwork, { ...seen, daily: "2026-12-08" }), nextMorning)).toBeNull();
  });
});

describe("reviewTitle", () => {
  it("names recent reviews", () => {
    expect(reviewTitle({ scope: "day", key: "2026-12-08" }, TUESDAY_MORNING)).toBe("今日回顾");
    expect(reviewTitle({ scope: "day", key: "2026-12-07" }, TUESDAY_MORNING)).toBe("昨日回顾");
    expect(reviewTitle({ scope: "week", key: "2026-11-30" }, TUESDAY_MORNING)).toBe("上周回顾");
    expect(reviewTitle({ scope: "day", key: "2026-12-01" }, TUESDAY_MORNING)).toBe("12月1日 周二 回顾");
  });
});

const task = (id: string, extra: Partial<Task> = {}): Task => ({
  id,
  description: id,
  type: "ONE_TIME",
  status: "PENDING",
  createdAt: "2026-12-01T08:00:00",
  ...extra,
});

const input = (): ReviewInput => ({
  now: TUESDAY_MORNING,
  tasks: [
    task("逾期", { dueAt: "2026-12-06T18:00:00" }),
    task("今天", { reminderTime: "2026-12-08T15:00:00" }),
    task("明天", { dueAt: "2026-12-09T10:00:00" }),
    task("无时间"),
  ],
  completedTasks: [
    task("昨天完成", { status: "COMPLETED", completedAt: "2026-12-07T16:00:00", tags: ["工作"] }),
    task("前天完成", { status: "COMPLETED", completedAt: "2026-12-06T16:00:00" }),
  ],
  recurringTasks: [
    {
      id: "r-1",
      description: "喝水",
      type: "RECURRING",
      status: "PENDING",
      createdAt: "2026-12-01T08:00:00",
      intervalMinutes: 60,
      nextTrigger: "2026-12-08T10:00:00",
      isPaused: false,
    } as never,
  ],
  records: [
    { id: "rec-1", reminderId: "r-1", description: "喝水", type: "RECURRING", triggerTime: "2026-12-07T10:00:00", action: "COMPLETED" },
    { id: "rec-2", reminderId: "r-1", description: "喝水", type: "RECURRING", triggerTime: "2026-12-07T11:00:00", action: "SNOOZED" },
  ] as never,
  sessions: [
    {
      id: "s-1",
      taskId: "今天",
      description: "今天",
      kind: "POMODORO",
      startedAt: "2026-12-07T09:00:00",
      endedAt: "2026-12-07T09:25:00",
      durationSeconds: 1500,
      plannedSeconds: 1500,
      completed: true,
    },
  ],
  previews: [{ taskId: "r-1", times: ["2026-12-08T10:00:00", "2026-12-08T11:00:00", "2026-12-09T09:00:00", "2026-12-09T10:00:00"] }],
});

describe("buildReview", () => {
  it("summarizes a day: done, overdue, plan and focus", () => {
    const review = buildReview({ scope: "day", key: "2026-12-07" }, input());
    expect(review.completed.map(item => item.id)).toEqual(["昨天完成"]);
    expect(review.recurringDone).toBe(1);
    expect(review.reminderTotal).toBe(2);
    expect(review.handledRate).toBe(0.5);
    expect(review.overdue.map(item => item.id)).toEqual(["逾期"]);
    // 昨日回顾的“接下来”是今天：今天的待办与今天最早的一次循环提醒。
    expect(review.plan.map(item => [item.title, item.time])).toEqual([
      ["喝水", "2026-12-08T10:00:00"],
      ["今天", "2026-12-08T15:00:00"],
    ]);
    expect(review.planLabel).toBe("今天要做什么");
    expect(review.focusSeconds).toBe(1500);
    expect(review.pomodoros).toBe(1);
    expect(review.topFocus).toEqual([{ title: "今天", seconds: 1500 }]);
    expect(isReviewEmpty(review)).toBe(false);
  });

  it("summarizes a week with daily buckets and next week's plan", () => {
    const review = buildReview({ scope: "week", key: "2026-11-30" }, input());
    expect(review.start).toBe("2026-11-30");
    expect(review.end).toBe("2026-12-06");
    expect(review.completed.map(item => item.id)).toEqual(["前天完成"]);
    expect(review.buckets).toHaveLength(7);
    expect(review.plan.map(item => item.title)).toEqual(["喝水", "今天", "明天"]);
    expect(review.planLabel).toBe("下周要做什么");
    expect(planRange({ scope: "week", key: "2026-11-30" })).toEqual({ startKey: "2026-12-07", endKey: "2026-12-13" });
  });

  it("is empty when nothing happened", () => {
    const empty = buildReview(
      { scope: "day", key: "2026-12-07" },
      { now: TUESDAY_MORNING, tasks: [], completedTasks: [], recurringTasks: [], records: [], sessions: [], previews: [] }
    );
    expect(isReviewEmpty(empty)).toBe(true);
  });
});
