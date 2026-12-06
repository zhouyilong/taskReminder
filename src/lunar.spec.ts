import { describe, expect, it } from "vitest";
import { LUNAR_DAY_OPTIONS, LUNAR_MONTH_OPTIONS, lunarDayName, lunarDayLabel, lunarMonthName, lunarYearOf } from "./lunar";

describe("农历月日名", () => {
  it("月名与闰月", () => {
    expect(lunarMonthName(1)).toBe("正月");
    expect(lunarMonthName(6, true)).toBe("闰六月");
    expect(lunarMonthName(11)).toBe("冬月");
    expect(lunarMonthName(12)).toBe("腊月");
    expect(lunarMonthName(13)).toBe("");
  });

  it("日名", () => {
    expect([1, 9, 10, 11, 15, 19, 20, 21, 23, 29, 30].map(lunarDayName)).toEqual([
      "初一",
      "初九",
      "初十",
      "十一",
      "十五",
      "十九",
      "二十",
      "廿一",
      "廿三",
      "廿九",
      "三十"
    ]);
    expect(lunarDayName(0)).toBe("");
    expect(lunarDayName(31)).toBe("");
  });

  it("选项列表", () => {
    expect(LUNAR_MONTH_OPTIONS).toHaveLength(12);
    expect(LUNAR_DAY_OPTIONS).toHaveLength(30);
    expect(LUNAR_DAY_OPTIONS[14]).toEqual({ value: 15, label: "十五" });
  });
});

describe("农历年", () => {
  it("春节前仍属上一农历年", () => {
    expect(lunarYearOf("2026-02-16T09:00:00")).toBe(2025);
    expect(lunarYearOf("2026-02-17")).toBe(2026);
    expect(lunarYearOf("bad")).toBeNull();
  });
});

describe("日历的农历小字", () => {
  it("节日、月初月名与日名", () => {
    expect(lunarDayLabel(new Date(2026, 1, 17))).toEqual({ text: "春节", festival: true });
    expect(lunarDayLabel(new Date(2026, 1, 16))).toEqual({ text: "除夕", festival: true });
    expect(lunarDayLabel(new Date(2026, 8, 25))).toEqual({ text: "中秋", festival: true });
    expect(lunarDayLabel(new Date(2025, 6, 25))).toEqual({ text: "闰六月", festival: false });
    expect(lunarDayLabel(new Date(2026, 1, 18))).toEqual({ text: "初二", festival: false });
  });
});
