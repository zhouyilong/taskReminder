import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.9：工作台子应用“物品管理”与家庭组。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

const openInventory = async (page: Page, seed: Record<string, unknown> | null = CLOUD_SEED) => {
  const content = seed ? `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` : MOCK_SOURCE;
  await page.addInitScript({ content });
  await page.addInitScript(() => {
    try {
      localStorage.setItem("activeTab", "workbench");
      // v3.2.12 起物品管理默认在独立窗口打开；这里的用例在主窗口内测试。
      localStorage.setItem("workbench.openModes", JSON.stringify({ inventory: "tab" }));
    } catch {
      // 忽略
    }
  });
  await page.goto("/");
  const view = page.locator(".workbench");
  await view.locator(".wb-fav-tile", { hasText: "物品管理" }).click();
  return view;
};

type ApiCall = { method: string; path: string; body: Record<string, unknown> | null };
const apiCalls = async (page: Page, method: string, pathPart: string) =>
  (await invokeCalls(page, "inventory_api"))
    .map(call => call.args as unknown as ApiCall)
    .filter(call => call.method === method && call.path.includes(pathPart));

test("本地模式：说明需要云端模式", async ({ page }) => {
  const view = await openInventory(page, null);
  await expect(view.locator(".inv-gate")).toContainText("物品管理需要云端模式");
});

test("服务端不支持时提示升级", async ({ page }) => {
  const view = await openInventory(page, { ...CLOUD_SEED, inventory: { supported: false } });
  await expect(view.locator(".inv-gate")).toContainText("当前服务端版本不支持物品管理");
});

test("按位置浏览、找东西显示完整位置、查看详情", async ({ page }) => {
  const view = await openInventory(page);
  // 默认打开家庭空间的全部物品。
  await expect(view.locator(".inv-switcher-btn")).toContainText("我家");
  await expect(view.locator(".inv-card-name strong")).toHaveCount(7);

  // 位置树：展开主卧 → 衣柜，面包屑与子位置。
  const tree = view.locator(".inv-tree");
  await tree.locator(".inv-tree-row", { hasText: "主卧" }).getByRole("button", { name: "展开" }).click();
  await tree.locator(".inv-tree-row", { hasText: "衣柜" }).locator(".inv-tree-main").click();
  await expect(view.locator(".inv-title")).toHaveText("衣柜");
  await expect(view.locator(".inv-crumbs")).toContainText("主卧");
  await expect(view.locator(".inv-sub-card", { hasText: "第二层" })).toBeVisible();
  await expect(view.locator(".inv-card-name strong")).toHaveText(["冬季被芯 220×240", "羽绒服（黑）"]);

  // 找东西：结果突出位置路径。
  await view.getByLabel("找东西").fill("充电器");
  const result = view.locator(".inv-result");
  await expect(result).toHaveCount(1);
  await expect(result.locator(".inv-result-path")).toHaveText("储藏室 › 货架");
  await result.locator(".inv-result-main").click();
  const detail = view.locator(".inv-detail");
  await expect(detail.locator("h2")).toHaveText("笔记本充电器");
  await expect(detail.locator(".inv-where")).toContainText("储藏室 › 货架");

  // 数量 +1 只提交改动的字段。
  await detail.getByRole("button", { name: "加一" }).click();
  const patches = await apiCalls(page, "PATCH", "/items/");
  expect(patches.at(-1)!.body).toEqual({ quantity: 2 });
});

test("添加物品：名称 ×数量 与连续添加", async ({ page }) => {
  const view = await openInventory(page);
  await view.getByRole("button", { name: "添加物品", exact: true }).click();
  const modal = page.locator(".modal", { hasText: "添加物品" });
  await modal.getByPlaceholder("如：护照、5 号电池 ×4").fill("5 号电池 ×4");
  await expect(modal).toContainText("识别到数量 4");
  await modal.getByRole("checkbox", { name: /连续添加/ }).check();
  await modal.getByRole("button", { name: /保存/ }).click();
  await expect(modal.getByPlaceholder("如：护照、5 号电池 ×4")).toHaveValue("");
  const created = await apiCalls(page, "POST", "spaces/space-family/items");
  expect(created.at(-1)!.body).toMatchObject({ name: "5 号电池", quantity: 4, status: "stored" });
  await modal.getByRole("button", { name: "取消" }).click();
  await expect(view.locator(".inv-card-name strong", { hasText: "5 号电池" })).toBeVisible();
});

test("提醒中心：加入待办与生成购物清单", async ({ page }) => {
  // 不支持采购的服务端（v3.2.24 之前）仍是“生成购物清单”。
  const view = await openInventory(page, { ...CLOUD_SEED, inventory: { features: ["inventory.core"] } });
  await view.locator(".inv-nav-item", { hasText: "提醒" }).click();
  const expired = view.locator(".inv-section", { hasText: "已过期" });
  await expect(expired.locator(".inv-reminder")).toContainText("布洛芬缓释胶囊");
  await expect(expired.locator(".inv-reminder .chip.is-danger")).toHaveText("过期 3 天");
  await expired.getByRole("button", { name: "加入待办" }).click();
  const todos = await invokeCalls(page, "inventory_create_todo");
  expect(todos.at(-1)!.args).toMatchObject({ kind: "expire", title: "[物品] 布洛芬缓释胶囊 已过期" });
  await expect(expired.getByRole("button", { name: "已在待办" })).toBeVisible();
  await expect(view.locator(".inv-toast")).toContainText("已加入待办");

  const low = view.locator(".inv-section", { hasText: "库存不足" });
  await low.getByRole("button", { name: /生成购物清单/ }).click();
  const list = await invokeCalls(page, "inventory_create_todo");
  expect(list.at(-1)!.args).toMatchObject({ kind: "shopping", content: "- [ ] 抽纸（包）" });

  // 借出：已归还。
  const lent = view.locator(".inv-section", { hasText: "借出未还" });
  await lent.getByRole("button", { name: "已归还" }).click();
  const patches = await apiCalls(page, "PATCH", "/items/");
  expect(patches.at(-1)!.body).toEqual({ status: "stored" });
});

test("家庭：同意邀请、邀请成员、切换空间", async ({ page }) => {
  const view = await openInventory(page);
  const switcher = view.locator(".inv-switcher");
  await expect(switcher.locator(".inv-dot")).toBeVisible();
  await switcher.locator(".inv-switcher-btn").click();
  await expect(switcher.locator(".inv-invite-card")).toContainText("小张 邀请你加入家庭 「张家老宅」");
  await switcher.getByRole("button", { name: "同意加入" }).click();
  await expect(view.locator(".inv-switcher-btn")).toContainText("张家老宅");

  // 切回我家，在家庭与成员里邀请。
  await view.locator(".inv-switcher-btn").click();
  await switcher.getByRole("menuitemradio", { name: /我家/ }).click();
  await view.locator(".inv-nav-item", { hasText: "家庭与成员" }).click();
  await expect(view.locator(".inv-member")).toHaveCount(4);
  await expect(view.locator(".inv-member.is-pending")).toContainText("郑阿姨");
  await view.getByLabel("输入账号或昵称").fill("zh");
  await view.locator(".inv-user", { hasText: "小张" }).getByRole("button", { name: "邀请" }).click();
  const invites = await apiCalls(page, "POST", "/invites");
  expect(invites.at(-1)!.body).toEqual({ userIds: ["u-zhang"] });

  // 个人空间：说明页。
  await view.locator(".inv-switcher-btn").click();
  await switcher.getByRole("menuitemradio", { name: /我的物品/ }).click();
  await expect(view.locator(".inv-family-empty")).toContainText("个人空间");
});

test("创建家庭：一键创建常见房间", async ({ page }) => {
  const view = await openInventory(page);
  await view.locator(".inv-switcher-btn").click();
  await view.getByRole("menuitem", { name: "创建家庭" }).click();
  const modal = page.locator(".modal", { hasText: "创建家庭" });
  await modal.getByLabel("家庭名称").fill("爸妈家");
  await modal.getByRole("button", { name: "阳台" }).click();
  await modal.getByRole("button", { name: "书房" }).click();
  await modal.getByRole("button", { name: "创建并邀请家人" }).click();
  const created = await apiCalls(page, "POST", "inventory/spaces");
  const body = created.find(call => call.path === "inventory/spaces")!.body!;
  expect(body).toMatchObject({ name: "爸妈家", importPersonal: false });
  expect(body.rooms).toEqual(["客厅", "主卧", "次卧", "厨房", "卫生间", "书房", "储藏室"]);
  await expect(view.locator(".inv-switcher-btn")).toContainText("爸妈家");
  await expect(view.locator(".inv-tree-row")).toHaveCount(8);
});

test("工作台图标显示需关注数量角标", async ({ page }) => {
  const view = await openInventory(page);
  await expect(view.locator(".inv-card").first()).toBeVisible();
  await view.getByRole("button", { name: "工作台", exact: true }).click();
  // 与“今天”页“需要关注”同一份（v3.2.26）：3 件 7 天内要处理的 + 1 个待处理邀请；启动 5 秒后才请求。
  await expect(view.locator(".wb-fav-tile", { hasText: "物品管理" }).locator(".wb-badge")).toHaveText("4", { timeout: 10_000 });
});

for (const standalone of [false, true]) {
  test(`位置树右键复制包含空间名的完整路径（${standalone ? "独立窗口" : "主窗口"}）`, async ({ page, context }) => {
    await context.grantPermissions(["clipboard-read", "clipboard-write"]);
    if (standalone) {
      await page.addInitScript({ content: `
        window.__TAURI_MOCK_SEED__ = ${JSON.stringify(CLOUD_SEED)};
        ${MOCK_SOURCE}
        window.__TAURI_INTERNALS__.metadata.currentWindow.label = "workbench-inventory";
      ` });
      await page.goto("/standalone.html");
    } else {
      await openInventory(page);
    }
    const tree = page.locator(".inv-tree");
    for (const name of ["主卧", "衣柜"]) {
      await tree.locator(".inv-tree-row", { hasText: name }).getByRole("button", { name: "展开" }).click();
    }
    await tree.locator(".inv-tree-name", { hasText: "第二层" }).click({ button: "right" });
    await page.getByRole("button", { name: "复制位置路径" }).click();
    await expect(page.locator(".inv-toast")).toContainText("已复制位置路径");
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe("我家 › 主卧 › 衣柜 › 第二层");
    await expect(tree.locator(".inv-tree-row.is-active")).toHaveCount(0);
  });
}
