import { describe, expect, it } from "vitest";
import { describeParsedSchedule, parseNumber, parseQuickInput, parseRescheduleTime } from "./nlp";
import { toLocalDateTimeString } from "./format";

// 2026-09-27 是周日。
const NOW = new Date(2026, 8, 27, 10, 0, 0);

const at = (input: string, now = NOW) => {
  const parsed = parseQuickInput(input, now);
  return parsed.reminderTime ? toLocalDateTimeString(parsed.reminderTime) : null;
};

describe("parseNumber", () => {
  it("parses arabic and chinese numerals", () => {
    expect(parseNumber("15")).toBe(15);
    expect(parseNumber("两")).toBe(2);
    expect(parseNumber("十")).toBe(10);
    expect(parseNumber("十五")).toBe(15);
    expect(parseNumber("二十三")).toBe(23);
    expect(parseNumber("三十")).toBe(30);
    expect(parseNumber("一二三")).toBeNull();
    expect(parseNumber("abc")).toBeNull();
  });
});

describe("parseQuickInput one-time reminders", () => {
  it("parses day words with period and clock", () => {
    const parsed = parseQuickInput("明天下午3点 交周报", NOW);
    expect(parsed.title).toBe("交周报");
    expect(toLocalDateTimeString(parsed.reminderTime!)).toBe("2026-09-28T15:00:00");
    expect(parsed.recurring).toBeNull();
    expect(parsed.matches).toEqual(["明天", "下午3点"]);
  });

  it("handles half hours, quarters and minutes", () => {
    expect(at("后天上午9点半 体检")).toBe("2026-09-29T09:30:00");
    expect(at("今天晚上8点一刻 看书")).toBe("2026-09-27T20:15:00");
    expect(at("明天10点20分 开会")).toBe("2026-09-28T10:20:00");
    expect(at("明天 17:45 下班打卡")).toBe("2026-09-28T17:45:00");
    expect(at("明天下午3:30 评审")).toBe("2026-09-28T15:30:00");
  });

  it("uses period defaults and day-word periods", () => {
    expect(at("今晚 给妈妈打电话")).toBe("2026-09-27T20:00:00");
    expect(at("明早 跑步")).toBe("2026-09-28T09:00:00");
    expect(at("今晚8点 追剧")).toBe("2026-09-27T20:00:00");
    expect(at("明早7点 赶飞机")).toBe("2026-09-28T07:00:00");
    expect(at("明天 买菜")).toBe("2026-09-28T09:00:00");
    expect(at("明天中午 吃饭")).toBe("2026-09-28T12:00:00");
  });

  it("treats bare 1–6 o'clock as afternoon and rolls past times to tomorrow", () => {
    expect(at("3点 开会")).toBe("2026-09-27T15:00:00");
    expect(at("9点 开会")).toBe("2026-09-28T09:00:00");
    expect(at("凌晨2点 看比赛")).toBe("2026-09-28T02:00:00");
  });

  it("parses relative times", () => {
    expect(at("30分钟后 关火")).toBe("2026-09-27T10:30:00");
    expect(at("半小时后 取快递")).toBe("2026-09-27T10:30:00");
    expect(at("两个小时后 喝水")).toBe("2026-09-27T12:00:00");
    expect(at("一个半小时后 出门")).toBe("2026-09-27T11:30:00");
    expect(at("3天后 还书")).toBe("2026-09-30T09:00:00");
  });

  it("parses weekdays relative to today (Sunday)", () => {
    expect(at("周五 交报告")).toBe("2026-10-02T09:00:00");
    expect(at("星期一下午2点 周会")).toBe("2026-09-28T14:00:00");
    expect(at("下周三 复盘")).toBe("2026-09-30T09:00:00");
    expect(at("周日晚上 总结")).toBe("2026-09-27T20:00:00");
    // 周三：本周三已过，“周一”指下周一；“下周一”同样是下周一。
    const wednesday = new Date(2026, 8, 30, 10, 0, 0);
    expect(at("周一 例会", wednesday)).toBe("2026-10-05T09:00:00");
    expect(at("下周一 例会", wednesday)).toBe("2026-10-05T09:00:00");
    expect(at("这周五 例会", wednesday)).toBe("2026-10-02T09:00:00");
  });

  it("parses explicit dates", () => {
    expect(at("10月1日 国庆出游")).toBe("2026-10-01T09:00:00");
    expect(at("9月1日 开学")).toBe("2027-09-01T09:00:00");
    expect(at("2026-12-31 20:00 跨年")).toBe("2026-12-31T20:00:00");
    expect(at("15号 下午 交房租")).toBe("2026-10-15T15:00:00");
    expect(at("下个月5号 还信用卡")).toBe("2026-10-05T09:00:00");
    expect(at("30号 交水电费")).toBe("2026-09-30T09:00:00");
  });

  it("does not treat unrelated numbers as dates", () => {
    const parsed = parseQuickInput("去3号楼 取资料", NOW);
    expect(parsed.reminderTime).toBeNull();
    expect(parsed.title).toBe("去3号楼 取资料");
  });

  it("leaves plain text untouched", () => {
    const parsed = parseQuickInput("  写周报  ", NOW);
    expect(parsed).toMatchObject({ title: "写周报", reminderTime: null, recurring: null, tags: [], priority: 0 });
  });

  it("strips leading 提醒我", () => {
    expect(parseQuickInput("明天9点提醒我交电费", NOW).title).toBe("交电费");
  });
});

describe("parseQuickInput tags and priority", () => {
  it("extracts tags and priority markers", () => {
    const parsed = parseQuickInput("交周报 #工作 #周报 #工作 !高", NOW);
    expect(parsed.title).toBe("交周报");
    expect(parsed.tags).toEqual(["工作", "周报"]);
    expect(parsed.priority).toBe(3);
  });

  it("supports !! / !!! / numeric priority and full-width marks", () => {
    expect(parseQuickInput("a !!", NOW).priority).toBe(2);
    expect(parseQuickInput("a !!!", NOW).priority).toBe(3);
    expect(parseQuickInput("a !1", NOW).priority).toBe(1);
    expect(parseQuickInput("a ！中 ＃生活", NOW)).toMatchObject({ priority: 2, tags: ["生活"], title: "a" });
  });

  it("ignores exclamation inside words and # without a leading space", () => {
    const parsed = parseQuickInput("Hurry! issue#12", NOW);
    expect(parsed.priority).toBe(0);
    expect(parsed.tags).toEqual([]);
    expect(parsed.title).toBe("Hurry! issue#12");
  });
});

describe("parseQuickInput recurring rules", () => {
  it("parses daily and workday rules", () => {
    const daily = parseQuickInput("每天早上8点 吃药", NOW);
    expect(daily.reminderTime).toBeNull();
    expect(daily.recurring).toMatchObject({ mode: "DAILY", scheduleTime: "08:00", description: "吃药" });

    const workday = parseQuickInput("工作日 9:00 打卡", NOW);
    expect(workday.recurring).toMatchObject({ mode: "WORKDAY", scheduleTime: "09:00", description: "打卡" });
  });

  it("parses weekly rules with lists and ranges", () => {
    expect(parseQuickInput("每周五 17:30 写周报", NOW).recurring).toMatchObject({
      mode: "WEEKLY",
      scheduleWeekdays: 0b0010000,
      scheduleTime: "17:30",
      description: "写周报"
    });
    expect(parseQuickInput("每周一三五 晚上7点 健身", NOW).recurring).toMatchObject({
      scheduleWeekdays: 0b0010101,
      scheduleTime: "19:00"
    });
    expect(parseQuickInput("每周一到周五 站会", NOW).recurring).toMatchObject({
      scheduleWeekdays: 0b0011111,
      scheduleTime: "09:00"
    });
    expect(parseQuickInput("每周末 大扫除", NOW).recurring).toMatchObject({ scheduleWeekdays: 0b1100000 });
    expect(parseQuickInput("每周日 备份", NOW).recurring).toMatchObject({ scheduleWeekdays: 0b1000000 });
  });

  it("parses monthly and interval rules", () => {
    expect(parseQuickInput("每月15号 交房租", NOW).recurring).toMatchObject({
      mode: "MONTHLY",
      scheduleDay: 15,
      description: "交房租"
    });
    expect(parseQuickInput("每隔45分钟 起来活动", NOW).recurring).toMatchObject({
      mode: "INTERVAL_RANGE",
      intervalMinutes: 45
    });
    expect(parseQuickInput("每小时 喝水", NOW).recurring).toMatchObject({ intervalMinutes: 60 });
    expect(parseQuickInput("每半小时 看一眼", NOW).recurring).toMatchObject({ intervalMinutes: 30 });
  });
});

describe("describeParsedSchedule", () => {
  it("describes one-time and recurring results", () => {
    expect(describeParsedSchedule(parseQuickInput("明天下午3点 a", NOW), NOW)).toBe("明天 15:00");
    expect(describeParsedSchedule(parseQuickInput("30分钟后 a", NOW), NOW)).toBe("今天 10:30");
    expect(describeParsedSchedule(parseQuickInput("10月1日 a", NOW), NOW)).toBe("10月1日 周四 09:00");
    expect(describeParsedSchedule(parseQuickInput("每周一三五 19:00 a", NOW), NOW)).toBe("周一、三、五 19:00");
    expect(describeParsedSchedule(parseQuickInput("a", NOW), NOW)).toBe("");
  });
});

describe("parseRescheduleTime", () => {
  const now = new Date(2026, 9, 2, 10, 0); // 2026-10-02 周五 10:00
  it("returns a one-off time", () => {
    expect(parseRescheduleTime("明天下午3点", now).time).toEqual(new Date(2026, 9, 3, 15, 0));
    expect(parseRescheduleTime("30分钟后", now).time).toEqual(new Date(2026, 9, 2, 10, 30));
    expect(parseRescheduleTime("", now)).toEqual({ time: null, error: null });
  });
  it("explains why an input cannot be used", () => {
    expect(parseRescheduleTime("每天9点", now).error).toMatch("循环");
    expect(parseRescheduleTime("随便", now).error).toMatch("没有识别出时间");
    expect(parseRescheduleTime("2026-10-01 09:00", now).error).toMatch("已经过去");
  });
});

describe("month-end recurring rules", () => {
  const now = new Date(2026, 9, 2, 10, 0);
  it("recognises last day and last workday of the month", () => {
    const lastDay = parseQuickInput("每月最后一天晚上8点 交房租 #生活", now);
    expect(lastDay.recurring?.mode).toBe("MONTHLY_LAST_DAY");
    expect(lastDay.recurring?.scheduleTime).toBe("20:00");
    expect(lastDay.title).toBe("交房租");
    expect(lastDay.tags).toEqual(["生活"]);
    expect(describeParsedSchedule(lastDay, now)).toBe("每月最后一天 20:00");

    const lastWorkday = parseQuickInput("每月最后一个工作日 17:00 提交报销", now);
    expect(lastWorkday.recurring?.mode).toBe("MONTHLY_LAST_WORKDAY");
    expect(lastWorkday.recurring?.scheduleTime).toBe("17:00");
    expect(lastWorkday.title).toBe("提交报销");

    expect(parseQuickInput("每月月底 9点 对账", now).recurring?.mode).toBe("MONTHLY_LAST_DAY");
    // 原有写法不受影响。
    expect(parseQuickInput("每月15号 9点 还信用卡", now).recurring?.mode).toBe("MONTHLY");
    expect(parseQuickInput("工作日 9点 站会", now).recurring?.mode).toBe("WORKDAY");
  });
});

describe("due time and lead", () => {
  const now = new Date(2026, 9, 2, 10, 0); // 周五
  it("treats a time followed by 前 as the due time", () => {
    const parsed = parseQuickInput("下周三下午3点前交周报 #工作", now);
    expect(parsed.dueTime).toEqual(new Date(2026, 9, 7, 15, 0));
    expect(parsed.reminderTime).toEqual(new Date(2026, 9, 7, 15, 0));
    expect(parsed.title).toBe("交周报");
    expect(describeParsedSchedule(parsed, now)).toBe("截止 10月7日 周三 15:00");
  });

  it("applies 提前 N to the reminder", () => {
    const parsed = parseQuickInput("明天18:00截止 提交报销 提前1小时提醒", now);
    expect(parsed.dueTime).toEqual(new Date(2026, 9, 3, 18, 0));
    expect(parsed.reminderTime).toEqual(new Date(2026, 9, 3, 17, 0));
    expect(parsed.leadMinutes).toBe(60);
    expect(parsed.title).toBe("提交报销");
    expect(describeParsedSchedule(parsed, now)).toBe("截止 明天 18:00 · 提前 1 小时提醒");
    expect(parseQuickInput("截止 10月8日 9点 交材料 提前1天", now).reminderTime).toEqual(new Date(2026, 9, 7, 9, 0));
  });

  it("keeps plain reminders and words like 前台 unchanged", () => {
    const plain = parseQuickInput("明天下午3点 交周报", now);
    expect(plain.dueTime).toBeNull();
    expect(plain.reminderTime).toEqual(new Date(2026, 9, 3, 15, 0));
    const desk = parseQuickInput("下午3点前台取快递", now);
    expect(desk.dueTime).toBeNull();
    expect(desk.title).toBe("前台取快递");
  });
});

describe("parseQuickInput projects and end conditions (v2.2)", () => {
  it("extracts one @project alongside tags and priority", () => {
    const parsed = parseQuickInput("明天下午3点 买瓷砖 @装修 #采购 !高 @别的", NOW);
    expect(parsed).toMatchObject({ title: "买瓷砖 @别的", project: "装修", tags: ["采购"], priority: 3 });
    expect(parseQuickInput("写周报", NOW).project).toBe("");
    // 词中的 @（如邮箱）不算项目。
    expect(parseQuickInput("发邮件给 a@b.com", NOW)).toMatchObject({ title: "发邮件给 a@b.com", project: "" });
  });

  it("recognises repeat counts after a recurring rule", () => {
    for (const input of ["每天8点 吃药 共7次", "每天8点 吃药 重复七次", "每天8点 吃药 7次后停止"]) {
      const parsed = parseQuickInput(input, NOW);
      expect(parsed.title).toBe("吃药");
      expect(parsed.recurring).toMatchObject({ mode: "DAILY", scheduleTime: "08:00", count: 7, endsOn: "" });
    }
    expect(describeParsedSchedule(parseQuickInput("每天8点 吃药 共7次", NOW), NOW)).toBe("每天 08:00 · 共 7 次");
  });

  it("recognises end dates after a recurring rule", () => {
    const end = (input: string) => parseQuickInput(input, NOW).recurring?.endsOn;
    expect(end("每周一 9点 例会 到12月31日")).toBe("2026-12-31");
    expect(end("每天 打卡 直到 2027-01-31 为止")).toBe("2027-01-31");
    expect(end("工作日 9点 站会 到年底")).toBe("2026-12-31");
    expect(end("每天 喝水 到月底")).toBe("2026-09-30");
    // 没写年份且已过：指明年的这一天。
    expect(end("每天 跑步 到3月1号")).toBe("2027-03-01");
    expect(end("每天 跑步 到2月30日")).toBe("");
    const parsed = parseQuickInput("每周一 9点 例会 到12月31日 共10次", NOW);
    expect(parsed.title).toBe("例会");
    expect(parsed.recurring).toMatchObject({ endsOn: "2026-12-31", count: 10 });
    expect(describeParsedSchedule(parsed, NOW)).toBe("周一 09:00 · 到 12月31日 · 共 10 次");
  });

  it("leaves 到 in one-time tasks alone", () => {
    const parsed = parseQuickInput("明天9点 到财务处交报销单 共3张", NOW);
    expect(parsed.recurring).toBeNull();
    expect(parsed.title).toBe("到财务处交报销单 共3张");
  });
});

describe("v3.2.0 新重复规则与提前量", () => {
  it("农历：带前缀或一眼能看出是农历的写法", () => {
    expect(parseQuickInput("农历八月十五 20点 赏月", NOW).recurring).toMatchObject({
      mode: "LUNAR_YEARLY",
      scheduleMonth: 8,
      scheduleDay: 15,
      lunarLeap: false,
      scheduleTime: "20:00",
      description: "赏月"
    });
    expect(parseQuickInput("每年农历正月初一 拜年", NOW).recurring).toMatchObject({ scheduleMonth: 1, scheduleDay: 1 });
    expect(parseQuickInput("腊月廿三小年 祭灶", NOW).recurring).toMatchObject({
      mode: "LUNAR_YEARLY",
      scheduleMonth: 12,
      scheduleDay: 23,
      description: "小年 祭灶"
    });
    expect(parseQuickInput("闰六月初一 外婆生日", NOW).recurring).toMatchObject({ scheduleMonth: 6, scheduleDay: 1, lunarLeap: true });
    expect(parseQuickInput("阴历十月初十 爷爷生日", NOW).recurring).toMatchObject({ scheduleMonth: 10, scheduleDay: 10 });
    expect(parseQuickInput("农历8月15 团圆饭", NOW).recurring).toMatchObject({ scheduleMonth: 8, scheduleDay: 15 });
    // 公历日期不当作农历。
    expect(parseQuickInput("10月20日 体检", NOW).recurring).toBeNull();
    expect(parseQuickInput("八月十五 赏月", NOW).recurring).toBeNull();
  });

  it("公历每年", () => {
    expect(parseQuickInput("每年3月15日 9点交车险", NOW).recurring).toMatchObject({
      mode: "YEARLY",
      scheduleMonth: 3,
      scheduleDay: 15,
      scheduleTime: "09:00",
      description: "交车险"
    });
    expect(parseQuickInput("每年 12-8 结婚纪念日", NOW).recurring).toMatchObject({ mode: "YEARLY", scheduleMonth: 12, scheduleDay: 8 });
    expect(parseQuickInput("每年2月30日 x", NOW).recurring).toBeNull();
  });

  it("每隔几周", () => {
    expect(parseQuickInput("隔周三 交周报", NOW).recurring).toMatchObject({
      mode: "EVERY_N_WEEKS",
      weekInterval: 2,
      scheduleWeekdays: 0b0000100,
      description: "交周报"
    });
    expect(parseQuickInput("每两周周一 10点 例会", NOW).recurring).toMatchObject({
      weekInterval: 2,
      scheduleWeekdays: 0b0000001,
      scheduleTime: "10:00"
    });
    expect(parseQuickInput("每2周的周一和周四 复盘", NOW).recurring).toMatchObject({ weekInterval: 2, scheduleWeekdays: 0b0001001 });
    expect(parseQuickInput("每隔一周的周五 打扫", NOW).recurring).toMatchObject({ weekInterval: 2, scheduleWeekdays: 0b0010000 });
    // 每周仍是普通每周。
    expect(parseQuickInput("每周三 交周报", NOW).recurring).toMatchObject({ mode: "WEEKLY" });
  });

  it("每隔几个月", () => {
    expect(parseQuickInput("每3个月15号 换滤芯", NOW).recurring).toMatchObject({
      mode: "EVERY_N_MONTHS",
      monthInterval: 3,
      scheduleDay: 15,
      description: "换滤芯"
    });
    expect(parseQuickInput("每季度15号 报税", NOW).recurring).toMatchObject({ monthInterval: 3, scheduleDay: 15 });
    expect(parseQuickInput("每半年1号 体检", NOW).recurring).toMatchObject({ monthInterval: 6, scheduleDay: 1 });
    expect(parseQuickInput("每隔两个月1号 理发", NOW).recurring).toMatchObject({ monthInterval: 3 });
    expect(parseQuickInput("每月15号 交房租", NOW).recurring).toMatchObject({ mode: "MONTHLY" });
  });

  it("循环提醒的提前天数", () => {
    const birthday = parseQuickInput("农历八月十五 妈妈生日 提前3天", NOW);
    expect(birthday.recurring).toMatchObject({ mode: "LUNAR_YEARLY", advanceDays: 3, description: "妈妈生日" });
    expect(describeParsedSchedule(birthday, NOW)).toBe("每年农历八月十五 09:00 · 提前 3 天");
    // 每天不支持提前提醒：保留在标题里。
    const daily = parseQuickInput("每天8点 吃药 提前3天", NOW);
    expect(daily.recurring?.advanceDays).toBe(0);
    expect(daily.title).toContain("提前3天");
  });

  it("待办的多次提醒", () => {
    const now = new Date(2026, 9, 2, 10, 0);
    const parsed = parseQuickInput("明天15点开会 提前1小时和10分钟提醒", now);
    expect(parsed.dueTime).toEqual(new Date(2026, 9, 3, 15, 0));
    expect(parsed.reminderOffsets).toEqual([60, 10]);
    expect(parsed.leadMinutes).toBe(60);
    expect(parsed.reminderTime).toEqual(new Date(2026, 9, 3, 14, 0));
    expect(parsed.title).toBe("开会");
    expect(describeParsedSchedule(parsed, now)).toBe("截止 明天 15:00 · 提前 1 小时、10 分钟提醒");
    // 单个提前量仍是单次提醒。
    expect(parseQuickInput("明天15点开会 提前1小时", now).reminderOffsets).toBeNull();
  });

  it("描述新规则", () => {
    expect(describeParsedSchedule(parseQuickInput("每年3月15日 a", NOW), NOW)).toBe("每年 3 月 15 日 09:00");
    expect(describeParsedSchedule(parseQuickInput("隔周三 a", NOW), NOW)).toBe("每 2 周的周三 09:00");
    expect(describeParsedSchedule(parseQuickInput("每季度15号 a", NOW), NOW)).toBe("每季度 15 日 09:00");
    expect(describeParsedSchedule(parseQuickInput("闰六月初一 a", NOW), NOW)).toBe("每年农历闰六月初一 09:00");
  });
});
