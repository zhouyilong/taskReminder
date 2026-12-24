import { describe, expect, it } from "vitest";
import {
  allDayReminder,
  bucketByDay,
  dayText,
  draftError,
  draftOf,
  emptyDraft,
  fieldsOf,
  groupTodos,
  moveTimes,
  patchBetween,
  personLabel,
  recentDone,
  reminderLabel,
  reminderPresets,
  reminderTargets,
  ruleText,
  switchDraft,
  timesPatch,
  whenText
} from "./logic";
import { parseFamilyInput } from "./quick";
import type { FamilyBoard, FamilyEntry, FamilyOccurrenceRow, FamilyPerson } from "./types";

const person = (id: string, name: string, extra: Partial<FamilyPerson> = {}): FamilyPerson => ({
  id,
  userId: `u-${id}`,
  name,
  color: "blue",
  leftAt: null,
  seq: 1,
  deletedAt: null,
  ...extra
});
const dad = person("dad", "爸爸");
const mom = person("mom", "妈妈");
const kid = person("kid", "小明", { userId: null });
const people = [dad, mom, kid];

const entry = (extra: Partial<FamilyEntry> = {}): FamilyEntry => ({
  id: "e1",
  kind: "event",
  title: "看牙",
  location: "",
  note: "",
  noteRev: 0,
  startDate: "2026-12-26",
  startTime: "15:00",
  endDate: null,
  endTime: "16:30",
  rule: null,
  skippedDates: [],
  people: [],
  peopleChangedAt: null,
  peopleChangedBy: null,
  reminders: [30],
  scheduleChangedAt: "2026-12-20T00:00:00Z",
  seq: 1,
  createdBy: "dad",
  updatedBy: "dad",
  createdAt: "2026-12-20T00:00:00Z",
  updatedAt: "2026-12-20T00:00:00Z",
  deletedAt: null,
  ...extra
});
const row = (extra: Partial<FamilyOccurrenceRow> = {}): FamilyOccurrenceRow => ({
  spaceId: "s",
  entryId: "e1",
  occurrence: "once",
  startDate: "2026-12-26",
  endDate: "2026-12-26",
  doneBy: null,
  doneAt: null,
  missed: false,
  remindAt: [],
  mine: true,
  ...extra
});
const TODAY = "2026-12-23"; // 周三

describe("文字说明", () => {
  it("日期与时间", () => {
    expect(dayText("2026-12-23", TODAY)).toBe("今天");
    expect(dayText("2027-01-02", TODAY)).toBe("2027年1月2日");
    expect(whenText(entry(), "2026-12-26", "2026-12-26", TODAY)).toBe("12月26日 15:00–16:30");
    expect(whenText(entry({ startTime: "22:00", endTime: "08:00" }), "2026-12-24", "2026-12-25", TODAY)).toBe("明天 22:00 – 后天 08:00");
    expect(whenText(entry({ startTime: null, endTime: null }), "2026-12-23", null, TODAY)).toBe("今天");
  });

  it("重复规则", () => {
    const rule = { freq: "weekly" as const, interval: 1, weekdays: [3, 5], until: null };
    expect(ruleText(rule, "2026-12-23")).toBe("每周三、五");
    expect(ruleText({ ...rule, weekdays: [1, 2, 3, 4, 5] }, "2026-12-23")).toBe("每周一至周五");
    expect(ruleText({ ...rule, interval: 2, until: "2027-01-31" }, "2026-12-23")).toBe("每 2 周 周三、五，到 2027-01-31");
    expect(ruleText({ ...rule, freq: "monthly", interval: 3 }, "2026-12-23")).toBe("每 3 个月 23 日");
    expect(ruleText({ ...rule, freq: "lunarYearly" }, "2026-12-23", "八月十五")).toBe("每年农历 八月十五");
  });

  it("提醒", () => {
    expect(reminderPresets(true).map(value => reminderLabel(value, true))).toEqual(["当天 09:00", "前一天 20:00", "提前 3 天 09:00"]);
    expect(reminderPresets(false).map(value => reminderLabel(value, false))).toEqual(["准时", "提前 10 分钟", "提前 30 分钟", "提前 1 小时", "提前 1 天"]);
    expect(allDayReminder(0, "09:00")).toBe(-540);
    expect(allDayReminder(1, "20:00")).toBe(240);
    // 当天 0 点与前一天 0 点。
    expect(reminderLabel(0, true)).toBe("当天 00:00");
    expect(reminderLabel(1440, true)).toBe("前一天 00:00");
  });
});

describe("提醒谁", () => {
  it("只算有账号且还在家的，一个都没有时为全家", () => {
    expect(reminderTargets(["mom", "kid"], people).map(p => p.id)).toEqual(["mom"]);
    expect(reminderTargets(["kid"], people).map(p => p.id)).toEqual(["dad", "mom"]);
    expect(reminderTargets([], people).map(p => p.id)).toEqual(["dad", "mom"]);
    const left = { ...mom, leftAt: "2026-12-01T00:00:00Z" };
    expect(reminderTargets(["mom"], [dad, left, kid]).map(p => p.id)).toEqual(["dad"]);
    expect(personLabel(left)).toBe("妈妈（已退出）");
  });
});

describe("改期", () => {
  const times = { startDate: "2026-12-26", startTime: "15:20", endDate: null, endTime: "16:30" };
  it("平移日期，保留时间与跨度", () => {
    expect(moveTimes(times, 2)).toEqual({ ...times, startDate: "2026-12-28" });
    const trip = { startDate: "2026-12-26", startTime: null, endDate: "2026-12-28", endTime: null };
    expect(moveTimes(trip, 6)).toEqual({ ...trip, startDate: "2027-01-01", endDate: "2027-01-03" });
    expect(moveTimes(trip, 1, 9)).toEqual({ ...trip, startDate: "2026-12-27", endDate: "2026-12-29" });
  });
  it("拖到时段：保留分钟与时长，过了午夜算到第二天", () => {
    expect(moveTimes(times, 0, 9)).toEqual({ startDate: "2026-12-26", startTime: "09:20", endDate: null, endTime: "10:30" });
    expect(moveTimes(times, 0, 23)).toEqual({ startDate: "2026-12-26", startTime: "23:20", endDate: "2026-12-27", endTime: "00:30" });
    expect(moveTimes(times, 1, null)).toEqual({ startDate: "2026-12-27", startTime: null, endDate: null, endTime: null });
  });
  it("只传有变化的，结束日期总是带上", () => {
    expect(timesPatch(times, moveTimes(times, 1))).toEqual({ startDate: "2026-12-27", endDate: null });
    expect(timesPatch(times, times)).toEqual({});
  });
});

describe("日历归类", () => {
  it("跨天的每天都有，全天在前", () => {
    const entries = new Map([
      ["e1", entry()],
      ["trip", entry({ id: "trip", startTime: null, endTime: null, endDate: "2026-12-27" })]
    ]);
    const rows = [row(), row({ entryId: "trip", startDate: "2026-12-25", endDate: "2026-12-27" })];
    const buckets = bucketByDay(rows, id => entries.get(id), "2026-12-26", "2026-12-31");
    expect([...buckets.keys()].sort()).toEqual(["2026-12-26", "2026-12-27"]);
    expect(buckets.get("2026-12-26")!.map(item => [item.entry.id, item.index, item.allDay])).toEqual([
      ["trip", 1, true],
      ["e1", 0, false]
    ]);
  });
});

describe("待办", () => {
  it("分组与最近完成", () => {
    const todos = ["a", "b", "c", "d"].map(id => entry({ id, kind: "todo" }));
    const entryOf = (id: string) => todos.find(item => item.id === id);
    const base = { spaceId: "s", occurrence: "once", mine: true };
    const groups = groupTodos(
      [
        { ...base, entryId: "a", date: "2026-12-23", overdue: true },
        { ...base, entryId: "b", date: "2026-12-23", overdue: false },
        { ...base, entryId: "c", date: "2026-12-30", overdue: false },
        { ...base, entryId: "d", date: null, overdue: false },
        { ...base, entryId: "gone", date: null, overdue: false }
      ],
      entryOf,
      TODAY
    );
    expect(groups.map(group => [group.key, group.items.length])).toEqual([["overdue", 1], ["today", 1], ["later", 1], ["undated", 1]]);
    const board = {
      completions: [
        { entryId: "a", occurrence: "2026-12-20", doneBy: "mom", doneAt: "2026-12-20T10:00:00Z", seq: 1 },
        { entryId: "b", occurrence: "once", doneBy: "dad", doneAt: "2026-12-22T10:00:00Z", seq: 2 },
        { entryId: "c", occurrence: "once", doneBy: null, doneAt: null, seq: 3 },
        { entryId: "d", occurrence: "once", doneBy: "dad", doneAt: "2026-12-01T10:00:00Z", seq: 4 }
      ]
    } as FamilyBoard;
    expect(recentDone(board, entryOf, "2026-12-16T00:00:00Z").map(item => [item.entry.id, item.date])).toEqual([
      ["b", "2026-12-26"],
      ["a", "2026-12-20"]
    ]);
  });
});

describe("编辑草稿", () => {
  it("只提交改过的字段", () => {
    const before = draftOf(entry());
    expect(patchBetween(fieldsOf(before), fieldsOf({ ...before, title: " 看牙医 " }))).toEqual({ title: "看牙医" });
    expect(patchBetween(fieldsOf(before), fieldsOf({ ...before, startDate: "2026-12-27" }))).toEqual({ startDate: "2026-12-27", endDate: null });
    expect(patchBetween(fieldsOf(before), fieldsOf({ ...before, allDay: true, reminders: [-540] }))).toEqual({
      startTime: null,
      endTime: null,
      reminders: [-540]
    });
  });
  it("改成待办时去掉地点与结束时间，去掉日期时没有提醒与重复", () => {
    const fields = fieldsOf({ ...draftOf(entry({ location: "口腔医院" })), kind: "todo", startDate: "", freq: "daily" });
    expect(fields).toMatchObject({ location: "", startDate: null, startTime: null, endTime: null, rule: null, reminders: [] });
  });
  it("检查", () => {
    const draft = { ...emptyDraft("event", "2026-12-26"), title: "旅行" };
    expect(draftError(draft)).toBe("");
    expect(draftError({ ...draft, startDate: "" })).toBe("日程需要日期");
    expect(draftError({ ...draft, endDate: "2026-12-20" })).toBe("结束日期不能早于开始日期");
    expect(draftError({ ...draft, allDay: false, startTime: "10:00", endTime: "09:00" })).toBe("结束时间需晚于开始时间");
    expect(draftError({ ...draft, allDay: false, startTime: "10:00", endDate: "2026-12-27" })).toBe("请填写结束时间");
    expect(draftError({ ...draft, kind: "todo", startDate: "" })).toBe("");
  });
  it("切换“只改这一次 / 全部”保留改过的内容，日期换成对应范围的", () => {
    const series = entry({ rule: { freq: "daily", interval: 1, weekdays: [], until: null } });
    const one = draftOf(series, { startDate: "2026-12-30", endDate: "2026-12-30" });
    expect(one).toMatchObject({ startDate: "2026-12-30", freq: "" });
    const next = switchDraft(one, { ...one, title: "换药", startTime: "10:00" }, draftOf(series));
    expect(next).toMatchObject({ title: "换药", startTime: "10:00", startDate: "2026-12-26", freq: "daily" });
  });
});

describe("快速添加", () => {
  const now = new Date(2026, 11, 23, 10, 0);
  const parse = (text: string, extra: { defaultDate?: string; kind?: "event" | "todo" } = {}) => parseFamilyInput(text, { people, now, ...extra });

  it("时间与家人", () => {
    expect(parse("周六下午3点 带小明看牙")).toMatchObject({
      title: "带小明看牙",
      kind: "todo",
      startDate: "2026-12-26",
      startTime: "15:00",
      people: ["kid"],
      reminders: [0]
    });
    expect(parse("@妈妈 明天买菜")).toMatchObject({ title: "买菜", people: ["mom"], startDate: "2026-12-24", startTime: null, reminders: [-540] });
    expect(parse("倒垃圾")).toMatchObject({ kind: "todo", startDate: null, reminders: [], people: [] });
  });

  it("一个字的名称只认“@”，不和“周六”“周报”混淆", () => {
    const zhou = person("zhou", "周");
    const only = (text: string) => parseFamilyInput(text, { people: [zhou, kid], now });
    expect(only("周六下午3点 带小明写周报").people).toEqual(["kid"]);
    expect(only("@周 周六 取快递")).toMatchObject({ people: ["zhou"], title: "取快递", startDate: "2026-12-26" });
  });

  it("时间段与全天是日程", () => {
    expect(parse("周六下午3点到5点 家长会")).toMatchObject({ kind: "event", title: "家长会", startTime: "15:00", endTime: "17:00", reminders: [30] });
    expect(parse("明天9:30-11:00 体检")).toMatchObject({ kind: "event", startDate: "2026-12-24", startTime: "09:30", endTime: "11:00" });
    expect(parse("明天上午11点到1点 吃饭")).toMatchObject({ startTime: "11:00", endTime: "13:00" });
    expect(parse("1月1日到3日 去外婆家")).toMatchObject({ kind: "event", title: "去外婆家", startDate: "2027-01-01", endDate: "2027-01-03", startTime: null });
    expect(parse("后天全天 大扫除")).toMatchObject({ kind: "event", startDate: "2026-12-25", startTime: null, title: "大扫除" });
  });

  it("没说日期时用日历上选中的那天", () => {
    expect(parse("下午3点 看牙", { defaultDate: "2026-12-30" })).toMatchObject({ startDate: "2026-12-30", startTime: "15:00" });
    expect(parse("交电费", { defaultDate: "2026-12-30" })).toMatchObject({ startDate: "2026-12-30", startTime: null });
    expect(parse("明天交电费", { defaultDate: "2026-12-30" })).toMatchObject({ startDate: "2026-12-24" });
    expect(parse("30分钟后 关火", { defaultDate: "2026-12-30" })).toMatchObject({ startDate: "2026-12-23", startTime: "10:30" });
  });

  it("手动指定类型", () => {
    expect(parse("看电影", { kind: "event" })).toMatchObject({ kind: "event", startDate: "2026-12-23", startTime: null });
    expect(parse("明天3点到5点 打扫", { kind: "todo" })).toMatchObject({ kind: "todo", endTime: null });
  });

  it("重复", () => {
    expect(parse("每周三、五 下午4点半 接小明")).toMatchObject({
      title: "接小明",
      startDate: "2026-12-23",
      startTime: "16:30",
      rule: { freq: "weekly", weekdays: [3, 5], interval: 1 }
    });
    // 今天的 8 点已经过了。
    expect(parse("每天早上8点 吃药")).toMatchObject({ startDate: "2026-12-24", startTime: "08:00", rule: { freq: "daily" } });
    expect(parse("每月15日 交房租")).toMatchObject({ startDate: "2027-01-15", startTime: null, rule: { freq: "monthly" }, reminders: [-540] });
    expect(parse("每年农历八月十五 赏月")).toMatchObject({ startDate: "2027-09-15", rule: { freq: "lunarYearly" } });
    expect(parse("每周一到周五 送孩子")).toMatchObject({ kind: "todo", rule: { freq: "weekly", weekdays: [1, 2, 3, 4, 5] }, endDate: null });
    expect(parse("每2小时 喝水").warning).toContain("不支持");
  });

  it("提醒与原样保留的符号", () => {
    expect(parse("明天下午3点 开会 提前1小时提醒")).toMatchObject({ reminders: [60], startTime: "15:00" });
    expect(parse("买 #3 电池!")).toMatchObject({ title: "买 #3 电池!" });
  });
});
