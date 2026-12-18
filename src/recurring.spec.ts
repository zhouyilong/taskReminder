import { describe, expect, it } from "vitest";
import {
  isTodoOnTrigger,
  supportsTodoOnTrigger,
  isWorkdayOnly,
  supportsWorkdayOnly,
  formatWorkdayHint,
  formatYearRange,
  canSkipRecurring,
  isSupportedRecurringMode,
  buildRecurringPayload,
  createRecurringDraft,
  draftFromRecurringTask,
  formatRecurringMode,
  formatRecurringRule,
  validateRecurringDraft,
  type RecurringDraft,
  firstUncoveredHolidayYear,
  formatRecurringEnd,
  isRecurringEnded,
  recurringStatus,
  workdayDraftWarning,
  workdayHolidayWarning,
  canSetTempReminder,
  defaultTempReminderTime,
  describeTempReminder,
  formatTempTime,
  advanceDayChoices,
  anniversaryOf,
  formatAdvanceLabel,
  maxAdvanceDays,
  validateRecurringForSave,
  formatTriggerPreview,
  recurringMoreOptions,
  monthAnchorOptions,
  mondayOf,
  recurringModeChoices,
  usesRepeatOptions,
  weekAnchorOptions,
  MAX_REST_PERIODS,
  REPEAT_OPTIONS_UNSUPPORTED_HINT,
  nextRestPeriod
} from "./recurring";
import type { RecurringTask } from "./types";

const base: RecurringTask = {
  id: "r",
  description: "  喝水  ",
  type: "RECURRING",
  status: "PENDING",
  createdAt: "2026-09-01T00:00:00",
  intervalMinutes: 45,
  nextTrigger: "2026-09-26T10:00:00",
  isPaused: false,
  repeatMode: "WEEKLY",
  scheduleTime: "09:30",
  scheduleWeekday: 1,
  scheduleWeekdays: 0b0010101,
};

describe("recurring drafts", () => {
  it("round-trips a weekly task and keeps the legacy first weekday", () => {
    const draft = draftFromRecurringTask(base);
    const payload = buildRecurringPayload(draft);
    expect(payload).toMatchObject({
      description: "喝水",
      repeatMode: "WEEKLY",
      scheduleTime: "09:30",
      scheduleWeekdays: 0b0010101,
      scheduleWeekday: 1,
      startTime: null,
      cronExpression: null,
    });
    expect(formatRecurringRule(base)).toBe("周一、三、五 09:30");
  });

  it("validates per mode", () => {
    const draft = createRecurringDraft();
    expect(validateRecurringDraft(draft)).toBeNull();
    expect(validateRecurringDraft({ ...draft, startTime: "18:00", endTime: "08:00" })).toMatch("开始时间");
    expect(validateRecurringDraft({ ...draft, mode: "WEEKLY", scheduleWeekdays: 0 })).toMatch("至少");
    expect(validateRecurringDraft({ ...draft, mode: "MONTHLY", scheduleDay: 32 })).toMatch("1 到 31");
    expect(validateRecurringDraft({ ...draft, mode: "CRON", cronExpression: " " })).toMatch("Cron");
  });

  it("only sends the fields of the chosen mode", () => {
    const payload = buildRecurringPayload({ ...createRecurringDraft(), mode: "WORKDAY", scheduleTime: "08:30" });
    expect(payload).toMatchObject({ repeatMode: "WORKDAY", scheduleTime: "08:30", startTime: null, endTime: null });
  });
});

describe("节假日数据覆盖提示", () => {
  const years = [2025, 2026];

  it("30 天内都已覆盖时不提示", () => {
    expect(firstUncoveredHolidayYear(new Date(2026, 8, 27), years)).toBeNull();
    expect(firstUncoveredHolidayYear(new Date(2026, 11, 1), years)).toBeNull();
  });

  it("30 天内跨入未覆盖的年份时返回该年份", () => {
    expect(firstUncoveredHolidayYear(new Date(2026, 11, 5), years)).toBe(2027);
    expect(firstUncoveredHolidayYear(new Date(2027, 5, 1), years)).toBe(2027);
    expect(firstUncoveredHolidayYear(new Date(2024, 5, 1), years)).toBe(2024);
  });

  it("数据未加载时不提示", () => {
    expect(firstUncoveredHolidayYear(new Date(2030, 0, 1), [])).toBeNull();
  });

  it("只提示运行中的法定工作日提醒，从下次触发起算", () => {
    const now = new Date(2026, 8, 27, 10, 0);
    const task = { repeatMode: "WORKDAY" as const, isPaused: false, nextTrigger: "2026-12-10T09:00:00" };
    expect(workdayHolidayWarning(task, years, now)).toBe("2027 年节假日安排尚未内置，暂按周一至周五计算");
    expect(workdayHolidayWarning({ ...task, nextTrigger: "2026-09-28T09:00:00" }, years, now)).toBeNull();
    expect(workdayHolidayWarning({ ...task, isPaused: true }, years, now)).toBeNull();
    expect(workdayHolidayWarning({ ...task, repeatMode: "DAILY" }, years, now)).toBeNull();
  });

  it("下次触发已过期时从现在起算", () => {
    const now = new Date(2026, 11, 20, 10, 0);
    const task = { repeatMode: "WORKDAY" as const, isPaused: false, nextTrigger: "2026-09-01T09:00:00" };
    expect(workdayHolidayWarning(task, years, now)).toContain("2027");
  });

  it("新建表单按当前时间判断", () => {
    expect(workdayDraftWarning(years, new Date(2026, 8, 27))).toBeNull();
    expect(workdayDraftWarning(years, new Date(2026, 11, 20))).toContain("2027");
  });
});

describe("formatYearRange", () => {
  it("formats the covered years", () => {
    expect(formatYearRange([])).toBe("暂无");
    expect(formatYearRange([2026])).toBe("2026 年");
    expect(formatYearRange([2027, 2025, 2026])).toBe("2025–2027 年");
  });

  it("is used by the workday hint", () => {
    expect(formatWorkdayHint([2025, 2026])).toContain("已有 2025–2026 年安排");
    expect(formatWorkdayHint([])).toContain("暂无节假日数据");
  });
});

describe("unsupported recurring modes", () => {
  // 来自更新版本设备的模式：后端原样保留，界面标为需升级。
  const future = { ...base, repeatMode: "BIWEEKLY" } as unknown as RecurringTask;

  it("detects modes this version does not know", () => {
    expect(isSupportedRecurringMode("WORKDAY")).toBe(true);
    expect(isSupportedRecurringMode("BIWEEKLY")).toBe(false);
    expect(isSupportedRecurringMode(undefined)).toBe(false);
  });

  it("does not describe them as interval reminders", () => {
    expect(formatRecurringMode("BIWEEKLY")).toBe("不支持的模式");
    expect(formatRecurringMode("WORKDAY")).toBe("法定工作日");
    expect(formatRecurringMode(null)).toBe("区间间隔");
    expect(formatRecurringRule(future)).toBe("不支持的循环模式（BIWEEKLY），请升级应用");
    expect(formatRecurringRule({ ...base, repeatMode: "INTERVAL_RANGE", startTime: "08:00", endTime: "18:00" })).toBe(
      "每 45 分钟（08:00 - 18:00）"
    );
  });
});

describe("休息时段（v3.2.19）", () => {
  const draft = () => ({ ...createRecurringDraft(), description: "喝水", restPeriods: [{ start: "12:00", end: "14:00" }] });

  it("写入附加参数，编辑时还原，规则里注明", () => {
    const payload = buildRecurringPayload(draft());
    expect(payload.repeatOptions).toEqual({ restPeriods: [{ start: "12:00", end: "14:00" }] });
    const task = { ...base, repeatMode: "INTERVAL_RANGE", startTime: "08:00", endTime: "18:00", repeatOptions: payload.repeatOptions } as RecurringTask;
    expect(formatRecurringRule(task)).toBe("每 45 分钟（08:00 - 18:00，12:00 - 14:00 不提醒）");
    const editing = draftFromRecurringTask(task);
    expect(editing.restPeriods).toEqual([{ start: "12:00", end: "14:00" }]);
    // 编辑草稿不影响原提醒；全部移除后不再提交。
    editing.restPeriods.splice(0);
    expect(task.repeatOptions?.restPeriods).toHaveLength(1);
    expect(buildRecurringPayload(editing).repeatOptions).toBeNull();
  });

  it("其他模式不写入，旧服务端不能保存", () => {
    expect(buildRecurringPayload({ ...draft(), mode: "DAILY" }).repeatOptions).toBeNull();
    expect(validateRecurringForSave(draft(), false)).toBe(REPEAT_OPTIONS_UNSUPPORTED_HINT);
    expect(validateRecurringForSave(draft(), true)).toBeNull();
  });

  it("校验空值、相同时间与段数，跨午夜有效", () => {
    const check = (restPeriods: { start: string; end: string }[]) => validateRecurringDraft({ ...draft(), restPeriods });
    expect(check([{ start: "", end: "14:00" }])).toContain("请填写");
    expect(check([{ start: "12:00", end: "12:00" }])).toContain("不能相同");
    expect(check([{ start: "22:00", end: "07:00" }])).toBeNull();
    expect(check(Array.from({ length: MAX_REST_PERIODS + 1 }, () => ({ start: "12:00", end: "13:00" })))).toContain("最多");
    expect(nextRestPeriod([{ start: "12:00", end: "14:00" }])).toEqual({ start: "18:00", end: "19:00" });
  });
});

describe("canSkipRecurring", () => {
  const base = { isPaused: false, repeatMode: "DAILY" as const, nextTrigger: "2026-10-02T09:00:00" };
  it("allows running tasks with a known mode", () => {
    expect(canSkipRecurring(base)).toBe(true);
  });
  it("rejects paused, unknown-mode or unscheduled tasks", () => {
    expect(canSkipRecurring({ ...base, isPaused: true })).toBe(false);
    expect(canSkipRecurring({ ...base, repeatMode: "BIWEEKLY" as never })).toBe(false);
    expect(canSkipRecurring({ ...base, nextTrigger: "" })).toBe(false);
  });
});

describe("month-end modes and tags", () => {
  it("builds payloads for month-end modes with normalized tags", () => {
    const draft = { ...createRecurringDraft(), description: "交房租", mode: "MONTHLY_LAST_DAY" as const, scheduleTime: "20:00", tags: ["#生活", "生活", "账单"] };
    expect(validateRecurringDraft(draft)).toBeNull();
    const payload = buildRecurringPayload(draft);
    expect(payload).toMatchObject({ repeatMode: "MONTHLY_LAST_DAY", scheduleTime: "20:00", scheduleDay: null, tags: ["生活", "账单"] });
    expect(validateRecurringDraft({ ...draft, mode: "MONTHLY_LAST_WORKDAY", scheduleTime: "" })).not.toBeNull();
  });

  it("describes and warns for month-end workday reminders", () => {
    const task = { repeatMode: "MONTHLY_LAST_WORKDAY", scheduleTime: "17:00", isPaused: false, nextTrigger: "2026-12-31T17:00:00" } as never;
    expect(formatRecurringRule(task)).toBe("每月最后一个工作日 17:00");
    expect(workdayHolidayWarning(task, [2025, 2026], new Date(2026, 11, 20))).toMatch("2027");
  });
});

describe("recurring end condition", () => {
  const NOW = new Date(2026, 9, 3, 10, 0, 0);

  it("round-trips the end date and count through drafts and payloads", () => {
    const task: RecurringTask = { ...base, endsOn: "2026-12-31", remainingCount: 3 };
    const draft = draftFromRecurringTask(task);
    expect([draft.endsOn, draft.count]).toEqual(["2026-12-31", 3]);
    expect(buildRecurringPayload(draft)).toMatchObject({ endsOn: "2026-12-31", remainingCount: 3 });
    // 输入框清空时 v-model.number 给出空字符串。
    const cleared = { ...draft, endsOn: "", count: "" as unknown as number };
    expect(buildRecurringPayload(cleared)).toMatchObject({ endsOn: null, remainingCount: null });
    expect(buildRecurringPayload(createRecurringDraft())).toMatchObject({ endsOn: null, remainingCount: null });
  });

  it("validates the count and date", () => {
    const draft = createRecurringDraft();
    expect(validateRecurringDraft({ ...draft, count: 0 })).toBeNull();
    expect(validateRecurringDraft({ ...draft, count: 1.5 })).toMatch("整数");
    expect(validateRecurringDraft({ ...draft, count: -1 })).toMatch("整数");
    expect(validateRecurringDraft({ ...draft, count: 10000 })).toMatch("整数");
    expect(validateRecurringDraft({ ...draft, endsOn: "12/31" })).toMatch("结束日期");
  });

  it("matches the backend's ended rule and labels the status", () => {
    const running = { ...base, endsOn: "2026-09-26", remainingCount: null };
    expect(isRecurringEnded(running)).toBe(false);
    expect(isRecurringEnded({ ...running, nextTrigger: "2026-09-27T09:30:00" })).toBe(true);
    expect(isRecurringEnded({ ...base, remainingCount: 0 })).toBe(true);
    expect(isRecurringEnded({ ...base, remainingCount: 1 })).toBe(false);

    expect(recurringStatus({ ...base, remainingCount: 0, isPaused: true })).toBe("ended");
    expect(recurringStatus({ ...base, remainingCount: 2, isPaused: true })).toBe("paused");
    expect(recurringStatus({ ...base, repeatMode: "BIWEEKLY" as never })).toBe("unsupported");
    expect(recurringStatus(base)).toBe("running");
  });

  it("describes the end condition briefly", () => {
    expect(formatRecurringEnd(base, NOW)).toBe("");
    expect(formatRecurringEnd({ endsOn: "2026-12-31" }, NOW)).toBe("到 12月31日");
    expect(formatRecurringEnd({ endsOn: "2027-01-31", remainingCount: 3 }, NOW)).toBe("到 2027年1月31日，剩 3 次");
    expect(formatRecurringEnd({ remainingCount: -1 }, NOW)).toBe("剩 0 次");
  });
});

describe("临时提醒（v2.2.4）", () => {
  const now = new Date(2026, 10, 4, 20, 0);

  it("简短时间区分今天、明天与其他日期", () => {
    expect(formatTempTime("2026-11-04T21:30:00", now)).toBe("今天 21:30");
    expect(formatTempTime("2026-11-05T08:45:00", now)).toBe("明天 08:45");
    expect(formatTempTime("2026-11-20T08:45:00", now)).toBe("11月20日 08:45");
    expect(formatTempTime("2027-01-02T08:45:00", now)).toBe("2027年1月2日 08:45");
  });

  it("说明包含替代的那一次，同一天时只写钟点", () => {
    expect(describeTempReminder({ tempTrigger: null }, now)).toBeNull();
    expect(describeTempReminder({ tempTrigger: "2026-11-05T08:45:00" }, now)?.text).toBe("临时 明天 08:45");
    expect(
      describeTempReminder({ tempTrigger: "2026-11-05T08:45:00", tempReplaces: "2026-11-05T09:00:00" }, now)?.text
    ).toBe("临时 明天 08:45 · 替代 09:00");
    expect(
      describeTempReminder({ tempTrigger: "2026-11-06T08:45:00", tempReplaces: "2026-11-05T09:00:00" }, now)?.replaces
    ).toBe("替代 明天 09:00");
  });

  it("默认时间：已有临时提醒、下次触发提前 15 分钟、或 1 小时后", () => {
    expect(defaultTempReminderTime({ tempTrigger: "2026-11-06T07:00:00", nextTrigger: "", isPaused: false }, now)).toBe(
      "2026-11-06T07:00"
    );
    expect(defaultTempReminderTime({ nextTrigger: "2026-11-05T09:00:00", isPaused: false }, now)).toBe("2026-11-05T08:45");
    // 提前 15 分钟已过时用下次触发本身。
    expect(defaultTempReminderTime({ nextTrigger: "2026-11-04T20:10:00", isPaused: false }, now)).toBe("2026-11-04T20:10");
    // 暂停或没有将来的下次触发：1 小时后，取整到 5 分钟。
    expect(
      defaultTempReminderTime({ nextTrigger: "2026-11-05T09:00:00", isPaused: true }, new Date(2026, 10, 4, 20, 2))
    ).toBe("2026-11-04T21:05");
  });

  it("本机认识的模式才能设置临时提醒", () => {
    expect(canSetTempReminder({ repeatMode: "DAILY" })).toBe(true);
    expect(canSetTempReminder({ repeatMode: "BIWEEKLY" as never })).toBe(false);
  });
});

describe("v3.2.0 新重复规则", () => {
  const now = new Date(2026, 11, 9, 10, 0); // 2026-12-09 周三
  const yearly: RecurringTask = {
    ...base,
    repeatMode: "YEARLY",
    scheduleDay: 15,
    scheduleWeekday: null,
    scheduleWeekdays: null,
    repeatOptions: { month: 3, advanceDays: 3, future: true }
  };

  it("识别使用附加参数的模式", () => {
    expect(usesRepeatOptions("LUNAR_YEARLY")).toBe(true);
    expect(usesRepeatOptions("MONTHLY")).toBe(false);
    expect(isSupportedRecurringMode("EVERY_N_WEEKS")).toBe(true);
  });

  it("描述与后端 describe_rule 一致", () => {
    expect(formatRecurringRule(yearly)).toBe("每年 3 月 15 日 09:30（提前 3 天）");
    expect(formatRecurringRule({ ...yearly, repeatMode: "LUNAR_YEARLY", repeatOptions: { month: 8 } })).toBe(
      "每年农历八月十五 09:30"
    );
    expect(
      formatRecurringRule({ ...yearly, repeatMode: "LUNAR_YEARLY", scheduleDay: 1, repeatOptions: { month: 6, leap: true } })
    ).toBe("每年农历闰六月初一 09:30");
    expect(
      formatRecurringRule({ ...yearly, repeatMode: "LUNAR_YEARLY", scheduleDay: 1, repeatOptions: { month: 6, includeLeap: true } })
    ).toBe("每年农历六月初一（含闰月） 09:30");
    expect(
      formatRecurringRule({ ...base, repeatMode: "EVERY_N_WEEKS", repeatOptions: { interval: 2, anchor: "2026-12-07" } })
    ).toBe("每 2 周的周一、三、五 09:30");
    expect(
      formatRecurringRule({ ...base, repeatMode: "EVERY_N_WEEKS", scheduleWeekdays: 0b1111111, repeatOptions: { interval: 3 } })
    ).toBe("每 3 周每天 09:30");
    expect(formatRecurringRule({ ...yearly, repeatMode: "EVERY_N_MONTHS", repeatOptions: { interval: 3 } })).toBe(
      "每季度 15 日 09:30"
    );
    expect(formatRecurringRule({ ...yearly, repeatMode: "EVERY_N_MONTHS", repeatOptions: { interval: 6 } })).toBe(
      "每 6 个月 15 日 09:30"
    );
  });

  it("草稿往返：保留不认识的参数键，只提交当前模式的规则键", () => {
    const draft = draftFromRecurringTask(yearly, now);
    expect(draft).toMatchObject({ mode: "YEARLY", scheduleMonth: 3, scheduleDay: 15 });
    expect(buildRecurringPayload(draft)).toMatchObject({
      repeatMode: "YEARLY",
      scheduleDay: 15,
      scheduleTime: "09:30",
      scheduleWeekdays: null,
      repeatOptions: { month: 3, advanceDays: 3, future: true }
    });
    // 改成每天：规则键（含不支持的提前提醒）去掉，不认识的键保留。
    expect(buildRecurringPayload({ ...draft, mode: "DAILY" }).repeatOptions).toEqual({ future: true });
    // 没有任何参数时为 null。
    expect(buildRecurringPayload(createRecurringDraft(now)).repeatOptions).toBeNull();
  });

  it("农历闰月选项：目标为闰月时不再写“闰月也提醒”", () => {
    const draft = { ...createRecurringDraft(now), mode: "LUNAR_YEARLY" as const, scheduleMonth: 6, scheduleDay: 1 };
    expect(buildRecurringPayload({ ...draft, lunarIncludeLeap: true }).repeatOptions).toEqual({ month: 6, includeLeap: true });
    expect(buildRecurringPayload({ ...draft, lunarLeap: true, lunarIncludeLeap: true }).repeatOptions).toEqual({
      month: 6,
      leap: true
    });
  });

  it("隔周与隔月的默认值和载荷", () => {
    const draft = createRecurringDraft(now);
    expect(draft).toMatchObject({ weekInterval: 2, weekAnchor: "2026-12-07", monthInterval: 3, monthAnchor: "2026-12" });
    expect(buildRecurringPayload({ ...draft, mode: "EVERY_N_WEEKS", scheduleWeekdays: 0b0001001 })).toMatchObject({
      scheduleWeekdays: 0b0001001,
      scheduleWeekday: 1,
      scheduleDay: null,
      repeatOptions: { interval: 2, anchor: "2026-12-07" }
    });
    expect(buildRecurringPayload({ ...draft, mode: "EVERY_N_MONTHS", scheduleDay: 15 })).toMatchObject({
      scheduleDay: 15,
      repeatOptions: { interval: 3, anchor: "2026-12" }
    });
    const edited = draftFromRecurringTask(
      { ...base, repeatMode: "EVERY_N_MONTHS", scheduleDay: 1, repeatOptions: { interval: 6, anchor: "2026-01" } },
      now
    );
    expect(edited).toMatchObject({ monthInterval: 6, monthAnchor: "2026-01", weekInterval: 2 });
  });

  it("按模式校验", () => {
    const draft = createRecurringDraft(now);
    expect(validateRecurringDraft({ ...draft, mode: "YEARLY", scheduleMonth: 4, scheduleDay: 31 })).toBe("4 月没有 31 日");
    expect(validateRecurringDraft({ ...draft, mode: "YEARLY", scheduleMonth: 2, scheduleDay: 29 })).toBeNull();
    expect(validateRecurringDraft({ ...draft, mode: "LUNAR_YEARLY", scheduleDay: 31 })).toMatch("初一到三十");
    expect(validateRecurringDraft({ ...draft, mode: "EVERY_N_WEEKS", weekInterval: 1 })).toMatch("2 到 52");
    expect(validateRecurringDraft({ ...draft, mode: "EVERY_N_WEEKS", scheduleWeekdays: 0 })).toMatch("至少");
    expect(validateRecurringDraft({ ...draft, mode: "EVERY_N_MONTHS", monthInterval: 13 })).toMatch("2 到 12");
    expect(validateRecurringDraft({ ...draft, mode: "EVERY_N_MONTHS", monthAnchor: "" })).toBe("请选择起始月");
  });

  it("起始周与起始月选项", () => {
    expect(mondayOf(new Date(2026, 11, 13))).toBe("2026-12-07"); // 周日属于本周
    const weeks = weekAnchorOptions("2026-12-07", now);
    expect(weeks.slice(0, 3)).toEqual([
      { value: "2026-12-07", label: "本周" },
      { value: "2026-12-14", label: "下周" },
      { value: "2026-12-21", label: "12月21日那周" }
    ]);
    expect(weekAnchorOptions("2026-11-02", now)[0]).toEqual({ value: "2026-11-02", label: "11月2日那周" });
    const months = monthAnchorOptions("2026-12", now);
    expect(months).toHaveLength(12);
    expect(months[0]).toEqual({ value: "2026-12", label: "本月" });
    expect(months[1]).toEqual({ value: "2027-01", label: "2027年1月" });
    expect(monthAnchorOptions("2026-01", now)[0]).toEqual({ value: "2026-01", label: "2026年1月" });
  });

  it("服务端不支持时置灰新模式", () => {
    const supported = recurringModeChoices(true);
    expect(supported.every(option => !option.disabled)).toBe(true);
    const legacy = recurringModeChoices(false);
    expect(legacy.find(option => option.value === "YEARLY")).toMatchObject({
      disabled: true,
      label: "每年（公历）（需升级服务端）"
    });
    expect(legacy.find(option => option.value === "MONTHLY")?.disabled).toBe(false);
  });

  it("提前提醒：各模式的上限、载荷与描述", () => {
    expect(maxAdvanceDays("MONTHLY")).toBe(14);
    expect(maxAdvanceDays("EVERY_N_WEEKS", 2)).toBe(13);
    expect(maxAdvanceDays("EVERY_N_WEEKS", 8)).toBe(30);
    expect(maxAdvanceDays("LUNAR_YEARLY")).toBe(30);
    expect(maxAdvanceDays("DAILY")).toBe(0);
    const draft = createRecurringDraft(now);
    expect(advanceDayChoices({ ...draft, mode: "EVERY_N_WEEKS", weekInterval: 2 })).toEqual([1, 2, 3, 7]);
    expect(advanceDayChoices({ ...draft, mode: "WEEKLY" })).toEqual([]);

    const monthly = { ...draft, mode: "MONTHLY" as const, scheduleDay: 10, advanceDays: 3 };
    expect(buildRecurringPayload(monthly).repeatOptions).toEqual({ advanceDays: 3 });
    // 换到不支持的模式时不再提交。
    expect(buildRecurringPayload({ ...monthly, mode: "DAILY" }).repeatOptions).toBeNull();
    expect(validateRecurringDraft({ ...monthly, advanceDays: 30 })).toBe("提前天数最多 14 天");
    // 云端旧服务端不能保存提前提醒。
    expect(validateRecurringForSave(monthly, false)).toMatch("升级");
    expect(validateRecurringForSave(monthly, true)).toBeNull();

    expect(formatRecurringRule({ ...yearly, repeatOptions: { month: 3, advanceDays: 3 } })).toBe("每年 3 月 15 日 09:30（提前 3 天）");
    expect(draftFromRecurringTask({ ...yearly, repeatOptions: { month: 3, advanceDays: 7 } }, now).advanceDays).toBe(7);
  });

  it("提前提醒避开非工作日（v3.2.22）", () => {
    const monthly = { ...createRecurringDraft(now), mode: "MONTHLY" as const, scheduleDay: 10, advanceDays: 1, advanceWorkday: true };
    expect(buildRecurringPayload(monthly).repeatOptions).toEqual({ advanceDays: 1, advanceWorkday: true });
    // 不提前时勾选不提交。
    expect(buildRecurringPayload({ ...monthly, advanceDays: 0 }).repeatOptions).toBeNull();
    expect(buildRecurringPayload({ ...monthly, mode: "DAILY" }).repeatOptions).toBeNull();
    const task = { ...yearly, repeatOptions: { month: 3, advanceDays: 3, advanceWorkday: true } };
    expect(formatRecurringRule(task)).toBe("每年 3 月 15 日 09:30（提前 3 天，避开非工作日）");
    expect(draftFromRecurringTask(task, now).advanceWorkday).toBe(true);
    expect(draftFromRecurringTask({ ...yearly, repeatOptions: { month: 3, advanceDays: 3 } }, now).advanceWorkday).toBe(false);
  });

  it("起始年份与周年", () => {
    const draft = { ...createRecurringDraft(now), mode: "LUNAR_YEARLY" as const, scheduleMonth: 12, scheduleDay: 23 };
    expect(buildRecurringPayload({ ...draft, sinceYear: 2000 }).repeatOptions).toEqual({ month: 12, sinceYear: 2000 });
    expect(buildRecurringPayload({ ...draft, sinceYear: null }).repeatOptions).toEqual({ month: 12 });
    expect(buildRecurringPayload({ ...draft, mode: "MONTHLY", sinceYear: 2000 }).repeatOptions).toBeNull();
    expect(validateRecurringDraft({ ...draft, sinceYear: 0 })).toBe("起始年份无效");
    // 腊月廿三落在 2027 年 1 月，仍属农历 2026 年。
    expect(anniversaryOf({ repeatMode: "LUNAR_YEARLY", nextTrigger: "2027-01-30T09:00:00", repeatOptions: { sinceYear: 2000 } })).toBe(26);
    expect(anniversaryOf({ repeatMode: "YEARLY", nextTrigger: "2026-12-08T09:00:00", repeatOptions: { sinceYear: 2016 } })).toBe(10);
    expect(anniversaryOf({ repeatMode: "YEARLY", nextTrigger: "2026-12-08T09:00:00", repeatOptions: { sinceYear: 2026 } })).toBeNull();
    expect(anniversaryOf({ repeatMode: "MONTHLY", nextTrigger: "2026-12-08T09:00:00", repeatOptions: { sinceYear: 2000 } })).toBeNull();
  });

  it("提前提醒的弹窗说明", () => {
    expect(formatAdvanceLabel("2026-12-12T20:00:00", now)).toBe("还有 3 天 · 12月12日 周六 20:00");
    expect(formatAdvanceLabel("2027-01-01T09:00:00", now)).toBe("还有 23 天 · 2027年1月1日 周五 09:00");
    expect(formatAdvanceLabel("2026-12-09T20:00:00", now)).toBe("今天 20:00");
    expect(formatAdvanceLabel("bad")).toBe("");
  });

  it("预览文案", () => {
    expect(formatTriggerPreview(["2026-09-25T09:00:00", "2027-09-15T09:00:00"])).toBe(
      "2026-09-25 周五 09:00、2027-09-15 周三 09:00"
    );
    // 今天、明天用相对说法，同一天的后几次只写时间。
    const at = new Date(2026, 11, 31, 14, 30);
    expect(formatTriggerPreview(["2026-12-31T15:00:00", "2026-12-31T16:00:00", "2027-01-01T08:00:00"], at)).toBe(
      "今天 15:00、16:00、明天 08:00"
    );
    expect(formatTriggerPreview([], at)).toBe("");
  });

  it("更多选项只列出当前模式可用的项，并标出已设置的", () => {
    const labels = (mode: RecurringDraft["mode"], supported = true) =>
      recurringMoreOptions({ ...createRecurringDraft(), mode }, supported).map(item => item.label);
    expect(labels("INTERVAL_RANGE")).toEqual(["休息时段", "仅法定工作日", "结束条件"]);
    expect(labels("DAILY")).toEqual(["仅法定工作日", "结束条件", "生成便签待办"]);
    expect(labels("WORKDAY")).toEqual(["结束条件", "生成便签待办"]);
    expect(labels("DAILY", false)).toEqual(["结束条件"]);

    const active = (patch: Partial<RecurringDraft>) =>
      recurringMoreOptions({ ...createRecurringDraft(), ...patch }, true)
        .filter(item => item.active)
        .map(item => item.label);
    expect(active({})).toEqual([]);
    // 次数已用完（0）也算设置过；切到不支持的模式时，保留的勾选不算。
    expect(active({ count: 0 })).toEqual(["结束条件"]);
    expect(active({ endsOn: "2027-01-01", restPeriods: [{ start: "12:00", end: "14:00" }] })).toEqual(["休息时段", "结束条件"]);
    expect(active({ todoOnTrigger: true })).toEqual([]);
    expect(active({ mode: "DAILY", todoOnTrigger: true, workdayOnly: true })).toEqual(["仅法定工作日", "生成便签待办"]);
  });

  it("仅法定工作日生效（v3.2.3）", () => {
    expect(supportsWorkdayOnly("DAILY")).toBe(true);
    expect(supportsWorkdayOnly("LUNAR_YEARLY")).toBe(true);
    expect(supportsWorkdayOnly("WORKDAY")).toBe(false);
    expect(supportsWorkdayOnly("MONTHLY_LAST_WORKDAY")).toBe(false);
    expect(supportsWorkdayOnly("SOMETHING_NEW")).toBe(false);

    // 勾选后写入附加参数，规则说明追加“仅工作日”，回填草稿时恢复勾选。
    const draft = { ...createRecurringDraft(), mode: "WEEKLY" as const, workdayOnly: true };
    const payload = buildRecurringPayload(draft);
    expect(payload.repeatOptions).toEqual({ workdayOnly: true });
    const task = {
      id: "r1",
      description: "站会",
      repeatMode: "WEEKLY",
      scheduleTime: "09:00",
      scheduleWeekdays: 0b0010101,
      intervalMinutes: 60,
      isPaused: false,
      nextTrigger: "2026-12-09T09:00:00",
      repeatOptions: { workdayOnly: true, advanceDays: 0 },
    } as never;
    expect(isWorkdayOnly(task)).toBe(true);
    expect(formatRecurringRule(task)).toBe("周一、三、五 09:00 · 仅工作日");
    expect(draftFromRecurringTask(task).workdayOnly).toBe(true);

    // 切到工作日类模式时不写入；取消勾选后去掉该键，其他未知键保留。
    expect(buildRecurringPayload({ ...draft, mode: "WORKDAY" }).repeatOptions).toBeNull();
    const edited = { ...draftFromRecurringTask({ ...(task as object), repeatOptions: { workdayOnly: true, future: 1 } } as never), workdayOnly: false };
    expect(buildRecurringPayload(edited).repeatOptions).toEqual({ future: 1 });

    // 依赖节假日数据：勾选后同样提示数据缺失。
    const years = [2025, 2026];
    expect(
      workdayHolidayWarning({ repeatMode: "DAILY", isPaused: false, nextTrigger: "2026-12-20T09:00:00", repeatOptions: { workdayOnly: true } }, years, new Date(2026, 11, 20))
    ).toContain("2027");

    // 云端服务端不支持附加参数时不能保存。
    expect(validateRecurringForSave(draft, false)).not.toBeNull();
    expect(validateRecurringForSave(draft, true)).toBeNull();
  });

  it("到点生成便签待办（v3.2.8）", () => {
    expect(supportsTodoOnTrigger("DAILY")).toBe(true);
    expect(supportsTodoOnTrigger("CRON")).toBe(true);
    expect(supportsTodoOnTrigger("INTERVAL_RANGE")).toBe(false);
    expect(supportsTodoOnTrigger("SOMETHING_NEW")).toBe(false);

    const draft = { ...createRecurringDraft(), mode: "WEEKLY" as const, workdayOnly: true, todoOnTrigger: true };
    expect(buildRecurringPayload(draft).repeatOptions).toEqual({ workdayOnly: true, todoOnTrigger: true });
    // 区间间隔不写入；云端不支持附加参数时不能保存。
    expect(buildRecurringPayload({ ...draft, mode: "INTERVAL_RANGE", workdayOnly: false }).repeatOptions).toBeNull();
    expect(validateRecurringForSave({ ...draft, workdayOnly: false }, false)).not.toBeNull();

    const task = {
      id: "r1",
      description: "提交日报",
      repeatMode: "WEEKLY",
      scheduleTime: "09:00",
      scheduleWeekdays: 0b0011111,
      intervalMinutes: 60,
      isPaused: false,
      nextTrigger: "2026-12-11T09:00:00",
      repeatOptions: { workdayOnly: true, todoOnTrigger: true },
    } as never;
    expect(isTodoOnTrigger(task)).toBe(true);
    expect(formatRecurringRule(task)).toBe("周一至周五 09:00 · 仅工作日 · 生成待办");
    expect(draftFromRecurringTask(task).todoOnTrigger).toBe(true);
    // 取消勾选后去掉该键。
    expect(buildRecurringPayload({ ...draftFromRecurringTask(task), todoOnTrigger: false }).repeatOptions).toEqual({ workdayOnly: true });
  });
});
