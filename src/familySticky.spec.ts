import { describe, expect, it, vi } from "vitest";
import { createStickySession, familyStickySummary, familyStickyTone, familyStickyWhen, type StickySessionDeps } from "./familySticky";
import type { FamilyStickyNote } from "./workbench/apps/family/types";

const now = new Date("2027-01-05T12:00:00");
const row = (extra: Partial<FamilyStickyNote> = {}): FamilyStickyNote => ({
  spaceId: "home", spaceName: "我家", entryId: "e1", title: "交电费", note: "户号在冰箱上", noteRev: 1,
  occurrence: "once", date: "2027-01-05", time: null, overdue: false, repeating: false, mine: true, who: "我", color: "blue",
  createdAt: "2027-01-01T00:00:00.000Z", updatedAt: "2027-01-01T00:00:00.000Z", updatedBy: "妈妈",
  online: true, pinned: false, stickyColor: "", done: false, ...extra
});

describe("家庭便签的时间说明", () => {
  it("有时间的带上时间，没有日期的留空", () => {
    expect(familyStickyWhen(row({ time: "20:00" }), now)).toBe("今天 20:00");
    expect(familyStickyWhen(row(), now)).toContain("今天");
    expect(familyStickyWhen(row({ date: null }), now)).toBe("");
  });

  it("已过期、今天、以后各有颜色", () => {
    expect(familyStickyTone(row({ overdue: true }), now)).toBe("overdue");
    expect(familyStickyTone(row(), now)).toBe("today");
    expect(familyStickyTone(row({ date: "2027-01-09" }), now)).toBe("later");
    expect(familyStickyTone(row({ date: null }), now)).toBe("none");
  });

  it("“便签”页的行带家庭信息与便签颜色，时间换成本地写法", () => {
    const summary = familyStickySummary({ ...row(), stickyColor: "pink", isOpen: true, visible: false });
    expect(summary).toMatchObject({ taskId: "e1", content: "户号在冰箱上", color: "pink", isOpen: true, visible: false });
    expect(summary.family).toEqual({ spaceId: "home", spaceName: "我家", occurrence: "once", date: "2027-01-05" });
    expect(summary.updatedAt).not.toMatch(/Z$/);
  });
});

const setup = async (start = row()) => {
  const server = { row: start as FamilyStickyNote | null };
  const deps = {
    load: vi.fn(async () => (server.row ? { ...server.row } : null)),
    save: vi.fn(async (_note: FamilyStickyNote, patch: { note?: string; noteRev?: number; title?: string }) => {
      const current = server.row!;
      if (patch.note !== undefined && patch.noteRev !== current.noteRev) throw { conflict: { note: current.note, noteRev: current.noteRev } };
      server.row = {
        ...current,
        ...(patch.title !== undefined ? { title: patch.title } : {}),
        ...(patch.note !== undefined ? { note: patch.note.trimEnd(), noteRev: current.noteRev + 1 } : {})
      };
      return { seq: 1, people: [], completions: [], entries: [{ id: "e1", noteRev: server.row.noteRev }] } as never;
    }),
    conflictOf: (error: unknown) => (error as { conflict?: { note: string; noteRev: number } }).conflict ?? null,
    copy: vi.fn(async () => true)
  } satisfies StickySessionDeps;
  const session = createStickySession(deps);
  await session.refresh();
  return { server, deps, session, state: session.state };
};

describe("家庭便签的编辑", () => {
  it("没有未保存的改动时跟着别人的改动走", async () => {
    const { server, session, state } = await setup();
    server.row = row({ title: "交水费", note: "新的备注", noteRev: 2 });
    await session.refresh();
    expect([state.title, state.content, state.conflict]).toEqual(["交水费", "新的备注", null]);
  });

  it("只提交改过的字段，保存后引起的刷新不算冲突", async () => {
    const { deps, session, state } = await setup();
    state.content = "我写的\n";
    const saving = session.save();
    const refreshing = session.refresh();
    expect(await saving).toBe(true);
    await refreshing;
    expect(deps.save.mock.calls[0][1]).toEqual({ note: "我写的\n", noteRev: 1 });
    expect(state.conflict).toBeNull();
    expect(session.dirty()).toBe(false);
    state.title = "  新标题 ";
    await session.save();
    expect(deps.save.mock.calls[1][1]).toEqual({ title: "新标题" });
  });

  it("标题清空时恢复原来的", async () => {
    const { deps, session, state } = await setup();
    state.title = "  ";
    expect(await session.save()).toBe(true);
    expect(state.title).toBe("交电费");
    expect(deps.save).not.toHaveBeenCalled();
  });

  it("对方先改了备注：保留自己的文字，用我的会覆盖", async () => {
    const { server, session, state } = await setup();
    state.content = "我写的";
    server.row = row({ note: "妈妈写的", noteRev: 2 });
    await session.refresh();
    expect(state.content).toBe("我写的");
    expect(state.conflict).toMatchObject({ by: "妈妈", note: "妈妈写的" });
    expect(await session.save()).toBe(false);
    expect(await session.useMine()).toBe(true);
    expect(server.row).toMatchObject({ note: "我写的", noteRev: 3 });
  });

  it("保存时才发现冲突：用对方的之前先复制自己的，复制失败就不换", async () => {
    const { server, deps, session, state } = await setup();
    state.content = "我写的";
    server.row = row({ note: "妈妈写的", noteRev: 2 });
    expect(await session.save()).toBe(false);
    expect(state.conflict?.note).toBe("妈妈写的");
    deps.copy.mockResolvedValueOnce(false);
    expect(await session.useTheirs()).toBe(false);
    expect(state.content).toBe("我写的");
    expect(await session.useTheirs()).toBe(true);
    expect(deps.copy).toHaveBeenLastCalledWith("我写的");
    expect([state.content, session.dirty()]).toEqual(["妈妈写的", false]);
  });

  it("两边写得一样、或上次其实已保存时不提示", async () => {
    const { server, session, state } = await setup();
    state.content = "一样的";
    server.row = row({ note: "一样的", noteRev: 2 });
    expect(await session.save()).toBe(true);
    expect([state.conflict, session.dirty()]).toEqual([null, false]);
  });

  it("断网时保存失败，文字留着，恢复后能再保存", async () => {
    const { server, deps, session, state } = await setup();
    state.content = "断网时写的";
    deps.save.mockRejectedValueOnce(new Error("无法连接到服务器"));
    await expect(session.save()).rejects.toThrow();
    expect([state.failed, session.dirty()]).toEqual([true, true]);
    expect(await session.save()).toBe(true);
    expect(server.row?.note).toBe("断网时写的");
    expect(state.failed).toBe(false);
  });

  it("记住打开时的那一次：做完后结束，重新打开换成现在这一次", async () => {
    const { server, deps, session, state } = await setup(row({ repeating: true, occurrence: "2027-01-05" }));
    server.row = row({ repeating: true, occurrence: "2027-01-06", done: true });
    await session.refresh();
    expect(deps.load).toHaveBeenLastCalledWith("2027-01-05");
    expect(state.ended).toBe("done");
    server.row = row({ repeating: true, occurrence: "2027-01-06" });
    await session.reopen();
    expect(deps.load).toHaveBeenLastCalledWith(null);
    expect(state.ended).toBe("");
  });

  it("内容不在了：标出来，不再保存", async () => {
    const { server, deps, session, state } = await setup();
    state.content = "还没保存";
    server.row = null;
    await session.refresh();
    expect(state.ended).toBe("gone");
    expect(await session.save()).toBe(false);
    expect(deps.save).not.toHaveBeenCalled();
  });
});
