import { describe, expect, it, vi } from "vitest";
import { InventoryApiError } from "../../sdk";
import { attentionSpace, inventoryAttention, mergeAttentionSpace } from "./attention";
import { createInventorySource } from "./attentionSource";
import type { InventoryItem, InventoryPurchase, InventorySnapshot, InventorySpace } from "./types";

const TODAY = "2026-12-22";
const item = (id: string, patch: Partial<InventoryItem> = {}) =>
  ({
    id, locationId: null, categoryId: null, name: id, quantity: 1, unit: "", minQuantity: null, ownerUserId: null, status: "stored",
    tags: [], purchaseDate: null, price: null, expireDate: null, warrantyUntil: null, lentTo: null, lentDue: null, note: "", photos: [],
    seq: 1, createdBy: null, updatedBy: null, createdAt: "", updatedAt: "", deletedAt: null, ...patch
  }) as InventoryItem;
const purchase = (id: string, patch: Partial<InventoryPurchase> = {}) =>
  ({ id, itemId: null, name: id, quantity: 1, unit: "", assigneeUserId: null, needBy: null, status: "pending", seq: 1, deletedAt: null, ...patch }) as InventoryPurchase;
const space = (id = "s1", seq = 1, patch: Partial<InventorySpace> = {}) =>
  ({ id, kind: "family", name: "我家", ownerId: "me", myRole: "owner", memberCount: 2, itemCount: 0, seq, createdAt: "", ...patch }) as InventorySpace;
const snapshot = (items: InventoryItem[], purchases: InventoryPurchase[] = [], target = space()): InventorySnapshot => ({
  space: target, members: [], seq: target.seq, items, purchases, categories: [],
  locations: [{ id: "l1", parentId: null, name: "冰箱", kind: "furniture", note: "", sortOrder: 0, seq: 1, createdBy: null, updatedBy: null, createdAt: "", updatedAt: "", deletedAt: null }]
});
const itemsOf = (items: InventoryItem[], purchases: InventoryPurchase[] = []) =>
  inventoryAttention([attentionSpace(snapshot(items, purchases))], [], "me", TODAY);
const names = (items: InventoryItem[], purchases: InventoryPurchase[] = []) => itemsOf(items, purchases).map(i => i.title);

describe("物品：需要关注的条目", () => {
  it("到期与保修只提前 7 天", () => {
    expect(
      names([
        item("过期", { expireDate: "2026-12-21" }),
        item("今天", { expireDate: "2026-12-22" }),
        item("第7天", { expireDate: "2026-12-29" }),
        item("第8天", { expireDate: "2026-12-30" }),
        item("保修", { warrantyUntil: "2026-12-29" }),
        item("保修远", { warrantyUntil: "2026-12-30" })
      ])
    ).toEqual(["过期", "今天", "第7天", "保修"]);
  });

  it("带状态、位置与待办内容", () => {
    const [entry] = itemsOf([item("牛奶", { expireDate: "2026-12-24", locationId: "l1" })]);
    expect(entry).toMatchObject({
      status: "2 天后到期", tone: "warning", note: "我家", date: "2026-12-24",
      todo: { itemId: "牛奶", kind: "expire", date: "2026-12-24", title: "[物品] 牛奶 到期（2026-12-24）", content: "位置：冰箱" },
      target: { app: "inventory", spaceId: "s1", view: "reminders", itemId: "牛奶" }
    });
  });

  it("借出只在应还当天和超期后显示", () => {
    const lent = (id: string, lentDue: string | null) => item(id, { status: "lent", lentTo: "小王", lentDue });
    expect(names([lent("今天还", "2026-12-22"), lent("超期", "2026-12-01"), lent("还早", "2026-12-23"), lent("没约定", null)])).toEqual([
      "超期（借给 小王）",
      "今天还（借给 小王）"
    ]);
  });

  it("归属他人的物品、指定别人买的采购项不显示", () => {
    expect(
      names(
        [item("我的", { expireDate: TODAY, ownerUserId: "me" }), item("公共", { expireDate: TODAY }), item("他的", { expireDate: TODAY, ownerUserId: "other" })],
        [purchase("他买", { needBy: TODAY, assigneeUserId: "other" })]
      )
    ).toEqual(["我的", "公共"]);
  });

  it("库存不足：已有待购买采购项的不显示", () => {
    const low = [item("抽纸", { minQuantity: 2 }), item("牛奶", { minQuantity: 2 })];
    expect(names(low, [purchase("p1", { itemId: "牛奶" })])).toEqual(["抽纸"]);
    expect(names(low, [purchase("p1", { itemId: "牛奶", status: "received" })])).toEqual(["抽纸", "牛奶"]);
  });

  it("到日子的采购合并成一行", () => {
    const [entry, ...rest] = itemsOf([], [
      purchase("鸡蛋", { needBy: "2026-12-22" }), purchase("盐", { needBy: "2026-12-20" }), purchase("米", { needBy: "2026-12-23" }), purchase("糖")
    ]);
    expect(rest).toEqual([]);
    expect(entry).toMatchObject({ title: "2 件东西该买了：盐、鸡蛋", status: "已过 2 天", tone: "danger", date: "2026-12-22", target: { view: "purchases" } });
  });

  it("已在家庭待办里或已买到的采购不再提醒（v3.2.28）", () => {
    expect(
      names([], [
        purchase("鸡蛋", { needBy: TODAY, familyEntryId: "e" }),
        purchase("盐", { needBy: TODAY, boughtAt: "2026-12-22T01:00:00Z" }),
        purchase("米", { needBy: TODAY })
      ])
    ).toEqual(["该买 米 了"]);
  });

  it("增量：清除到期日、用完、删除、入库后不再显示", () => {
    const base = attentionSpace(snapshot([item("a", { expireDate: TODAY }), item("b", { expireDate: TODAY }), item("c", { expireDate: TODAY }), item("无关")], [purchase("p", { needBy: TODAY })]));
    expect(base.items).toHaveLength(3);
    const next = mergeAttentionSpace(base, {
      ...snapshot([item("a"), item("b", { expireDate: TODAY, status: "used_up" }), item("c", { expireDate: TODAY, deletedAt: "x" }), item("d", { expireDate: TODAY })], [purchase("p", { needBy: TODAY, status: "received" })], space("s1", 9))
    });
    expect(next.items.map(i => i.id)).toEqual(["d"]);
    expect(next.purchases).toEqual([]);
    expect(next.seq).toBe(9);
  });

  it("家庭邀请排在条目里", () => {
    const [invite] = inventoryAttention([], [{ id: "v1", inviterName: "小雨", spaceName: "老家" } as never], "me", TODAY);
    expect(invite).toMatchObject({ title: "小雨 邀请你加入家庭“老家”", rank: 0 });
  });
});

describe("物品：数据来源", () => {
  const setup = (seqs: Record<string, number>) => {
    const cache = new Map<string, string>();
    const paths: string[] = [];
    let status = { cloud: true, online: true, supported: true, userId: "me" };
    const fail = new Map<string, Error>();
    const io = {
      status: async () => status as never,
      request: vi.fn(async (_method: string, path: string) => {
        paths.push(path);
        const error = fail.get(path);
        if (error) throw error;
        if (path === "spaces") return { spaces: Object.entries(seqs).map(([id, seq]) => space(id, seq)), invites: [] };
        const id = path.split("/")[1];
        return snapshot([item(`${id}-${path.includes("changes") ? "增量" : "快照"}`, { expireDate: TODAY })], [], space(id, seqs[id]));
      }) as never,
      cacheLoad: async (key: string) => cache.get(key) ?? null,
      cacheSave: async (key: string, json: string) => void cache.set(key, json),
      onChanged: async () => () => undefined
    };
    return { cache, paths, io, fail, seqs, setStatus: (patch: Partial<typeof status>) => (status = { ...status, ...patch }) };
  };
  const titles = (source: ReturnType<typeof createInventorySource>) => source.items(TODAY).map(i => i.title);

  it("序号没变的空间不请求明细", async () => {
    const env = setup({ a: 3, b: 5 });
    const source = createInventorySource("me", env.io);
    await source.refresh();
    expect(env.paths).toEqual(["spaces", "spaces/a/snapshot", "spaces/b/snapshot"]);
    env.paths.length = 0;
    env.seqs.b = 6;
    await source.refresh();
    expect(env.paths).toEqual(["spaces", "spaces/b/changes?after=5"]);
    expect(titles(source)).toEqual(["a-快照", "b-快照", "b-增量"]);
  });

  it("重启后先用缓存，核对时只取列表；应用自己的快照可作起点", async () => {
    const env = setup({ a: 3 });
    await createInventorySource("me", env.io).refresh();
    env.paths.length = 0;
    const source = createInventorySource("me", env.io);
    await source.restore();
    expect(titles(source)).toEqual(["a-快照"]);
    expect(source.state().syncedAt).not.toBe("");
    await source.refresh();
    expect(env.paths).toEqual(["spaces"]);

    const seeded = setup({ a: 3 });
    seeded.cache.set("space-a", JSON.stringify({ snapshot: snapshot([], [], space("a", 2)) }));
    await createInventorySource("me", seeded.io).refresh();
    expect(seeded.paths).toEqual(["spaces", "spaces/a/changes?after=2"]);
  });

  it("游标过期改取快照；只刷新一个空间时不取列表", async () => {
    const env = setup({ a: 3 });
    const source = createInventorySource("me", env.io);
    await source.refresh();
    env.paths.length = 0;
    env.fail.set("spaces/a/changes?after=3", new InventoryApiError("过期", 410));
    await source.refresh(["a"]);
    expect(env.paths).toEqual(["spaces/a/changes?after=3", "spaces/a/snapshot"]);
  });

  it("被移出家庭：去掉它的条目", async () => {
    const env = setup({ a: 3, b: 5 });
    const source = createInventorySource("me", env.io);
    await source.refresh();
    env.fail.set("spaces/b/changes?after=5", new InventoryApiError("不存在", 404));
    delete env.seqs.b;
    await source.refresh(["b"]);
    expect(titles(source)).toEqual(["a-快照"]);
  });

  it("断网保留上次的数据；切换账号后丢弃迟到的结果", async () => {
    const env = setup({ a: 3 });
    const source = createInventorySource("me", env.io);
    await source.refresh();
    env.fail.set("spaces", new Error("网络不可用"));
    await source.refresh();
    expect(source.state().online).toBe(false);
    expect(titles(source)).toEqual(["a-快照"]);

    const late = setup({ a: 3 });
    const old = createInventorySource("me", late.io);
    const running = old.refresh();
    old.dispose();
    await running;
    expect(late.cache.size).toBe(0);
    expect(titles(old)).toEqual([]);
  });

  it("服务端不支持或已换账号时清空", async () => {
    const env = setup({ a: 3 });
    const source = createInventorySource("me", env.io);
    await source.refresh();
    env.setStatus({ supported: false });
    await source.refresh();
    expect(titles(source)).toEqual([]);
  });
});
