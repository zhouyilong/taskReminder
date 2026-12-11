import { describe, expect, it } from "vitest";
import { addDays, addWorkdays, diffDays, flagWindowFor, parseDay, summarizeRange, weekdayName } from "./logic";

// 2026-12-28（周一）起 14 天：12-28~31 工作日，2027-01-01 元旦休、01-02/03 周末，01-04~08 工作日，
// 01-09 周六调休上班（示例数据），01-10 周日休。
const START = "2026-12-28";
const FLAGS = "1111" + "000" + "11111" + "1" + "0";

describe("工作日计算", () => {
  it("日期工具", () => {
    expect(parseDay("2026-02-30")).toBeNull();
    expect(parseDay("2026/12/01")).toBeNull();
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
    expect(diffDays("2026-12-28", "2027-01-10")).toBe(13);
    expect(weekdayName("2026-12-28")).toBe("周一");
  });

  it("区间统计", () => {
    expect(summarizeRange(START, "2027-01-10", FLAGS, START)).toEqual({
      natural: 14,
      workdays: 10,
      rest: 4,
      weekendRest: 3,
      holidayRest: 1,
      makeupWork: 1,
    });
    // 倒着选也一样；不含开始那天少一天。
    expect(summarizeRange("2027-01-10", START, FLAGS, START)?.natural).toBe(14);
    expect(summarizeRange(START, "2027-01-10", FLAGS, START, false)?.workdays).toBe(9);
    // 超出标记范围。
    expect(summarizeRange(START, "2027-02-01", FLAGS, START)).toBeNull();
  });

  it("加减工作日", () => {
    expect(addWorkdays("2026-12-31", 1, FLAGS, START)).toBe("2027-01-04");
    expect(addWorkdays("2026-12-31", 6, FLAGS, START)).toBe("2027-01-09");
    expect(addWorkdays("2027-01-04", -1, FLAGS, START)).toBe("2026-12-31");
    expect(addWorkdays("2027-01-04", 0, FLAGS, START)).toBe("2027-01-04");
    expect(addWorkdays("2027-01-08", 5, FLAGS, START)).toBeNull();
    expect(flagWindowFor("2026-12-28", 10)).toEqual({ start: "2026-12-28", days: 61 });
    expect(flagWindowFor("2026-12-28", -10)).toEqual({ start: "2026-10-29", days: 61 });
  });
});
