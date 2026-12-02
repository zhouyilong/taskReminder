import { describe, expect, it } from "vitest";
import {
  formatBusinessTime,
  formatBytes,
  formatDuration,
  formatRelative,
  fromDatetimeLocal,
  monthsAgo,
  parseTagInput,
  splitTags,
  toDatetimeLocal
} from "./format";

describe("format", () => {
  it("formats business time without timezone conversion", () => {
    expect(formatBusinessTime("2026-12-02T09:30:00")).toBe("2026-12-02 09:30");
    expect(formatBusinessTime(null)).toBe("-");
    expect(formatBusinessTime("garbage")).toBe("garbage");
  });

  it("round-trips datetime-local values", () => {
    expect(toDatetimeLocal("2026-12-02T09:30:15")).toBe("2026-12-02T09:30");
    expect(fromDatetimeLocal("2026-12-02T09:30")).toBe("2026-12-02T09:30:00");
    expect(fromDatetimeLocal(" ")).toBe("");
  });

  it("formats relative time", () => {
    const now = new Date("2026-12-02T10:00:00Z");
    expect(formatRelative("2026-12-02T09:59:30Z", now)).toBe("刚刚");
    expect(formatRelative("2026-12-02T09:00:00Z", now)).toBe("1 小时前");
    expect(formatRelative("2026-11-29T10:00:00Z", now)).toBe("3 天前");
    expect(formatRelative(null, now)).toBe("从未");
  });

  it("formats bytes and durations", () => {
    expect(formatBytes(512)).toBe("512 B");
    expect(formatBytes(1536)).toBe("1.5 KB");
    expect(formatBytes(150 * 1024 * 1024)).toBe("150 MB");
    expect(formatDuration(90061)).toBe("1 天 1 小时");
    expect(formatDuration(3660)).toBe("1 小时 1 分钟");
  });

  it("parses tags", () => {
    expect(splitTags("工作, 复盘,,")).toEqual(["工作", "复盘"]);
    expect(parseTagInput("#工作，复盘 、 生活")).toEqual(["工作", "复盘", "生活"]);
  });

  it("computes months ago in business format", () => {
    expect(monthsAgo(6, new Date(2026, 11, 2, 15, 0, 0))).toBe("2026-06-02T00:00:00");
  });
});
