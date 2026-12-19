import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.24：“物品收纳”改名“物品管理”，新增采购（待购买 → 入库，自动进物品并补位置）。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

const openInventory = async (page: Page, seed: Record<string, unknown> = CLOUD_SEED) => {
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` });
  await page.addInitScript(() => {
    try {
      localStorage.setItem("activeTab", "workbench");
      localStorage.setItem("workbench.openModes", JSON.stringify({ inventory: "tab" }));
    } catch {
      // 忽略
    }
  });
  await page.goto("/");
  const view = page.locator(".workbench");
  await view.locator(".wb-fav-tile", { hasText: "物品管理" }).click();
  await expect(view.locator(".inv-switcher-btn")).toContainText("我家");
  return view;
};

const openPurchases = async (page: Page, seed?: Record<string, unknown>) => {
  const view = await openInventory(page, seed);
  await view.locator(".inv-nav-item", { hasText: "采购" }).click();
  await expect(view.locator(".inv-title")).toHaveText("采购");
  return view;
};

type ApiCall = { method: string; path: string; body: Record<string, unknown> | null };
const apiCalls = async (page: Page, method: string, pathPart: string) =>
  (await invokeCalls(page, "inventory_api"))
    .map(call => call.args as unknown as ApiCall)
    .filter(call => call.method === method && call.path.includes(pathPart));

const today = () => {
  const now = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())}`;
};

test("采购清单：分组、统计与快速添加（同名物品自动关联补货）", async ({ page }) => {
  const view = await openPurchases(page);
  await expect(view.locator(".inv-nav-item", { hasText: "采购" }).locator(".inv-count")).toHaveText("2");
  const stats = view.locator(".inv-stat");
  await expect(stats.nth(0)).toContainText("待购买2");
  await expect(stats.nth(1)).toContainText("¥39.9");
  await expect(stats.nth(2)).toContainText("¥36");

  // 默认按分类分组：抽纸与洗衣液都在“日用品”。
  const daily = view.locator(".inv-section", { hasText: "日用品" });
  await expect(daily.locator(".inv-buy-name strong")).toHaveText(["洗衣液", "抽纸"]);
  await expect(daily.locator(".inv-buy-row", { hasText: "抽纸" }).locator(".chip.is-warning")).toHaveText("库存不足");
  await expect(daily.locator(".inv-buy-row", { hasText: "洗衣液" })).toContainText("储藏室 › 货架");
  await view.getByRole("radio", { name: "按渠道" }).click();
  await expect(view.locator(".inv-section h2")).toHaveText(["京东", "未填渠道"]);

  const quick = view.getByLabel("快速添加采购");
  await quick.fill("笔记本充电器 ×2");
  await expect(view.locator(".inv-quick-add .chip")).toContainText("补货：笔记本充电器");
  await quick.press("Enter");
  await expect(quick).toHaveValue("");
  let created = await apiCalls(page, "POST", "spaces/space-family/purchases");
  expect(created.at(-1)!.body).toMatchObject({ name: "笔记本充电器", quantity: 2 });
  expect(created.at(-1)!.body!.itemId).toMatch(/^item-/);

  await quick.fill("洗洁精");
  await quick.press("Enter");
  created = await apiCalls(page, "POST", "spaces/space-family/purchases");
  expect(created.at(-1)!.body).toEqual({ id: expect.any(String), name: "洗洁精", quantity: 1, unit: "" });
  await expect(view.locator(".inv-nav-item", { hasText: "采购" }).locator(".inv-count")).toHaveText("4");
});

test("买到了：入库到默认位置，新物品出现在物品里，已入库按月显示", async ({ page }) => {
  const view = await openPurchases(page);
  await view.locator(".inv-buy-row", { hasText: "洗衣液" }).getByRole("button", { name: "买到了" }).click();
  const modal = page.locator(".modal", { hasText: "入库：洗衣液" });
  await expect(modal.locator(".chip.is-success")).toHaveText("新物品");
  await expect(modal.locator(".inv-picker-btn")).toContainText("储藏室 › 货架");
  await modal.getByLabel("实付合计（元）").fill("35.5");
  await modal.getByRole("button", { name: /入库/ }).click();
  await expect(modal).toHaveCount(0);
  const received = await apiCalls(page, "POST", "purchases/receive");
  expect(received.at(-1)!.body).toMatchObject({ purchaseDate: today(), entries: [{ quantity: 1, paidAmount: 35.5 }] });
  expect((received.at(-1)!.body!.entries as Array<Record<string, unknown>>)[0].locationId).toMatch(/^loc-/);
  await expect(view.locator(".inv-toast")).toContainText("“洗衣液”已入库");

  await view.getByRole("radio", { name: "已入库" }).click();
  const row = view.locator(".inv-buy-row", { hasText: "洗衣液" });
  await expect(row.locator(".inv-buy-money")).toHaveText("¥35.5");
  await expect(row.locator(".inv-buy-place")).toHaveText("储藏室 › 货架");
  await expect(view.locator(".inv-stat").nth(2)).toContainText("¥71.5");

  await view.locator(".inv-nav-item", { hasText: "全部物品" }).click();
  await expect(view.locator(".inv-card-name strong", { hasText: "洗衣液" })).toBeVisible();
});

test("批量入库到“未放置”后提示去放置；补货加到原物品上", async ({ page }) => {
  const view = await openPurchases(page);
  const daily = view.locator(".inv-section", { hasText: "日用品" });
  await daily.getByRole("checkbox", { name: "全选 日用品" }).check();
  await expect(view.locator(".inv-batch")).toContainText("已选 2 项");
  await view.locator(".inv-batch").getByRole("button", { name: "入库" }).click();
  const modal = page.locator(".modal", { hasText: "入库 2 项" });
  await expect(modal.locator(".inv-receive-row", { hasText: "抽纸" }).locator(".chip")).toContainText("补货 · 现有 2包");
  // 新物品改放“未放置”。
  await modal.locator(".inv-receive-row", { hasText: "洗衣液" }).locator(".inv-picker-btn").click();
  const picker = page.locator(".modal", { has: page.locator(".modal-header", { hasText: /^放到$/ }) });
  await picker.getByRole("option", { name: "未放置" }).click();
  await picker.getByRole("button", { name: "移到 未放置" }).click();
  await expect(modal.locator(".inv-receive-row", { hasText: "洗衣液" }).locator(".inv-picker-btn")).toContainText("未放置");
  await modal.getByRole("button", { name: /入库/ }).click();
  const received = await apiCalls(page, "POST", "purchases/receive");
  const entries = received.at(-1)!.body!.entries as Array<Record<string, unknown>>;
  expect(entries.map(e => e.locationId === null)).toEqual(expect.arrayContaining([true, false]));
  await expect(view.locator(".inv-toast")).toContainText("1 件还没放好");
  await expect(view.locator(".inv-notice")).toContainText("洗衣液");
  await expect(view.locator(".inv-nav-item", { hasText: "采购" }).locator(".inv-count")).toHaveCount(0);

  // 抽纸：2 + 3 = 5 包，不再库存不足。
  await view.locator(".inv-nav-item", { hasText: "提醒" }).click();
  await expect(view.locator(".inv-section", { hasText: "库存不足" })).toHaveCount(0);
});

test("提醒页与物品详情：已在采购清单、加入采购", async ({ page }) => {
  const view = await openInventory(page);
  await view.locator(".inv-nav-item", { hasText: "概览" }).click();
  await expect(view.locator(".inv-stat", { hasText: "待采购" })).toContainText("本月已花 ¥36");
  await view.locator(".inv-nav-item", { hasText: "提醒" }).click();
  const low = view.locator(".inv-section", { hasText: "库存不足" });
  await expect(low.getByRole("button", { name: "已在采购清单" })).toBeVisible();
  await expect(low.getByRole("button", { name: "加入采购清单（0）" })).toBeDisabled();
  await expect(view.locator(".inv-reminder-note .chip")).toHaveText("物品");

  // 物品详情：加入采购（补货）。
  await view.getByLabel("找东西").fill("充电器");
  await view.locator(".inv-result .inv-result-main").click();
  const detail = view.locator(".inv-detail");
  await detail.getByRole("button", { name: "加入采购" }).click();
  const created = await apiCalls(page, "POST", "spaces/space-family/purchases");
  expect(created.at(-1)!.body).toMatchObject({ name: "笔记本充电器", quantity: 1 });
  await expect(detail.getByRole("button", { name: "采购中" })).toBeVisible();
  await expect(detail.locator(".inv-buy-mini.is-pending")).toContainText("待购买 ×1");

  // 纯牛奶有一条已入库记录。
  await view.getByLabel("找东西").fill("牛奶");
  await view.locator(".inv-result .inv-result-main").click();
  await expect(detail.locator(".inv-buy-mini").first()).toContainText("盒马");
  await expect(detail.locator(".inv-buy-mini").first()).toContainText("¥36");
});

test("发到便签：按分类生成采购清单", async ({ page }) => {
  const view = await openPurchases(page);
  await view.locator(".inv-pane-head").getByRole("button", { name: "发到便签" }).click();
  const todos = await invokeCalls(page, "inventory_create_todo");
  const md = today().slice(5).replace("-", "/");
  expect(todos.at(-1)!.args).toMatchObject({
    kind: "shopping",
    title: `[物品] 采购清单（${md}）`,
    content: "- [ ] 洗衣液 ×1瓶（京东）\n- [ ] 抽纸 ×3包"
  });
  await expect(view.locator(".inv-toast")).toContainText("已发到便签（2 项）");
});

test("编辑采购：已入库的只能改实付等字段；不支持采购的服务端不显示入口", async ({ page }) => {
  const view = await openPurchases(page);
  await view.getByRole("radio", { name: "已入库" }).click();
  await view.locator(".inv-buy-row", { hasText: "纯牛奶" }).locator(".inv-buy-main").click();
  const modal = page.locator(".modal", { hasText: "修改采购记录" });
  await expect(modal.getByLabel("名称 *")).toHaveCount(0);
  await modal.getByLabel("实付合计（元）").fill("33");
  await modal.getByRole("button", { name: /保存/ }).click();
  await expect(modal).toHaveCount(0);
  const patches = await apiCalls(page, "PATCH", "/purchases/");
  expect(patches.at(-1)!.body).toEqual({ paidAmount: 33 });
});

test("旧服务端：没有采购入口，提醒页仍是生成购物清单", async ({ page }) => {
  const view = await openInventory(page, { ...CLOUD_SEED, inventory: { features: ["inventory.core"] } });
  await expect(view.locator(".inv-nav-item", { hasText: "采购" })).toHaveCount(0);
  await view.locator(".inv-nav-item", { hasText: "概览" }).click();
  await expect(view.locator(".inv-stat", { hasText: "位置" })).toBeVisible();
  await expect(view.locator(".inv-stat", { hasText: "待采购" })).toHaveCount(0);
  await view.locator(".inv-nav-item", { hasText: "提醒" }).click();
  await expect(view.locator(".inv-section", { hasText: "库存不足" }).getByRole("button", { name: /生成购物清单/ })).toBeVisible();
});
