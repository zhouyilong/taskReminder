import { describe, expect, it } from "vitest";
import { countdownChipClass, daysUntil, dueCountdown, recurringCountdown } from "./countdown";

const now = new Date(2026, 11, 9, 23, 30); // 2026-12-09 23:30

describe("倒数天数", () => {
  it("按日历日计算，与钟点无关", () => {
    expect(daysUntil("2026-12-09T23:59:00", now)).toBe(0);
    expect(daysUntil("2026-12-10T00:01:00", now)).toBe(1);
    expect(daysUntil("2026-12-31", now)).toBe(22);
    expect(daysUntil("2026-12-01T09:00:00", now)).toBe(-8);
    expect(daysUntil(null, now)).toBeNull();
    expect(daysUntil("bad", now)).toBeNull();
  });

  it("待办截止的文案与颜色", () => {
    const at = (dueAt: string | null) => dueCountdown({ dueAt }, now);
    expect(at("2026-12-07T18:00:00")).toEqual({ label: "已逾期 2 天", tone: "overdue", days: -2 });
    expect(at("2026-12-09T08:00:00")?.label).toBe("今天到期");
    expect(at("2026-12-10T08:00:00")?.label).toBe("明天到期");
    expect(at("2026-12-14T08:00:00")).toEqual({ label: "还剩 5 天", tone: "soon", days: 5 });
    expect(at("2027-01-09T08:00:00")).toEqual({ label: "还剩 31 天", tone: "later", days: 31 });
    expect(at(null)).toBeNull();
    expect(countdownChipClass(at("2026-12-07T18:00:00"))).toBe("is-overdue");
    expect(countdownChipClass(at("2026-12-14T08:00:00"))).toBe("is-upcoming");
    expect(countdownChipClass(at("2027-01-09T08:00:00"))).toBe("");
  });

  it("循环提醒只对周期不少于一个月的模式显示", () => {
    const base = { repeatMode: "YEARLY" as const, nextTrigger: "2026-12-21T09:00:00", isPaused: false };
    expect(recurringCountdown(base, now)).toBe("12 天后");
    expect(recurringCountdown({ ...base, nextTrigger: "2026-12-10T09:00:00" }, now)).toBe("明天");
    expect(recurringCountdown({ ...base, nextTrigger: "2026-12-09T23:50:00" }, now)).toBe("今天");
    expect(recurringCountdown({ ...base, repeatMode: "WEEKLY" }, now)).toBe("");
    expect(recurringCountdown({ ...base, isPaused: true }, now)).toBe("");
  });
});
