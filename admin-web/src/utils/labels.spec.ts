import { describe, expect, it } from "vitest";
import { describeRepeatRule, formatWeekdayMask, label, RECORD_ACTION_LABELS } from "./labels";

const base = {
  repeatMode: "DAILY",
  scheduleTime: "09:30",
  scheduleWeekday: null,
  scheduleWeekdays: null,
  scheduleDay: null,
  cronExpression: null,
  intervalMinutes: 60,
  startTime: null,
  endTime: null
};

describe("labels", () => {
  it("describes repeat rules like the desktop app", () => {
    expect(describeRepeatRule(base)).toBe("每天 09:30");
    expect(describeRepeatRule({ ...base, repeatMode: "WEEKLY", scheduleWeekdays: 0b0000101 })).toBe("周一、三 09:30");
    expect(describeRepeatRule({ ...base, repeatMode: "WEEKLY", scheduleWeekday: 7 })).toBe("周日 09:30");
    expect(describeRepeatRule({ ...base, repeatMode: "MONTHLY", scheduleDay: 15 })).toBe("每月 15 日 09:30");
    expect(describeRepeatRule({ ...base, repeatMode: "INTERVAL_RANGE", startTime: "09:00" })).toBe(
      "每 60 分钟（09:00 - 23:59）"
    );
    expect(describeRepeatRule({ ...base, repeatMode: "FUTURE" })).toBe("不支持的循环模式（FUTURE）");
  });

  it("formats weekday masks", () => {
    expect(formatWeekdayMask(0b0011111)).toBe("周一至周五");
    expect(formatWeekdayMask(0b1100000)).toBe("周末");
    expect(formatWeekdayMask(0)).toBe("-");
  });

  it("falls back to raw values", () => {
    expect(label(RECORD_ACTION_LABELS, "SNOOZED")).toBe("稍后提醒");
    expect(label(RECORD_ACTION_LABELS, "NEW")).toBe("NEW");
    expect(label(RECORD_ACTION_LABELS, null)).toBe("-");
  });
});
