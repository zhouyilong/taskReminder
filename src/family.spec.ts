import { describe, expect, it } from "vitest";
import { bucketCalendarItems, groupItemsByHour } from "./calendar";
import { familyDayItems, familyMeta } from "./family";
import { buildTodayData, nowMarkerIndex } from "./timeline";
import { testBoard, testEntry, testRow } from "./workbench/apps/family/testing";
import type { Task } from "./types";

const NOW = "2026-12-24T12:00:00";
const board = testBoard([
  testEntry("看牙", { startDate: "2026-12-24", startTime: "15:00", endTime: "16:30", location: "口腔医院", people: ["mom", "kid"] }),
  testEntry("晨会", { startDate: "2026-12-24", startTime: "09:00" }),
  testEntry("出行", { startDate: "2026-12-23", endDate: "2026-12-25" }),
  testEntry("交费", { kind: "todo", startDate: "2026-12-24", startTime: "10:00", people: ["dad"] }),
  testEntry("买菜", { kind: "todo", startDate: "2026-12-24" }),
  testEntry("倒垃圾", { kind: "todo", startDate: "2026-12-01", rule: { freq: "daily", interval: 1, weekdays: [], until: null } })
]);
const rows = [
  testRow("看牙", "2026-12-24"),
  testRow("晨会", "2026-12-24"),
  testRow("出行", "2026-12-23", { endDate: "2026-12-25" }),
  testRow("交费", "2026-12-24"),
  testRow("买菜", "2026-12-24"),
  testRow("倒垃圾", "2026-12-23", { occurrence: "2026-12-23", missed: true }),
  testRow("倒垃圾", "2026-12-24", { occurrence: "2026-12-24", doneAt: "2026-12-24T01:00:00Z" })
];
const items = familyDayItems(rows, [board], "2026-12-23", "2026-12-24", NOW);
const on = (day: string, title: string) => items.find(item => item.day === day && item.entry.title === title)!;

describe("主窗口的家庭内容", () => {
  it("状态：没到、结束、逾期、完成、错过", () => {
    expect(on("2026-12-24", "看牙").state).toBe("upcoming");
    expect(on("2026-12-24", "晨会").state).toBe("past");
    expect(on("2026-12-24", "交费").state).toBe("overdue");
    expect(on("2026-12-24", "买菜").state).toBe("upcoming");
    expect(on("2026-12-24", "倒垃圾").state).toBe("done");
    expect(on("2026-12-23", "倒垃圾").state).toBe("past");
    // 跨天的看最后一天，不会第二天就算结束。
    expect(on("2026-12-23", "出行").state).toBe("upcoming");
  });

  it("颜色取第一位相关的人，说明写清是谁", () => {
    const tooth = on("2026-12-24", "看牙");
    expect(tooth.color).toBe("rose");
    expect(familyMeta(tooth, false)).toBe("15:00–16:30 · 口腔医院 · 妈妈、小明");
    expect(familyMeta(tooth, true)).toContain("我家");
    expect(on("2026-12-24", "交费").who).toBe("我");
    expect(on("2026-12-24", "出行").who).toBe("全家");
  });

  const task = { id: "t", description: "写周报", type: "ONE_TIME", status: "PENDING", createdAt: NOW, reminderTime: "2026-12-24T08:00:00" } as Task;
  const empty = { tasks: [task], completedTasks: [], recurringTasks: [], records: [], previews: [], family: items };

  it("日历：全天的排在最前，不进周视图的时段", () => {
    const day = bucketCalendarItems({ ...empty, now: new Date(NOW), startKey: "2026-12-24", endKey: "2026-12-24" }).get("2026-12-24")!;
    expect(day.map(item => item.title).slice(-4)).toEqual(["写周报", "晨会", "交费", "看牙"]);
    const allDay = day.findIndex(item => !item.family?.allDay);
    expect(day.slice(allDay).every(item => !item.family?.allDay)).toBe(true);
    expect([...groupItemsByHour(day).values()].flat().every(item => !item.family?.allDay)).toBe(true);
  });

  it("今天：列在时间线里但不计入数字；全天的在“现在”之前", () => {
    const today = buildTodayData({ ...empty, now: new Date(NOW) });
    expect(today.entries.filter(entry => entry.kind === "family")).toHaveLength(6);
    expect(today.summary).toMatchObject({ total: 1, overdue: 1, upcoming: 0 });
    expect(today.entries[0].family?.allDay).toBe(true);
    const marker = nowMarkerIndex(today.entries, new Date(NOW));
    expect(today.entries.slice(marker).map(entry => entry.title)).toEqual(["看牙"]);
  });
});
