import { describe, expect, it } from "vitest";
import {
  defaultReceiveLocation,
  estimatedTotal,
  groupByMonth,
  groupPending,
  itemHistory,
  matchItem,
  needByText,
  pendingItemIds,
  purchaseNote,
  purchaseStats,
  quickDraft,
  restockCandidates,
  unitPrice
} from "./purchase";
import type { InventoryItem, InventoryPurchase } from "./types";

const item = (id: string, name: string, extra: Partial<InventoryItem> = {}): InventoryItem => ({
  id,
  locationId: "kitchen",
  categoryId: "food",
  name,
  quantity: 1,
  unit: "盒",
  minQuantity: 2,
  ownerUserId: null,
  status: "stored",
  tags: [],
  purchaseDate: null,
  price: 6.5,
  expireDate: null,
  warrantyUntil: null,
  lentTo: null,
  lentDue: null,
  note: "",
  photos: [],
  seq: 1,
  createdBy: null,
  updatedBy: null,
  createdAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  deletedAt: null,
  ...extra
});

const purchase = (id: string, extra: Partial<InventoryPurchase> = {}): InventoryPurchase => ({
  id,
  itemId: null,
  name: id,
  categoryId: null,
  quantity: 1,
  unit: "",
  estPrice: null,
  channel: "",
  link: "",
  locationId: null,
  assigneeUserId: null,
  needBy: null,
  note: "",
  source: "manual",
  status: "pending",
  receivedQuantity: null,
  paidAmount: null,
  purchaseDate: null,
  receivedAt: null,
  receivedBy: null,
  receivedItemId: null,
  seq: 1,
  createdBy: null,
  updatedBy: null,
  createdAt: `2026-12-0${id.length}T00:00:00Z`,
  updatedAt: "2026-12-01T00:00:00Z",
  deletedAt: null,
  ...extra
});

const names: Record<string, string> = { food: "食品饮料", daily: "日用品" };
const order: Record<string, number> = { food: 10, daily: 20 };
const categoryName = (id: string | null) => (id ? (names[id] ?? "未分类") : "未分类");
const categoryOrder = (id: string | null) => (id ? (order[id] ?? 999) : 9999);

describe("采购（v3.2.24）", () => {
  it("快速添加：名称 ×数量，同名物品自动关联补货", () => {
    const items = [item("m", "牛奶"), item("old", "牛奶", { status: "disposed" })];
    expect(matchItem(items, " 牛奶 ")?.id).toBe("m");
    expect(matchItem(items, "酸奶")).toBeNull();
    expect(quickDraft("牛奶 ×3", items)).toMatchObject({
      itemId: "m",
      name: "牛奶",
      quantity: 3,
      unit: "盒",
      categoryId: "food",
      locationId: "kitchen",
      estPrice: 6.5
    });
    expect(quickDraft("电池", items)).toEqual({ name: "电池", quantity: 1, unit: "" });
    expect(quickDraft("   ", items)).toBeNull();
  });

  it("统计：待购预计合计与本月已花", () => {
    const list = [
      purchase("a", { estPrice: 6.5, quantity: 2 }),
      purchase("b"),
      purchase("c", { status: "received", paidAmount: 30.1, purchaseDate: "2026-12-03" }),
      purchase("d", { status: "received", paidAmount: 99, purchaseDate: "2026-11-30" })
    ];
    expect(estimatedTotal(list[0])).toBe(13);
    expect(estimatedTotal(list[1])).toBeNull();
    expect(purchaseStats(list, "2026-12-18")).toEqual({ pending: 2, estimated: 13, monthSpent: 30.1 });
  });

  it("分组：按分类（未分类最后）与渠道，组内按希望日期", () => {
    const list = [
      purchase("x"),
      purchase("yy", { categoryId: "daily", channel: "京东" }),
      purchase("zzz", { categoryId: "food", channel: "盒马", needBy: "2026-12-30" }),
      purchase("wwww", { categoryId: "food", needBy: "2026-12-20" })
    ];
    const byCategory = groupPending(list, "category", categoryName, categoryOrder);
    expect(byCategory.map(g => g.label)).toEqual(["食品饮料", "日用品", "未分类"]);
    expect(byCategory[0].purchases.map(p => p.id)).toEqual(["wwww", "zzz"]);
    const byChannel = groupPending(list, "channel", categoryName, categoryOrder);
    expect(byChannel.map(g => g.label)).toEqual(["盒马", "京东", "未填渠道"]);
  });

  it("已入库按月分组并合计", () => {
    const groups = groupByMonth([
      purchase("a", { status: "received", paidAmount: 10, purchaseDate: "2026-11-02" }),
      purchase("b", { status: "received", paidAmount: 5.5, purchaseDate: "2026-12-03" }),
      purchase("c", { status: "received", paidAmount: null, purchaseDate: "2026-12-09" })
    ]);
    expect(groups.map(g => [g.label, g.total, g.purchases.map(p => p.id)])).toEqual([
      ["2026 年 12 月", 5.5, ["c", "b"]],
      ["2026 年 11 月", 10, ["a"]]
    ]);
  });

  it("入库默认位置、单价与采购记录", () => {
    const items = new Map([["m", item("m", "牛奶", { locationId: "fridge" })]]);
    expect(defaultReceiveLocation(purchase("a", { itemId: "m", locationId: "kitchen" }), items)).toBe("fridge");
    // 关联的物品已删除：用计划位置。
    expect(defaultReceiveLocation(purchase("a", { itemId: "gone", locationId: "kitchen" }), items)).toBe("kitchen");
    expect(unitPrice(33, 6)).toBe(5.5);
    expect(unitPrice(null, 6)).toBeNull();
    expect(unitPrice(10, 0)).toBeNull();
    const history = itemHistory(
      [
        purchase("a", { itemId: "m", status: "received", purchaseDate: "2026-12-01" }),
        purchase("b", { receivedItemId: "m", status: "received", purchaseDate: "2026-12-10" }),
        purchase("c", { itemId: "m" })
      ],
      "m"
    );
    expect(history.map(p => p.id)).toEqual(["b", "a"]);
  });

  it("库存不足的候选排除已有待购买的", () => {
    const items = [item("a", "纸巾"), item("b", "牙膏"), item("c", "洗衣液", { quantity: 9 })];
    const list = [purchase("p", { itemId: "a" }), purchase("q", { itemId: "b", status: "received" })];
    expect([...pendingItemIds(list)]).toEqual(["a"]);
    expect(restockCandidates(items, list).map(i => i.id)).toEqual(["b"]);
  });

  it("希望日期提示", () => {
    expect(needByText(null, "2026-12-18")).toBeNull();
    expect(needByText("2026-12-17", "2026-12-18")).toEqual({ text: "已过 1 天", late: true });
    expect(needByText("2026-12-18", "2026-12-18")?.text).toBe("今天要买");
    expect(needByText("2026-12-25", "2026-12-18")?.text).toBe("12/25 前");
  });

  it("采购清单便签按分类分组", () => {
    const note = purchaseNote(
      [
        purchase("a", { name: "牛奶", quantity: 2, unit: "盒", categoryId: "food", channel: "盒马" }),
        purchase("b", { name: "纸巾", quantity: 1, unit: "提", categoryId: "daily" })
      ],
      "2026-12-18",
      categoryName,
      categoryOrder
    );
    expect(note.title).toBe("[物品] 采购清单（12/18）");
    expect(note.content).toBe("**食品饮料**\n- [ ] 牛奶 ×2盒（盒马）\n\n**日用品**\n- [ ] 纸巾 ×1提");
    const single = purchaseNote([purchase("a", { name: "牛奶", quantity: 2, unit: "盒" })], "2026-12-18", categoryName, categoryOrder);
    expect(single.content).toBe("- [ ] 牛奶 ×2盒");
  });
});
