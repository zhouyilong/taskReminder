import { describe, expect, it } from "vitest";
import {
  focusSecondsByTask,
  focusTileValue,
  formatFocusDuration,
  formatTimer,
  liveElapsed,
  liveRemaining,
  rankByTask,
  summarizeFocus,
  timerProgress,
} from "./focus";
import type { FocusSnapshot, TimeSession } from "./types";

const session = (id: string, startedAt: string, minutes: number, extra: Partial<TimeSession> = {}): TimeSession => ({
  id,
  taskId: "t-1",
  description: "写周报",
  kind: "POMODORO",
  startedAt,
  endedAt: startedAt,
  durationSeconds: minutes * 60,
  plannedSeconds: 1500,
  completed: true,
  ...extra,
});

const snapshot = (extra: Partial<FocusSnapshot> = {}, target = 1500): FocusSnapshot => ({
  state: {
    phase: "focus",
    description: "",
    elapsedBefore: 0,
    targetSeconds: target,
    cycleCount: 0,
    restNudges: 0,
  },
  prefs: {
    focusMinutes: 25,
    shortBreakMinutes: 5,
    longBreakMinutes: 15,
    longBreakEvery: 4,
    autoStartBreak: true,
    autoStartFocus: false,
    restReminderMinutes: 60,
    breakEffect: true,
    notify: true,
  },
  status: "running",
  elapsedSeconds: 100,
  remainingSeconds: target ? target - 100 : null,
  ...extra,
});

describe("formatting", () => {
  it("formats durations and timers", () => {
    expect(formatFocusDuration(30)).toBe("不到 1 分钟");
    expect(formatFocusDuration(25 * 60)).toBe("25 分钟");
    expect(formatFocusDuration(80 * 60)).toBe("1 小时 20 分");
    expect(formatFocusDuration(120 * 60)).toBe("2 小时");
    expect(formatTimer(65)).toBe("01:05");
    expect(formatTimer(3725)).toBe("1:02:05");
    expect(formatTimer(-3)).toBe("00:00");
    expect(focusTileValue(75 * 60)).toEqual({ value: "75", unit: "分钟" });
    expect(focusTileValue(150 * 60)).toEqual({ value: "2.5", unit: "小时" });
    expect(focusTileValue(180 * 60)).toEqual({ value: "3", unit: "小时" });
  });
});

describe("live timer", () => {
  it("advances only while running and stops at the target", () => {
    const running = snapshot();
    expect(liveElapsed(running, 1_000, 11_000)).toBe(110);
    expect(liveElapsed(running, 1_000, 10_000_000)).toBe(1500);
    expect(liveRemaining(running, 110)).toBe(1390);
    expect(liveElapsed(snapshot({ status: "paused" }), 1_000, 11_000)).toBe(100);
    expect(liveElapsed(null, 0, 0)).toBe(0);
  });

  it("computes ring progress", () => {
    expect(timerProgress(snapshot(), 750)).toBe(0.5);
    expect(timerProgress(snapshot({}, 0), 1800)).toBe(0.5);
    expect(timerProgress(snapshot({ status: "idle" }), 750)).toBe(0);
    expect(liveRemaining(snapshot({}, 0), 1800)).toBeNull();
  });
});

describe("summaries", () => {
  const sessions = [
    session("a", "2026-12-07T09:00:00", 25),
    session("b", "2026-12-07T10:00:00", 10, { completed: false }),
    session("c", "2026-12-06T10:00:00", 30, { taskId: null, kind: "STOPWATCH", plannedSeconds: null }),
    session("d", "2026-12-08T10:00:00", 25, { taskId: "t-2", description: "旧标题" }),
    session("e", "2026-11-30T10:00:00", 25, { deletedAt: "2026-12-01T00:00:00" }),
  ];

  it("totals focus by task", () => {
    const totals = focusSecondsByTask(sessions);
    expect(totals.get("t-1")).toBe(35 * 60);
    expect(totals.get("t-2")).toBe(25 * 60);
    expect(totals.has("")).toBe(false);
  });

  it("ranks tasks with current titles", () => {
    const ranks = rankByTask(sessions.slice(0, 4), new Map([["t-2", "新标题"]]));
    expect(ranks.map(rank => [rank.description, rank.seconds / 60, rank.count])).toEqual([
      ["写周报", 35, 2],
      ["未关联任务", 30, 1],
      ["新标题", 25, 1],
    ]);
  });

  it("summarizes today and the current week (Monday first)", () => {
    // 2026-12-07 是周一。
    const summary = summarizeFocus(sessions, new Date(2026, 11, 7, 12));
    expect(summary.todaySeconds).toBe(35 * 60);
    expect(summary.todayPomodoros).toBe(1);
    expect(summary.weekSeconds).toBe(60 * 60);
    expect(summary.weekDays[0]).toEqual({ date: "2026-12-07", seconds: 35 * 60 });
    expect(summary.weekDays[1]).toEqual({ date: "2026-12-08", seconds: 25 * 60 });
    expect(summary.weekRanks).toHaveLength(2);
  });
});
