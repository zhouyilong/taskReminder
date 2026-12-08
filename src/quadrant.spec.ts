import { describe, expect, it } from "vitest";
import { groupByQuadrant, quadrantChange, quadrantDefaults, quadrantOf } from "./quadrant";
import type { Task } from "./types";

const task = (id: string, extra: Partial<Task> = {}): Task => ({
  id,
  description: id,
  type: "ONE_TIME",
  status: "PENDING",
  createdAt: `2026-12-01T08:00:0${id.length % 10}`,
  priority: 0,
  urgent: false,
  ...extra,
});

describe("quadrantOf", () => {
  it("按优先级（中及以上为重要）与加急划分", () => {
    expect(quadrantOf({ priority: 3, urgent: true })).toBe("do");
    expect(quadrantOf({ priority: 2, urgent: false })).toBe("plan");
    expect(quadrantOf({ priority: 1, urgent: true })).toBe("delegate");
    expect(quadrantOf({ priority: 0, urgent: false })).toBe("later");
    expect(quadrantOf({})).toBe("later");
  });
});

describe("groupByQuadrant", () => {
  it("排除已完成与已删除，象限内有时间的按时间在前", () => {
    const groups = groupByQuadrant([
      task("a", { priority: 3, urgent: true }),
      task("b", { priority: 3, urgent: true, dueAt: "2026-12-09T10:00:00" }),
      task("c", { priority: 3, urgent: true, reminderTime: "2026-12-08T10:00:00" }),
      task("d", { status: "COMPLETED", priority: 3, urgent: true }),
      task("e", { deletedAt: "2026-12-01T00:00:00" }),
      task("f"),
    ]);
    expect(groups.do.map(item => item.id)).toEqual(["c", "b", "a"]);
    expect(groups.later.map(item => item.id)).toEqual(["f"]);
    expect(groups.plan).toEqual([]);
    expect(groups.delegate).toEqual([]);
  });
});

describe("quadrantChange", () => {
  it("同一象限不改", () => {
    expect(quadrantChange({ priority: 2, urgent: false }, "plan")).toBeNull();
  });

  it("跨越重要边界才改优先级", () => {
    expect(quadrantChange({ priority: 0, urgent: false }, "do")).toEqual({ priority: 3, urgent: true });
    expect(quadrantChange({ priority: 1, urgent: true }, "plan")).toEqual({ priority: 3, urgent: false });
    expect(quadrantChange({ priority: 3, urgent: true }, "later")).toEqual({ priority: 1, urgent: false });
    expect(quadrantChange({ priority: 2, urgent: false }, "delegate")).toEqual({ priority: 1, urgent: true });
  });

  it("同侧移动保留原优先级，只改加急", () => {
    expect(quadrantChange({ priority: 2, urgent: false }, "do")).toEqual({ priority: 2, urgent: true });
    expect(quadrantChange({ priority: 0, urgent: true }, "later")).toEqual({ priority: 0, urgent: false });
  });
});

describe("quadrantDefaults", () => {
  it("新建时带上象限的字段", () => {
    expect(quadrantDefaults("do")).toEqual({ priority: 3, urgent: true });
    expect(quadrantDefaults("later")).toEqual({ priority: 0, urgent: false });
  });
});
