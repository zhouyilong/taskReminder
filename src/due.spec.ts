import { describe, expect, it } from "vitest";
import {
  NO_REMINDER,
  formatLead,
  formatReminderOffsets,
  leadOf,
  moveTaskTimes,
  nextReminderPoint,
  normalizeOffsets,
  reminderForDue,
  resolveTaskReminder,
  separateReminder,
  taskAnchorTime
} from "./due";

describe("due time helpers", () => {
  it("computes the reminder from due time and lead", () => {
    expect(reminderForDue("2026-10-09T18:00", 0)).toBe("2026-10-09T18:00");
    expect(reminderForDue("2026-10-09T18:00", 60)).toBe("2026-10-09T17:00");
    expect(reminderForDue("2026-10-09T00:10", 1440)).toBe("2026-10-08T00:10");
    expect(reminderForDue("2026-10-09T18:00", NO_REMINDER)).toBe("");
    expect(reminderForDue("", 15)).toBe("");
  });

  it("recovers the lead from stored times", () => {
    expect(leadOf("2026-10-09T18:00", "2026-10-09T17:45")).toBe(15);
    expect(leadOf("2026-10-09T18:00", "2026-10-08T18:00")).toBe(1440);
    expect(leadOf("2026-10-09T18:00", "")).toBe(NO_REMINDER);
    expect(leadOf("2026-10-09T18:00", "2026-10-09T16:20")).toBe("custom");
    expect(leadOf("", "2026-10-09T16:20")).toBe("custom");
  });

  it("anchors tasks on due time first", () => {
    expect(taskAnchorTime({ dueAt: "2026-10-09T18:00:00", reminderTime: "2026-10-09T17:00:00" })).toBe("2026-10-09T18:00:00");
    expect(taskAnchorTime({ dueAt: null, reminderTime: "2026-10-09T17:00:00" })).toBe("2026-10-09T17:00:00");
    expect(taskAnchorTime({})).toBeNull();
    expect(separateReminder({ dueAt: "2026-10-09T18:00:00", reminderTime: "2026-10-09T17:00:00" })).toBe("2026-10-09T17:00:00");
    expect(separateReminder({ dueAt: "2026-10-09T18:00:00", reminderTime: "2026-10-09T18:00:00" })).toBeNull();
    expect(separateReminder({ reminderTime: "2026-10-09T18:00:00" })).toBeNull();
  });
});

describe("moveTaskTimes", () => {
  it("moves the due time and keeps the lead", () => {
    expect(
      moveTaskTimes({ dueAt: "2026-10-09T18:00:00", reminderTime: "2026-10-09T17:00:00" }, "2026-10-12T18:00:00")
    ).toEqual({ dueAt: "2026-10-12T18:00:00", reminderTime: "2026-10-12T17:00:00" });
    expect(moveTaskTimes({ dueAt: "2026-10-09T18:00:00", reminderTime: null }, "2026-10-12T18:00:00")).toEqual({
      dueAt: "2026-10-12T18:00:00",
      reminderTime: null
    });
    expect(moveTaskTimes({ reminderTime: "2026-10-09T17:00:00" }, "2026-10-12T17:00:00")).toEqual({
      reminderTime: "2026-10-12T17:00:00"
    });
  });
});

describe("多次提醒（v3.2.0）", () => {
  it("规范化提前量", () => {
    expect(normalizeOffsets([60, 1440, 60, 0, -5, 99999, 1.5])).toEqual([1440, 60, 0]);
    expect(normalizeOffsets([1, 2, 3, 4, 5, 6])).toEqual([6, 5, 4, 3, 2]);
  });

  it("提前量与摘要文案", () => {
    expect([0, 5, 90, 120, 1440, 2880].map(formatLead)).toEqual([
      "准时",
      "提前 5 分钟",
      "提前 90 分钟",
      "提前 2 小时",
      "提前 1 天",
      "提前 2 天"
    ]);
    expect(formatReminderOffsets({ dueAt: "2026-12-10T15:00:00", reminderOffsets: [0, 1440, 60] })).toBe(
      "提前 1 天、提前 1 小时、准时"
    );
    expect(formatReminderOffsets({ dueAt: "2026-12-10T15:00:00", reminderOffsets: [60] })).toBe("");
    expect(formatReminderOffsets({ dueAt: null, reminderOffsets: [60, 0] })).toBe("");
  });

  it("下一个提醒点与后端 cursor_for 一致", () => {
    const due = "2026-12-10T15:00";
    expect(nextReminderPoint(due, [1440, 60, 0], new Date(2026, 11, 1))).toBe("2026-12-09T15:00");
    expect(nextReminderPoint(due, [1440, 60, 0], new Date(2026, 11, 10, 9))).toBe("2026-12-10T14:00");
    expect(nextReminderPoint(due, [1440, 60, 0], new Date(2026, 11, 11))).toBe("2026-12-10T15:00");
    expect(nextReminderPoint(due, [60], new Date(2026, 11, 1))).toBe("");
    expect(nextReminderPoint("", [60, 0])).toBe("");
  });
});

describe("新建时的多次提醒安排", () => {
  const due = new Date(2026, 11, 10, 15, 0);
  it("取第一个还没到的提醒点", () => {
    expect(resolveTaskReminder(due, null, [60, 10], new Date(2026, 11, 10, 9))).toEqual({
      reminder: new Date(2026, 11, 10, 14, 0),
      offsets: [60, 10]
    });
    expect(resolveTaskReminder(due, null, [60, 10], new Date(2026, 11, 10, 14, 20))).toEqual({
      reminder: new Date(2026, 11, 10, 14, 50),
      offsets: [60, 10]
    });
  });

  it("提醒点都过去时只记截止时间；截止也过去时交给调用方报错", () => {
    expect(resolveTaskReminder(due, null, [60, 10], new Date(2026, 11, 10, 14, 55))).toEqual({ reminder: null, offsets: null });
    expect(resolveTaskReminder(due, null, [60, 10], new Date(2026, 11, 11))).toEqual({
      reminder: new Date(2026, 11, 10, 14, 50),
      offsets: null
    });
  });

  it("不是多次提醒时原样返回", () => {
    const reminder = new Date(2026, 11, 10, 14, 0);
    expect(resolveTaskReminder(due, reminder, null)).toEqual({ reminder, offsets: null });
    expect(resolveTaskReminder(null, reminder, [60, 10])).toEqual({ reminder, offsets: null });
  });
});
