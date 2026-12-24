import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.15：工作台设置（打开方式、标签上限）、聊天左栏收起、本地接口的阅读成长范围。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const boot = async (page: Page, tab: string, storage: Record<string, string> = {}, seed: Record<string, unknown> | null = null) => {
  const content = seed ? `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` : MOCK_SOURCE;
  await page.addInitScript({ content });
  await page.addInitScript(
    ([activeTab, entries]) => {
      localStorage.setItem("activeTab", activeTab);
      for (const [key, value] of Object.entries(entries)) localStorage.setItem(key, value);
    },
    [tab, storage] as const
  );
  await page.goto("/");
};

const openApp = async (view: ReturnType<Page["locator"]>, name: string) => {
  const home = view.locator(".wb-home-btn");
  if (await home.isVisible()) await home.click();
  await view.locator(".wb-card", { hasText: name }).locator(".wb-card-main").click();
  await expect(view.locator(".wb-tab.is-active")).toContainText(name);
};

test("主设置里不再有打开方式，改到工作台设置", async ({ page }) => {
  await boot(page, "workbench");
  await page.getByRole("button", { name: "设置", exact: true }).click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "应用设置" }) });
  await modal.getByRole("tab", { name: "通用" }).click();
  await expect(modal.getByText("物品管理打开方式")).toHaveCount(0);
  await page.keyboard.press("Escape");

  const view = page.locator(".workbench");
  await view.getByRole("button", { name: "工作台设置" }).click();
  const settings = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "工作台设置" }) });
  // 列出全部应用，新增应用自动出现。
  await expect(settings.locator(".wbs-app")).toHaveCount(10);
  await expect(settings.getByLabel("同时保留的应用")).toHaveValue("3");
  // 小工具也能设置为独立窗口打开。
  await settings.getByLabel("JSON 格式化的打开方式").selectOption("window");
  expect(await page.evaluate(() => localStorage.getItem("workbench.openModes"))).toBe(JSON.stringify({ "json-format": "window" }));
  await settings.getByPlaceholder("搜索应用").fill("收纳");
  await expect(settings.locator(".wbs-app")).toHaveCount(1);
  await settings.getByRole("button", { name: "完成" }).click();
  await expect(settings).toHaveCount(0);

  await view.locator(".wb-card", { hasText: "JSON 格式化" }).locator(".wb-card-main").click();
  expect((await invokeCalls(page, "open_standalone")).map(call => call.args)).toEqual([{ appKey: "json-format", conversationId: null }]);

  // 恢复默认。
  await view.getByRole("button", { name: "工作台设置" }).click();
  await settings.getByRole("button", { name: "恢复默认" }).click();
  await expect(settings.getByLabel("JSON 格式化的打开方式")).toHaveValue("tab");
  expect(await page.evaluate(() => localStorage.getItem("workbench.openModes"))).toBeNull();
});

test("标签默认最多 3 个，超出时关掉最久没用的；调小上限立即收敛", async ({ page }) => {
  await boot(page, "workbench");
  const view = page.locator(".workbench");
  await openApp(view, "工作日计算");
  await openApp(view, "时间戳转换");
  await openApp(view, "JSON 格式化");
  // 切回工作日计算：时间戳转换变成最久没用的。
  await view.locator(".wb-tab", { hasText: "工作日计算" }).locator(".wb-tab-main").click();
  await openApp(view, "二维码生成");
  await expect(view.locator(".wb-tab .wb-tab-name")).toHaveText(["工作日计算", "JSON 格式化", "二维码生成"]);

  await view.locator(".wb-home-btn").click();
  await view.getByRole("button", { name: "工作台设置" }).click();
  const settings = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "工作台设置" }) });
  await settings.getByLabel("同时保留的应用").selectOption("2");
  expect(await page.evaluate(() => localStorage.getItem("workbench.maxTabs"))).toBe("2");
  // 使用顺序：二维码生成 > 工作日计算 > JSON 格式化，调成 2 个时关掉 JSON 格式化。
  await expect(view.locator(".wb-tab .wb-tab-name")).toHaveText(["工作日计算", "二维码生成"]);
  await settings.getByRole("button", { name: "完成" }).click();
  await openApp(view, "随机抽签");
  await expect(view.locator(".wb-tab")).toHaveCount(2);
});

test("聊天左栏可以收起为头像窄栏并记在本机", async ({ page }) => {
  const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
  await boot(page, "chat", {}, { cloud });
  const layout = page.locator(".chat-layout");
  await expect(layout).toBeVisible();
  await page.getByRole("button", { name: "收起会话列表" }).click();
  await expect(layout).toHaveClass(/is-aside-collapsed/);
  await expect(page.locator(".chat-aside-full")).toBeHidden();
  const rail = page.locator(".chat-rail");
  await expect(rail.locator(".chat-rail-item").first()).toBeVisible();
  await expect(rail.locator(".chat-unread.is-corner")).toHaveText(["2"]);
  expect(await page.evaluate(() => localStorage.getItem("chatAsideCollapsed"))).toBe("1");

  // 没打开会话时 Ctrl+F 先展开再聚焦搜索框（打开会话后 Ctrl+F 是搜索聊天记录）。
  await page.keyboard.press("Control+f");
  await expect(page.locator(".chat-aside-full")).toBeVisible();
  await expect(page.locator(".chat-aside-full input[data-shortcut='search']")).toBeFocused();
  await page.getByRole("button", { name: "收起会话列表" }).click();

  // 窄栏里点头像打开会话。
  await rail.getByRole("button", { name: "爱丽丝" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(3);

  // Ctrl+B 切换；刷新后保持。
  await page.keyboard.press("Control+b");
  await expect(layout).not.toHaveClass(/is-aside-collapsed/);
  await page.keyboard.press("Control+b");
  await expect(layout).toHaveClass(/is-aside-collapsed/);
  await page.reload();
  await expect(page.locator(".chat-layout")).toHaveClass(/is-aside-collapsed/);
  await page.getByRole("button", { name: "展开会话列表" }).click();
  await expect(page.locator(".chat-layout")).not.toHaveClass(/is-aside-collapsed/);
});

test("本地接口：阅读成长范围默认不允许，开放全部读者时先确认", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "AI 与本地接口" }).click();
  const section = app.locator("#local-api-settings");
  await section.getByText("启用本地接口").click();
  await expect(section).toContainText("运行中");
  await expect(section.getByRole("radio", { name: "阅读成长：不允许" })).toBeChecked();
  await expect(section).toContainText("AI 不能访问阅读成长");

  await section.getByRole("radio", { name: "阅读成长：仅我自己" }).check();
  let calls = await invokeCalls(app, "save_local_api_config");
  expect(calls.at(-1)!.args.config).toMatchObject({ readingScope: "self", inventoryScope: "none" });
  await expect(section).toContainText("我自己的阅读概况");

  await section.getByRole("radio", { name: "阅读成长：我管理的全部读者" }).click();
  const confirm = app.locator(".modal", { hasText: "允许 AI 访问全部读者的阅读数据" });
  await expect(confirm).toContainText("经本地 AI");
  await confirm.getByRole("button", { name: "取消" }).click();
  await expect(section.getByRole("radio", { name: "阅读成长：仅我自己" })).toBeChecked();

  await section.getByRole("radio", { name: "阅读成长：我管理的全部读者" }).click();
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(section.getByRole("radio", { name: "阅读成长：我管理的全部读者" })).toBeChecked();
  calls = await invokeCalls(app, "save_local_api_config");
  expect(calls.at(-1)!.args.config).toMatchObject({ readingScope: "all" });

  // 改其他权限时保留阅读范围。
  await section.getByText("允许删除").click();
  calls = await invokeCalls(app, "save_local_api_config");
  expect(calls.at(-1)!.args.config).toMatchObject({ readingScope: "all", allowDelete: false });
});
