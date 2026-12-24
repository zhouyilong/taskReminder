import { describe, expect, it } from "vitest";
import { familyAttention } from "./attention";
import { createFamilySource } from "./attentionSource";
import { testBoard, testEntry } from "./testing";
import type { FamilyState, FamilyTodoRow } from "./types";

const TODAY = "2026-12-24";
const row = (entryId: string, date: string | null, extra: Partial<FamilyTodoRow> = {}): FamilyTodoRow => ({
  spaceId: "home", entryId, occurrence: "once", date, overdue: Boolean(date && date < TODAY), mine: true, ...extra
});
const assigned = { people: ["dad"], peopleChangedBy: "mom", peopleChangedAt: "2026-12-23T12:00:00" };
const keys = (entries: ReturnType<typeof testEntry>[], todos: FamilyTodoRow[] = []) =>
  familyAttention({ boards: [testBoard(entries)], todos }, TODAY).map(item => item.key);

describe("家庭日历的需要关注", () => {
  it("只列今天之前、与自己有关的逾期待办", () => {
    const entries = ["a", "b", "c", "d"].map(id => testEntry(id, { kind: "todo", startDate: "2026-12-20" }));
    const todos = [row("a", "2026-12-22"), row("b", TODAY, { overdue: true }), row("c", "2026-12-22", { mine: false }), row("d", null)];
    const items = familyAttention({ boards: [testBoard(entries)], todos }, TODAY);
    expect(items).toHaveLength(1);
    expect(items[0]).toMatchObject({ key: "family:overdue:a", status: "逾期 2 天", target: { page: "todos", entryId: "a" } });
  });

  it("别人安排给自己的才提示；自己选的、过期的、一周前的不提示", () => {
    const event = (id: string, extra = {}) => testEntry(id, { startDate: "2026-12-26", startTime: "15:00", ...assigned, ...extra });
    expect(
      keys([
        event("new"),
        event("self", { peopleChangedBy: "dad" }),
        event("others", { people: ["mom"] }),
        event("past", { startDate: "2026-12-20" }),
        event("old", { peopleChangedAt: "2026-12-10T04:00:00Z" }),
        testEntry("done", { kind: "todo", ...assigned })
      ])
    ).toEqual(["family:assigned:new"]);
    const [item] = familyAttention({ boards: [testBoard([event("new")])], todos: [] }, TODAY);
    expect(item).toMatchObject({ status: "妈妈安排给你", note: "后天 15:00 · 我家", dismissOnOpen: true, date: "2026-12-23" });
  });

  it("已经逾期的不再重复提示“安排给你”", () => {
    expect(keys([testEntry("a", { kind: "todo", startDate: "2026-12-22", ...assigned })], [row("a", "2026-12-22")])).toEqual(["family:overdue:a"]);
  });

  it("换了账号的镜像不使用", async () => {
    const state = { status: { userId: "u-other", online: true, checked: true }, boards: [testBoard([testEntry("a", { startDate: "2026-12-26", ...assigned })])], todos: [], muted: [] } as unknown as FamilyState;
    const source = createFamilySource("u-dad", { state: async () => state, onChanged: async () => () => undefined });
    await source.restore();
    expect(source.items(TODAY)).toEqual([]);
    expect(source.state().online).toBe(false);
  });
});
