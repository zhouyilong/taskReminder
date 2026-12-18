import { describe, expect, it } from "vitest";
import { describeRepeatRule, formatWeekdayMask, label, lunarMonthDay, parseRepeatOptions, RECORD_ACTION_LABELS } from "./labels";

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
    // v3.2.3：仅法定工作日。
    expect(describeRepeatRule({ ...base, repeatOptions: '{"workdayOnly":true}' })).toBe("每天 09:30 · 仅工作日");
    expect(describeRepeatRule({ ...base, repeatOptions: '{"workdayOnly":true,"todoOnTrigger":true}' })).toBe(
      "每天 09:30 · 仅工作日 · 生成待办"
    );
    expect(
      describeRepeatRule({ ...base, repeatMode: "MONTHLY", scheduleDay: 15, repeatOptions: '{"advanceDays":3,"workdayOnly":true}' })
    ).toBe("每月 15 日 09:30（提前 3 天） · 仅工作日");
    // v3.2.22：提前提醒避开非工作日。
    expect(
      describeRepeatRule({ ...base, repeatMode: "MONTHLY", scheduleDay: 15, repeatOptions: '{"advanceDays":1,"advanceWorkday":true}' })
    ).toBe("每月 15 日 09:30（提前 1 天，避开非工作日）");
    expect(describeRepeatRule({ ...base, repeatMode: "WORKDAY", repeatOptions: '{"workdayOnly":true}' })).toBe("法定工作日 09:30");
    expect(describeRepeatRule({ ...base, repeatMode: "INTERVAL_RANGE", startTime: "09:00" })).toBe(
      "每 60 分钟（09:00 - 23:59）"
    );
    // v3.2.19：休息时段。
    expect(
      describeRepeatRule({
        ...base,
        repeatMode: "INTERVAL_RANGE",
        startTime: "09:00",
        repeatOptions: '{"restPeriods":[{"start":"12:00","end":"14:00"},{"start":"18:00","end":"19:00"}]}'
      })
    ).toBe("每 60 分钟（09:00 - 23:59，12:00 - 14:00、18:00 - 19:00 不提醒）");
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

describe("v3.2.0 新重复规则", () => {
  const rule = {
    repeatMode: "YEARLY",
    scheduleTime: "20:00",
    scheduleWeekday: null,
    scheduleWeekdays: null,
    scheduleDay: 15,
    cronExpression: null,
    intervalMinutes: 1,
    startTime: null,
    endTime: null
  };

  it("与桌面端文案一致", () => {
    expect(describeRepeatRule({ ...rule, repeatOptions: '{"month":3}' })).toBe("每年 3 月 15 日 20:00");
    expect(describeRepeatRule({ ...rule, repeatMode: "LUNAR_YEARLY", repeatOptions: '{"month":8}' })).toBe(
      "每年农历八月十五 20:00"
    );
    expect(
      describeRepeatRule({ ...rule, repeatMode: "LUNAR_YEARLY", repeatOptions: '{"month":8,"advanceDays":3}' })
    ).toBe("每年农历八月十五 20:00（提前 3 天）");
    expect(
      describeRepeatRule({ ...rule, repeatMode: "LUNAR_YEARLY", scheduleDay: 1, repeatOptions: '{"month":6,"leap":true}' })
    ).toBe("每年农历闰六月初一 20:00");
    expect(
      describeRepeatRule({
        ...rule,
        repeatMode: "EVERY_N_WEEKS",
        scheduleWeekdays: 0b0001001,
        repeatOptions: '{"interval":2,"anchor":"2026-12-07"}'
      })
    ).toBe("每 2 周的周一、四 20:00");
    expect(describeRepeatRule({ ...rule, repeatMode: "EVERY_N_MONTHS", repeatOptions: '{"interval":3}' })).toBe(
      "每季度 15 日 20:00"
    );
    // 旧服务端不返回附加参数。
    expect(describeRepeatRule({ ...rule, repeatOptions: undefined })).toBe("每年 - 月 15 日 20:00");
  });

  it("解析附加参数与农历名称", () => {
    expect(parseRepeatOptions('{"month":1}')).toEqual({ month: 1 });
    expect(parseRepeatOptions("[1]")).toEqual({});
    expect(parseRepeatOptions("oops")).toEqual({});
    expect(lunarMonthDay(12, 23)).toBe("腊月廿三");
    expect(lunarMonthDay(1, 10)).toBe("正月初十");
    expect(lunarMonthDay(13, 1)).toBe("-");
  });
});
