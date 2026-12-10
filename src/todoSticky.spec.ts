import { describe, expect, it } from "vitest";
import { defaultTodoDue, dropIndexAt, parseTodoInput, todoStickyItems, todoStickySummary } from "./todoSticky";
import type { Task } from "./types";

const task = (id: string, extra: Partial<Task> = {}): Task => ({
  id,
  description: id,
  type: "ONE_TIME",
  status: "PENDING",
  createdAt: `2026-11-01T0${id.length}:00:00`,
  ...extra,
});

describe("待办清单便签", () => {
  const now = new Date(2026, 10, 4, 10, 0);

  it("有时间的按先后排在前面，没有时间的按优先级", () => {
    const items = todoStickyItems(
      [
        task("a"),
        task("bb", { priority: 3 }),
        task("ccc", { reminderTime: "2026-11-05T09:00:00" }),
        task("dddd", { dueAt: "2026-11-03T18:00:00", reminderTime: "2026-11-03T17:00:00" }),
        task("eeeee", { reminderTime: "2026-11-04T15:30:00" }),
        task("done", { status: "COMPLETED" }),
        task("gone", { deletedAt: "2026-11-02T00:00:00" }),
      ],
      now
    );
    expect(items.map(item => item.task.id)).toEqual(["dddd", "eeeee", "ccc", "bb", "a"]);
    expect(items.map(item => item.tone)).toEqual(["overdue", "today", "later", "none", "none"]);
    expect(items[0].when).toBe("11月3日 18:00");
    expect(items[1].when).toBe("今天 15:30");
    expect(items[2].when).toBe("明天 09:00");
    expect(items[3].when).toBe("");
    // 倒数（v3.2.0）：只对两天以上的截止时间补充，今天、明天已在 when 中体现。
    expect(items[0].countdown).toBe("");
    expect(items.map(item => item.countdown).every(text => text === "")).toBe(true);
    const far = todoStickyItems([task("far", { dueAt: "2026-11-09T18:00:00" }), task("old", { dueAt: "2026-11-01T18:00:00" })], now);
    expect(far.map(item => item.countdown)).toEqual(["已逾期 3 天", "还剩 5 天"]);
    expect(todoStickySummary(items)).toBe("5 项 · 1 项已过期");
    expect(todoStickySummary([])).toBe("没有待办");
  });

  it("拖动排过的按位置在前，之后新建的按默认顺序排在后面", () => {
    const items = todoStickyItems(
      [
        task("a", { sortOrder: 2048 }),
        task("bb", { sortOrder: 1024 }),
        task("ccc", { reminderTime: "2026-11-05T09:00:00" }),
        task("dddd"),
        task("eeeee", { reminderTime: "2026-11-04T15:30:00", sortOrder: Number.NaN }),
      ],
      now
    );
    expect(items.map(item => item.task.id)).toEqual(["bb", "a", "eeeee", "ccc", "dddd"]);
  });

  it("加急的待办带标识并计入头部文案", () => {
    const items = todoStickyItems(
      [task("a", { urgent: true }), task("bb", { dueAt: "2026-11-03T18:00:00", urgent: true }), task("ccc")],
      now
    );
    expect(items.map(item => item.urgent)).toEqual([true, true, false]);
    expect(todoStickySummary(items)).toBe("3 项 · 2 项加急 · 1 项已过期");
    expect(todoStickySummary(items.slice(2))).toBe("1 项");
  });

  it("每项带上规范化后的优先级（v3.2.7）", () => {
    const items = todoStickyItems([task("a", { priority: 3 }), task("b"), task("c", { priority: 7 })], now);
    expect(Object.fromEntries(items.map(item => [item.task.id, item.priority]))).toEqual({ a: 3, b: 0, c: 3 });
  });

  it("按指针位置计算插入位置", () => {
    const rows = [
      { top: 0, height: 32 },
      { top: 32, height: 32 },
      { top: 64, height: 32 },
    ];
    expect(dropIndexAt(rows, -5)).toBe(0);
    expect(dropIndexAt(rows, 15)).toBe(0);
    expect(dropIndexAt(rows, 17)).toBe(1);
    expect(dropIndexAt(rows, 60)).toBe(2);
    expect(dropIndexAt(rows, 90)).toBe(3);
    expect(dropIndexAt([], 10)).toBe(0);
  });

  it("标题只取第一行", () => {
    const [item] = todoStickyItems([task("x", { description: "\n  买牛奶 \n第二行" })], now);
    expect(item.title).toBe("买牛奶");
  });

  it("输入框按自然语言识别时间、标签与项目", () => {
    expect(parseTodoInput("   ", now)).toBeNull();
    const plain = parseTodoInput("买牛奶", now);
    expect(plain).toMatchObject({
      kind: "task",
      payload: { description: "买牛奶", reminderTime: null, dueAt: "2026-11-04T17:30:00" },
      hint: "已添加，今天 17:30 截止"
    });
    const timed = parseTodoInput("明天下午3点 交周报 #工作 @项目A", now);
    expect(timed?.kind).toBe("task");
    if (timed?.kind === "task") {
      expect(timed.payload.reminderTime).toBe("2026-11-05T15:00:00");
      expect(timed.payload.tags).toEqual(["工作"]);
      expect(timed.payload.project).toBe("项目A");
      expect(timed.payload.description).toBe("交周报");
      expect(timed.hint).toBe("已添加，明天 15:00 提醒");
    }
    expect(parseTodoInput("每天早上9点 吃药", now)?.kind).toBe("recurring");
  });

  it("没写时间时默认今天 17:30 截止，过了 17:30 为明天", () => {
    expect(defaultTodoDue(now)).toEqual(new Date(2026, 10, 4, 17, 30));
    expect(defaultTodoDue(new Date(2026, 10, 4, 17, 30))).toEqual(new Date(2026, 10, 5, 17, 30));
    expect(defaultTodoDue(new Date(2026, 10, 30, 21, 0))).toEqual(new Date(2026, 11, 1, 17, 30));
    const evening = parseTodoInput("写日报", new Date(2026, 10, 4, 18, 0));
    expect(evening).toMatchObject({ payload: { dueAt: "2026-11-05T17:30:00", reminderTime: null }, hint: "已添加，明天 17:30 截止" });
    // 写了提醒时间的不加默认截止
    const timed = parseTodoInput("下午3点 开会", now);
    expect(timed).toMatchObject({ payload: { dueAt: null, reminderTime: "2026-11-04T15:00:00" } });
  });

  it("记事便签不进入便签集合", () => {
    const items = todoStickyItems([task("a"), task("b", { isNote: true })], now);
    expect(items.map(item => item.task.id)).toEqual(["a"]);
  });
});
