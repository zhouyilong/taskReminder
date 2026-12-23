import { describe, expect, it } from "vitest";
import { ATTENTION_RANK, ignoreAttention, isIgnored, parseIgnored, pruneIgnored, visibleAttention, type AttentionItem } from "./attention";

const item = (key: string, patch: Partial<AttentionItem> = {}): AttentionItem => ({
  key, app: key.split(":")[0], title: key, note: "", status: "", tone: "info", rank: ATTENTION_RANK.soon, date: "2026-12-25", todo: null, target: null, ...patch
});
const todo = { itemId: "i1", kind: "expire" as const, date: "2026-12-25", title: "", content: "" };

describe("需要关注：排序、忽略与待办", () => {
  it("按类别再按日期排序", () => {
    const list = [
      item("reading:a", { rank: ATTENTION_RANK.reading }),
      item("inventory:late", { rank: ATTENTION_RANK.overdue, date: "2026-12-20" }),
      item("inventory:soon2", { date: "2026-12-27" }),
      item("inventory:soon1", { date: "2026-12-24" }),
      item("inventory:invite", { rank: ATTENTION_RANK.invite, date: null }),
      item("inventory:later", { rank: ATTENTION_RANK.overdue, date: "2026-12-21" })
    ];
    expect(visibleAttention(list, {}, {}).map(i => i.key.split(":")[1])).toEqual(["invite", "late", "later", "soon1", "soon2", "a"]);
  });

  it("忽略后改了日期会重新出现", () => {
    const ignored = ignoreAttention({}, item("inventory:x"));
    expect(isIgnored(item("inventory:x"), ignored)).toBe(true);
    expect(isIgnored(item("inventory:x", { date: "2026-12-30" }), ignored)).toBe(false);
    expect(visibleAttention([item("inventory:x")], ignored, {})).toEqual([]);
  });

  it("没有日期的条目消失后清除忽略，不影响其他应用", () => {
    const low = item("inventory:lowstock:1", { date: null });
    const ignored = ignoreAttention(ignoreAttention({}, low), item("reading:plan:1"));
    expect(isIgnored(low, ignored)).toBe(true);
    expect(pruneIgnored(ignored, "inventory", [low])).toEqual(ignored);
    expect(pruneIgnored(ignored, "inventory", [])).toEqual({ "reading:plan:1": "2026-12-25" });
  });

  it("有未完成的待办或还没查到状态时不显示，已完成的照常显示", () => {
    const list = [item("inventory:x", { todo })];
    expect(visibleAttention(list, {}, {})).toHaveLength(0);
    expect(visibleAttention(list, {}, { "i1:expire:2026-12-25": "active" })).toHaveLength(0);
    expect(visibleAttention(list, {}, { "i1:expire:2026-12-25": "none" })).toHaveLength(1);
    expect(visibleAttention(list, {}, { "i1:expire:2026-12-25": "done" })).toHaveLength(1);
  });

  it("本机保存的忽略记录损坏时当作没有", () => {
    expect(parseIgnored(null)).toEqual({});
    expect(parseIgnored(["a"])).toEqual({});
    expect(parseIgnored({ a: "1", b: 2 })).toEqual({ a: "1" });
  });
});
