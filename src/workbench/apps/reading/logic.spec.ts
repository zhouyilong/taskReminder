import { describe, expect, it } from "vitest";
import {
  CATEGORY_LABELS,
  STATUS_LABELS,
  addDays,
  coverTone,
  defaultPlanTitle,
  defaultRange,
  diffDays,
  formatClock,
  formatMinutes,
  heatLevel,
  lastPage,
  monthGrid,
  nextRange,
  paceText,
  percent,
  planProgress,
  streakOf,
  timerMinutes,
  yearStats
} from "./logic";
import progressCases from "./testdata/progress-cases.json";
import type { BookStatus, PlanPeriod, ReadingBook, ReadingLog, ReadingPlan, ReadingPlanBook } from "./types";

const log = (readOn: string, minutes: number, extra: Partial<ReadingLog> = {}): ReadingLog => ({
  id: `${readOn}-${minutes}-${Math.random()}`,
  bookId: null,
  bookTitle: "",
  readOn,
  minutes,
  pageTo: null,
  note: "",
  together: false,
  recordedBy: "u1",
  recordedByName: "妈妈",
  createdAt: `${readOn}T12:00:00.000Z`,
  ...extra
});

const book = (id: string, status: ReadingBook["status"] = "want", extra: Partial<ReadingBook> = {}): ReadingBook => ({
  id,
  title: `书${id}`,
  author: "",
  totalPages: null,
  category: "children",
  status,
  startedOn: null,
  finishedOn: null,
  rating: null,
  review: "",
  cover: null,
  createdBy: "u1",
  createdAt: "",
  updatedAt: "",
  ...extra
});

const plan = (extra: Partial<ReadingPlan> = {}): ReadingPlan => ({
  id: "p1",
  title: "12 月阅读计划",
  period: "month",
  startDate: "2026-12-01",
  endDate: "2026-12-31",
  dailyMinutes: null,
  weeklyDays: null,
  books: [],
  note: "",
  createdBy: "u1",
  createdByName: "妈妈",
  createdAt: "",
  updatedAt: "",
  ...extra
});

describe("日期", () => {
  it("加减天数与相差天数跨月", () => {
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(addDays("2026-03-01", -1)).toBe("2026-02-28");
    expect(diffDays("2026-12-01", "2026-12-31")).toBe(30);
  });

  it("周期默认起止：周一到周日、整月、30 天", () => {
    expect(defaultRange("week", "2026-12-12")).toEqual({ start: "2026-12-07", end: "2026-12-13" });
    expect(defaultRange("week", "2026-12-07")).toEqual({ start: "2026-12-07", end: "2026-12-13" });
    expect(defaultRange("week", "2026-12-13")).toEqual({ start: "2026-12-07", end: "2026-12-13" });
    expect(defaultRange("month", "2027-02-10")).toEqual({ start: "2027-02-01", end: "2027-02-28" });
    expect(defaultRange("custom", "2026-12-12")).toEqual({ start: "2026-12-12", end: "2027-01-10" });
  });

  it("下一期顺延", () => {
    expect(nextRange({ period: "month", startDate: "2026-12-01", endDate: "2026-12-31" })).toEqual({
      start: "2027-01-01",
      end: "2027-01-31"
    });
    expect(nextRange({ period: "week", startDate: "2026-12-07", endDate: "2026-12-13" })).toEqual({
      start: "2026-12-14",
      end: "2026-12-20"
    });
    expect(nextRange({ period: "custom", startDate: "2026-07-01", endDate: "2026-08-31" })).toEqual({
      start: "2026-09-01",
      end: "2026-11-01"
    });
  });

  it("默认计划名", () => {
    expect(defaultPlanTitle("month", "2026-12-01", "2026-12-31")).toBe("12 月阅读计划");
    expect(defaultPlanTitle("week", "2026-12-07", "2026-12-13")).toBe("12/7–12/13 周计划");
  });
});

describe("连续天数与月历", () => {
  it("今天没读时算到昨天为止", () => {
    const logs = [log("2026-12-09", 10), log("2026-12-10", 20), log("2026-12-11", 5)];
    expect(streakOf(logs, "2026-12-12")).toEqual({ days: 3, readToday: false });
    expect(streakOf([...logs, log("2026-12-12", 10)], "2026-12-12")).toEqual({ days: 4, readToday: true });
    expect(streakOf(logs, "2026-12-13")).toEqual({ days: 0, readToday: false });
  });

  it("深浅等级", () => {
    expect([0, 1, 14, 15, 29, 30, 59, 60].map(heatLevel)).toEqual([0, 1, 1, 2, 2, 3, 3, 4]);
  });

  it("月历从周一开始、整周补齐，同一天多条累加", () => {
    const weeks = monthGrid(2026, 12, [log("2026-12-12", 10), log("2026-12-12", 25)]);
    expect(weeks[0][0].date).toBe("2026-11-30");
    expect(weeks[0][1]).toMatchObject({ date: "2026-12-01", inMonth: true });
    expect(weeks.every(week => week.length === 7)).toBe(true);
    const lastWeek = weeks[weeks.length - 1];
    expect(lastWeek[lastWeek.length - 1].date).toBe("2027-01-03");
    const cell = weeks.flat().find(item => item.date === "2026-12-12")!;
    expect(cell).toMatchObject({ minutes: 35, level: 3 });
  });

  it("年度统计", () => {
    const stats = yearStats(
      [log("2026-01-02", 30), log("2026-01-02", 10), log("2026-03-05", 20), log("2025-12-31", 99)],
      [book("a", "finished", { finishedOn: "2026-03-05" }), book("b", "finished", { finishedOn: "2025-10-01" })],
      2026
    );
    expect(stats.minutes).toBe(60);
    expect(stats.days).toBe(2);
    expect(stats.months[0]).toEqual({ month: 1, minutes: 40, days: 1 });
    expect(stats.finished.map(item => item.id)).toEqual(["a"]);
  });
});

describe("计划进度", () => {
  it("每日时长：只按已过去的天数比较，今天读的可以抵消", () => {
    const p = plan({ dailyMinutes: 20 });
    // 12 日：已过去 11 天，应读 220 分钟。
    const logs = Array.from({ length: 10 }, (_, i) => log(addDays("2026-12-01", i), 20));
    let progress = planProgress(p, logs, [], "2026-12-12");
    expect(progress).toMatchObject({ phase: "active", totalDays: 31, pastDays: 11, remainingDays: 20, minutes: 200 });
    expect(progress.targetMinutes).toBe(620);
    expect(progress.behindDays).toBe(1);
    expect(paceText(progress)).toBe("落后 1 天");
    progress = planProgress(p, [...logs, log("2026-12-12", 20)], [], "2026-12-12");
    expect(paceText(progress)).toBe("按计划进行");
    progress = planProgress(p, [...logs, log("2026-12-12", 60)], [], "2026-12-12");
    expect(progress.aheadDays).toBe(2);
    expect(paceText(progress)).toBe("超前 2 天");
  });

  it("每周天数按周折算应读天数", () => {
    const p = plan({ period: "week", startDate: "2026-12-07", endDate: "2026-12-13", weeklyDays: 5 });
    const progress = planProgress(p, [log("2026-12-07", 10), log("2026-12-08", 10)], [], "2026-12-11");
    expect(progress.targetDays).toBe(5);
    // 已过去 4 天，应读 floor(4 × 5 / 7) = 2 天。
    expect(progress.behindDays).toBe(0);
    expect(planProgress(p, [log("2026-12-07", 10)], [], "2026-12-12").behindDays).toBe(2);
  });

  it("书目：按时间占比与目标日期判断落后，不在书架上的书忽略", () => {
    const books = [book("a", "finished"), book("b"), book("c")];
    const p = plan({ books: [{ bookId: "a" }, { bookId: "b", due: "2026-12-10" }, { bookId: "c" }, { bookId: "gone" }] });
    const progress = planProgress(p, [], books, "2026-12-12");
    expect(progress).toMatchObject({ booksDone: 1, booksTotal: 3 });
    expect(progress.behindBooks).toBe(1);
    expect(paceText(progress)).toBe("落后 1 本");
  });

  it("结束后判断是否达成；未开始显示倒数", () => {
    const p = plan({ dailyMinutes: 10, books: [{ bookId: "a" }] });
    const logs = Array.from({ length: 31 }, (_, i) => log(addDays("2026-12-01", i), 10));
    expect(planProgress(p, logs, [book("a", "finished")], "2027-01-05").achieved).toBe(true);
    expect(planProgress(p, logs, [book("a")], "2027-01-05").achieved).toBe(false);
    expect(paceText(planProgress(p, [], [], "2026-11-28"))).toBe("3 天后开始");
    expect(planProgress(plan(), [], [], "2027-01-05").achieved).toBe(false);
  });
});

describe("其他", () => {
  it("百分比与时长", () => {
    expect(percent(50, 200)).toBe(25);
    expect(percent(300, 200)).toBe(100);
    expect(percent(1, null)).toBe(0);
    expect(formatMinutes(45)).toBe("45 分钟");
    expect(formatMinutes(125)).toBe("2 小时 5 分钟");
    expect(formatMinutes(120)).toBe("2 小时");
    expect(formatClock(65_000)).toBe("01:05");
    expect(formatClock(3_725_000)).toBe("1:02:05");
  });

  it("计时分钟向上取整、至少 1 分钟", () => {
    expect(timerMinutes(1_000)).toBe(1);
    expect(timerMinutes(60_000)).toBe(1);
    expect(timerMinutes(61_000)).toBe(2);
    expect(timerMinutes(99 * 3_600_000)).toBe(600);
  });

  it("封面色稳定，最近页码取最新记录", () => {
    expect(coverTone("小王子")).toBe(coverTone("小王子"));
    const b = book("a", "reading", { totalPages: 100 });
    const logs = [
      log("2026-12-10", 10, { bookId: "a", pageTo: 40 }),
      log("2026-12-11", 10, { bookId: "a", pageTo: 55 }),
      log("2026-12-12", 10, { bookId: "a" })
    ];
    expect(lastPage(b, logs)).toBe(55);
  });
});

// v3.2.15：与 src-tauri/src/local_api/reading_query.rs 共用的用例（本地接口的计划进度、连续天数与默认周期）。
describe("progress-cases.json", () => {
  it("分类与状态名称一致", () => {
    expect(progressCases.labels.categories).toEqual(CATEGORY_LABELS);
    expect(progressCases.labels.statuses).toEqual(STATUS_LABELS);
  });

  it("连续天数", () => {
    for (const item of progressCases.streak) {
      expect(streakOf(item.days.map(day => log(day, 10)), item.today), item.name).toEqual(item.expect);
    }
  });

  it("默认周期与名称", () => {
    for (const item of progressCases.ranges) {
      const range = defaultRange(item.period as PlanPeriod, item.today);
      expect({ ...range, title: defaultPlanTitle(item.period as PlanPeriod, range.start, range.end) }).toEqual(item.expect);
    }
  });

  it("计划进度", () => {
    for (const item of progressCases.plans) {
      const p = plan({ ...item.plan, period: item.plan.period as PlanPeriod, books: item.plan.books as ReadingPlanBook[] });
      const books = item.books.map(([id, status]) => book(id, status as BookStatus));
      const logs = item.logs.map(([day, minutes]) => log(day as string, minutes as number));
      const progress = planProgress(p, logs, books, item.today);
      expect({ ...progress, pace: paceText(progress) }, item.name).toEqual(item.expect);
    }
  });
});
