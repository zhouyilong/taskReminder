import { describe, expect, it } from "vitest";
import coreSource from "../../../../crates/core/src/inventory.rs?raw";
import { CATEGORY_ICON_KEYS } from "./icons";
import {
  ancestry,
  buildTree,
  canMoveLocation,
  childrenMap,
  daysBetween,
  descendantIds,
  encodePlan,
  filterItems,
  fitWithin,
  flattenTree,
  formatQuantity,
  highlight,
  locationCounts,
  parseNameQuantity,
  pathText,
  reminderGroups,
  reminderState,
  searchItems,
  shoppingList,
  sortItems,
  toCsv,
  todoTitle,
  UNPLACED
} from "./logic";
import { mergeRows } from "./store";
import searchCases from "./testdata/search-cases.json";
import type { InventoryCategory, InventoryItem, InventoryLocation } from "./types";

const location = (id: string, name: string, parentId: string | null = null, sortOrder = 10): InventoryLocation => ({
  id,
  parentId,
  name,
  kind: parentId ? "furniture" : "room",
  note: "",
  sortOrder,
  seq: 1,
  createdBy: null,
  updatedBy: null,
  createdAt: "2026-12-01T00:00:00.000Z",
  updatedAt: "2026-12-01T00:00:00.000Z",
  deletedAt: null
});

const item = (id: string, name: string, patch: Partial<InventoryItem> = {}): InventoryItem => ({
  id,
  locationId: null,
  categoryId: null,
  name,
  quantity: 1,
  unit: "",
  minQuantity: null,
  ownerUserId: null,
  status: "stored",
  tags: [],
  purchaseDate: null,
  price: null,
  expireDate: null,
  warrantyUntil: null,
  lentTo: null,
  lentDue: null,
  note: "",
  photos: [],
  seq: 1,
  createdBy: null,
  updatedBy: null,
  createdAt: "2026-12-01T00:00:00.000Z",
  updatedAt: "2026-12-01T00:00:00.000Z",
  deletedAt: null,
  ...patch
});

const locations = [
  location("bed", "主卧", null, 20),
  location("living", "客厅", null, 10),
  location("wardrobe", "衣柜", "bed"),
  location("shelf", "第二层", "wardrobe"),
  location("orphan", "失联", "gone", 30)
];
const byId = new Map(locations.map(l => [l.id, l]));
const children = childrenMap(locations);
const categories = new Map<string, InventoryCategory>([
  ["med", { id: "med", name: "药品保健", icon: "pill", sortOrder: 10, seq: 1, deletedAt: null }]
]);
const ctx = { byId, categories, children, userId: "me" };

describe("位置树", () => {
  it("按排序构建，上级不存在的放顶层", () => {
    const tree = buildTree(locations);
    expect(tree.map(n => n.location.name)).toEqual(["客厅", "主卧", "失联"]);
    expect(flattenTree(tree, new Set()).length).toBe(3);
    expect(flattenTree(tree, new Set(["bed", "wardrobe"])).map(n => n.location.id)).toEqual([
      "living",
      "bed",
      "wardrobe",
      "shelf",
      "orphan"
    ]);
  });

  it("路径、子孙与移动校验", () => {
    expect(pathText(byId, "shelf")).toBe("主卧 › 衣柜 › 第二层");
    expect(pathText(byId, null)).toBe("未放置");
    expect(ancestry(byId, "shelf").map(l => l.id)).toEqual(["bed", "wardrobe", "shelf"]);
    expect(descendantIds(children, "bed").sort()).toEqual(["shelf", "wardrobe"]);
    expect(canMoveLocation(byId, children, "bed", "shelf")).toBe(false);
    expect(canMoveLocation(byId, children, "wardrobe", "living")).toBe(true);
    expect(canMoveLocation(byId, children, "wardrobe", null)).toBe(true);
  });

  it("计数含子位置，未放置单独统计", () => {
    const counts = locationCounts(locations, [
      item("a", "被子", { locationId: "shelf" }),
      item("b", "衣架", { locationId: "wardrobe" }),
      item("c", "钥匙")
    ]);
    expect(counts.total.get("bed")).toBe(2);
    expect(counts.direct.get("wardrobe")).toBe(1);
    expect(counts.unplaced).toBe(1);
  });
});

describe("筛选与搜索", () => {
  const items = [
    item("a", "笔记本充电器", { locationId: "shelf", tags: ["数码"], ownerUserId: "me" }),
    item("b", "布洛芬", { locationId: "living", categoryId: "med", note: "退烧" }),
    item("c", "旧充电器", { status: "disposed" }),
    item("d", "投影仪", { status: "lent", lentTo: "小王", ownerUserId: "dad" })
  ];

  it("按位置（含子位置）、归属与状态筛选", () => {
    expect(filterItems(items, { locationId: "bed" }, ctx).map(i => i.id)).toEqual([]);
    expect(filterItems(items, { locationId: "bed", includeChildren: true }, ctx).map(i => i.id)).toEqual(["a"]);
    expect(filterItems(items, { locationId: UNPLACED }, ctx).map(i => i.id)).toEqual(["d"]);
    expect(filterItems(items, { locationId: UNPLACED, showInactive: true }, ctx).map(i => i.id)).toEqual(["c", "d"]);
    expect(filterItems(items, { owner: "mine" }, ctx).map(i => i.id)).toEqual(["a"]);
    expect(filterItems(items, { owner: "public" }, ctx).map(i => i.id)).toEqual(["b"]);
    expect(filterItems(items, { owner: "dad" }, ctx).map(i => i.id)).toEqual(["d"]);
  });

  it("匹配名称、位置名、分类、备注、借出对象与 #标签，多词为“且”", () => {
    expect(searchItems(items, "充电器", ctx).map(i => i.id)).toEqual(["a", "c"]);
    expect(searchItems(items, "衣柜", ctx).map(i => i.id)).toEqual(["a"]);
    expect(searchItems(items, "药品", ctx).map(i => i.id)).toEqual(["b"]);
    expect(searchItems(items, "退烧 客厅", ctx).map(i => i.id)).toEqual(["b"]);
    expect(searchItems(items, "小王", ctx).map(i => i.id)).toEqual(["d"]);
    expect(searchItems(items, "#数", ctx).map(i => i.id)).toEqual(["a"]);
    expect(searchItems(items, "#退烧", ctx)).toEqual([]);
    expect(searchItems(items, "  ", ctx)).toEqual([]);
    expect(highlight("笔记本充电器", "充电")).toEqual({ before: "笔记本", match: "充电", after: "器" });
  });

  it("排序", () => {
    const list = [
      item("x", "乙", { expireDate: "2027-01-01", updatedAt: "2026-12-03" }),
      item("y", "甲", { expireDate: null, updatedAt: "2026-12-05" }),
      item("z", "丙", { expireDate: "2026-12-20", updatedAt: "2026-12-04" })
    ];
    expect(sortItems(list, "updated").map(i => i.id)).toEqual(["y", "z", "x"]);
    expect(sortItems(list, "expire").map(i => i.id)).toEqual(["z", "x", "y"]);
  });
});

describe("与本地接口共用的搜索用例（v3.2.10）", () => {
  it("search-cases.json 全部通过", () => {
    const locs = searchCases.locations.map(l => location(l.id, l.name, l.parentId));
    const caseById = new Map(locs.map(l => [l.id, l]));
    const caseCategories = new Map<string, InventoryCategory>(
      searchCases.categories.map(c => [c.id, { id: c.id, name: c.name, icon: "box", sortOrder: 0, seq: 1, deletedAt: null }])
    );
    const caseItems = searchCases.items.map(i =>
      item(i.id, i.name, {
        locationId: i.locationId,
        categoryId: i.categoryId,
        tags: i.tags,
        note: i.note,
        lentTo: i.lentTo,
        status: i.status as InventoryItem["status"]
      })
    );
    const caseCtx = { byId: caseById, categories: caseCategories, children: childrenMap(locs), userId: "me" };
    for (const c of searchCases.cases) {
      expect(searchItems(caseItems, c.query, caseCtx).map(i => i.id), c.query).toEqual(c.expect);
    }
  });
});

describe("提醒", () => {
  const today = "2026-12-10";
  const items = [
    item("expired", "布洛芬", { expireDate: "2026-12-07" }),
    item("soon", "牛奶", { expireDate: "2026-12-13" }),
    item("far", "大米", { expireDate: "2027-06-01" }),
    item("warranty", "洗碗机", { warrantyUntil: "2026-12-31" }),
    item("low", "抽纸", { quantity: 2, minQuantity: 3, unit: "包" }),
    item("lent", "投影仪", { status: "lent", lentTo: "小王", lentDue: "2026-12-05" }),
    item("gone", "旧药", { expireDate: "2026-01-01", status: "disposed" })
  ];

  it("分类并按紧急程度排序，已处理的不提醒", () => {
    const groups = reminderGroups(items, today);
    expect(groups.expired.map(e => e.item.id)).toEqual(["expired"]);
    expect(groups.soon.map(e => e.item.id)).toEqual(["soon"]);
    expect(groups.warranty.map(e => e.item.id)).toEqual(["warranty"]);
    expect(groups.lowStock.map(e => e.item.id)).toEqual(["low"]);
    expect(groups.lent.map(e => e.days)).toEqual([-5]);
    expect(reminderState(groups.expired[0])).toBe("过期 3 天");
    expect(reminderState(groups.soon[0])).toBe("3 天后到期");
    expect(reminderState(groups.lowStock[0])).toBe("剩 2包");
    expect(reminderState(groups.lent[0])).toBe("超期 5 天");
    expect(todoTitle(groups.expired[0])).toBe("[收纳] 布洛芬 已过期");
    expect(todoTitle(groups.lent[0])).toBe("[收纳] 找 小王 要回 投影仪");
  });

  it("购物清单是带复选框的 Markdown", () => {
    const list = shoppingList([items[4]], today);
    expect(list.title).toBe("[收纳] 购物清单（12/10）");
    expect(list.content).toBe("- [ ] 抽纸（包）");
  });
});

describe("工具函数", () => {
  it("名称 ×数量 与服务端规则一致", () => {
    expect(parseNameQuantity("5 号电池 ×4")).toEqual({ name: "5 号电池", quantity: 4 });
    expect(parseNameQuantity("毛巾x2")).toEqual({ name: "毛巾", quantity: 2 });
    expect(parseNameQuantity("大米 * 2.5")).toEqual({ name: "大米", quantity: 2.5 });
    expect(parseNameQuantity("Xbox")).toEqual({ name: "Xbox", quantity: null });
    expect(parseNameQuantity("×3")).toEqual({ name: "×3", quantity: null });
    expect(parseNameQuantity("盒子 x0")).toEqual({ name: "盒子 x0", quantity: null });
  });

  it("天数与数量", () => {
    expect(daysBetween("2026-12-31", "2027-01-02")).toBe(2);
    expect(daysBetween("2026-03-10", "2026-03-08")).toBe(-2);
    expect(formatQuantity(2)).toBe("2");
    expect(formatQuantity(0.5)).toBe("0.5");
  });

  it("CSV 带 BOM 并正确转义", () => {
    const csv = toCsv([item("a", '说"明"书, 一本', { locationId: "shelf", categoryId: "med", tags: ["a", "b"] })], {
      byId,
      categories,
      ownerName: () => ""
    });
    expect(csv.startsWith("﻿名称,位置")).toBe(true);
    expect(csv).toContain('"说""明""书, 一本",主卧 › 衣柜 › 第二层,1,,药品保健,a、b');
  });

  it("照片压缩：长边 1280 起，不放大，超过目标再缩到 1024", () => {
    expect(fitWithin(4000, 3000, 1280)).toEqual({ width: 1280, height: 960 });
    expect(fitWithin(800, 600, 1280)).toEqual({ width: 800, height: 600 });
    expect(fitWithin(1000, 3000, 240)).toEqual({ width: 80, height: 240 });
    const plan = encodePlan();
    expect(plan[0]).toEqual({ edge: 1280, quality: 0.72 });
    expect(plan[plan.length - 1]).toEqual({ edge: 1024, quality: 0.52 });
  });

  it("增量合并：墓碑删除、旧序号不覆盖新数据", () => {
    const table = new Map<string, InventoryItem>([["a", item("a", "新", { seq: 5 })]]);
    mergeRows(table, [item("a", "旧", { seq: 3 }), item("b", "B", { seq: 4 })]);
    expect(table.get("a")!.name).toBe("新");
    expect(table.has("b")).toBe(true);
    mergeRows(table, [item("b", "B", { seq: 6, deletedAt: "2026-12-10T00:00:00Z" })]);
    expect(table.has("b")).toBe(false);
  });

  it("分类图标与服务端清单一致", () => {
    const block = /pub const CATEGORY_ICONS: &\[&str\] = &\[([\s\S]*?)\];/.exec(coreSource)?.[1] ?? "";
    const coreIcons = [...block.matchAll(/"([^"]+)"/g)].map(match => match[1]);
    expect(coreIcons.length).toBeGreaterThan(0);
    expect([...CATEGORY_ICON_KEYS].sort()).toEqual([...coreIcons].sort());
  });
});
