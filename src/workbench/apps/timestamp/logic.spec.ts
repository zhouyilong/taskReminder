import { describe, expect, it } from "vitest";
import { formatLocal, formatUtc, parseDateTime, parseTimestamp, relativeLabel } from "./logic";

describe("时间戳转换", () => {
  it("识别秒与毫秒", () => {
    expect(parseTimestamp("1796864400")).toEqual({ ok: true, ms: 1796864400000, unit: "s" });
    expect(parseTimestamp(" 1,796,864,400,000 ")).toEqual({ ok: true, ms: 1796864400000, unit: "ms" });
    expect(parseTimestamp("-86400")).toEqual({ ok: true, ms: -86400000, unit: "s" });
    expect(parseTimestamp("abc").ok).toBe(false);
    expect(parseTimestamp("").ok).toBe(false);
    expect(parseTimestamp("1".repeat(16)).ok).toBe(false);
  });

  it("格式化", () => {
    expect(formatUtc(1796864400000)).toBe("2026-12-10T01:00:00Z");
    expect(formatUtc(1796864400123)).toBe("2026-12-10T01:00:00.123Z");
    const local = new Date(2026, 11, 10, 9, 5, 7).getTime();
    expect(formatLocal(local)).toBe("2026-12-10 09:05:07 周四");
    expect(formatLocal(local, false)).toBe("2026-12-10 09:05:07");
  });

  it("解析日期时间", () => {
    expect(parseDateTime("2026-12-10 09:05")).toEqual({ ok: true, ms: new Date(2026, 11, 10, 9, 5).getTime() });
    expect(parseDateTime("2026/12/10")).toEqual({ ok: true, ms: new Date(2026, 11, 10).getTime() });
    expect(parseDateTime("2026-12-10T01:00:00Z")).toEqual({ ok: true, ms: 1796864400000 });
    expect(parseDateTime("2026-12-10T09:00:00+08:00")).toEqual({ ok: true, ms: 1796864400000 });
    expect(parseDateTime("2026-02-30").ok).toBe(false);
    expect(parseDateTime("明天").ok).toBe(false);
  });

  it("相对时间", () => {
    const now = 1_000_000_000_000;
    expect(relativeLabel(now - 30_000, now)).toBe("刚刚");
    expect(relativeLabel(now - 11 * 3_600_000, now)).toBe("11 小时前");
    expect(relativeLabel(now + 3 * 86_400_000, now)).toBe("3 天后");
  });
});
