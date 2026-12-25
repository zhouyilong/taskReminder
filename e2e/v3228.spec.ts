import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.28：采购发到家庭待办，家人勾完成后回到采购页“已买到，待入库”。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

const openPurchases = async (page: Page, seed: Record<string, unknown> = CLOUD_SEED) => {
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
  await view.locator(".inv-nav-item", { hasText: "采购" }).click();
  await expect(view.locator(".inv-title")).toHaveText("采购");
  return view;
};

type ApiCall = { method: string; path: string; body: Record<string, unknown> | null };
const lastPost = async (page: Page, pathPart: string) =>
  (await invokeCalls(page, "inventory_api"))
    .map(call => call.args as unknown as ApiCall)
    .filter(call => call.method === "POST" && call.path.includes(pathPart))
    .at(-1);

const day = (offset: number) => {
  const date = new Date();
  date.setDate(date.getDate() + offset);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
};

/** 家人（或自己）在家庭日历里勾完成或取消。 */
const complete = (page: Page, entryId: string, done: boolean) =>
  page.evaluate(
    ([id, value]) =>
      (window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown) => Promise<unknown> } }).__TAURI_INTERNALS__.invoke(
        "family_api",
        { method: "POST", path: `family/spaces/space-family/entries/${id}/complete`, body: { occurrence: "once", done: value } }
      ),
    [entryId, done] as const
  );

test("发到家庭待办：合成一条，勾完成后待入库", async ({ page }) => {
  const view = await openPurchases(page);
  await expect(view.getByRole("button", { name: "发到便签" })).toHaveCount(0);
  await view.locator(".inv-pane-head").getByRole("button", { name: "发到家庭待办" }).click();

  const modal = page.locator(".modal", { hasText: "发到家庭待办" });
  await expect(modal).toContainText("洗衣液");
  await expect(modal).toContainText("抽纸");
  // 默认带上最早的希望日期；没指定谁去买时提醒全家。
  await expect(modal.getByLabel("哪天去买")).toHaveValue(day(2));
  await expect(modal).toContainText("不选就是谁都可以买。会提醒：全家");
  await modal.getByRole("button", { name: "妈妈" }).click();
  await expect(modal).toContainText("会提醒：妈妈");
  await modal.getByRole("button", { name: /发送 2 项/ }).click();
  await expect(modal).toHaveCount(0);

  const sent = await lastPost(page, "purchases/family-todo");
  expect(sent!.body).toMatchObject({ startDate: day(2), startTime: null, userIds: ["u-mom"] });
  expect(sent!.body!.ids).toHaveLength(2);
  const entryId = sent!.body!.id as string;
  await expect(view.locator(".inv-toast")).toContainText("已发到家庭待办（2 项）");

  // 行上有标记，点开到家庭日历的那条待办；都发过了就不能再发。
  await expect(view.locator(".inv-buy-row .chip", { hasText: "家庭待办" })).toHaveCount(2);
  await expect(view.locator(".inv-pane-head").getByRole("button", { name: "发到家庭待办" })).toBeDisabled();
  await view.locator(".inv-buy-row", { hasText: "洗衣液" }).getByRole("button", { name: "家庭待办" }).click();
  const opened = await invokeCalls(page, "open_standalone");
  expect(opened.at(-1)!.args).toMatchObject({ appKey: "family", target: { app: "family", spaceId: "space-family", page: "todos", entryId } });

  // 勾完成：不自动入库，单独一组。
  await complete(page, entryId, true);
  const bought = view.locator(".inv-section", { hasText: "已买到，待入库" });
  await expect(bought.locator(".inv-buy-row")).toHaveCount(2);
  await expect(bought.locator(".inv-buy-row").first()).toContainText("我 ");
  await expect(view.locator(".inv-stat").nth(0)).toContainText("待购买0");

  // 误勾：取消完成后恢复。
  await complete(page, entryId, false);
  await expect(bought).toHaveCount(0);
  await complete(page, entryId, true);

  // 没买到：回到待购买，可以重新发送。
  await bought.getByRole("button", { name: "没买到 抽纸" }).click();
  await expect(bought.locator(".inv-buy-row")).toHaveCount(1);
  await expect(view.locator(".inv-toast")).toContainText("“抽纸”已恢复为待购买");
  await expect(view.locator(".inv-pane-head").getByRole("button", { name: "发到家庭待办" })).toBeEnabled();

  await bought.getByRole("button", { name: "全部入库" }).click();
  const receive = page.locator(".modal", { hasText: "入库：洗衣液" });
  await receive.getByRole("button", { name: /入库/ }).click();
  await expect(bought).toHaveCount(0);
  expect((await lastPost(page, "purchases/receive"))!.body!.entries).toHaveLength(1);
});

test("只发勾选的项，可以指定时间或不设日期", async ({ page }) => {
  const view = await openPurchases(page);
  await view.getByRole("checkbox", { name: "选择 抽纸" }).check();
  await view.locator(".inv-batch").getByRole("button", { name: "发到家庭待办" }).click();
  const modal = page.locator(".modal", { hasText: "发到家庭待办" });
  // 抽纸没有希望日期：默认不带日期。
  await expect(modal.getByLabel("哪天去买")).toHaveValue("");
  await expect(modal).toContainText("没有日期，不提醒。");
  await modal.getByLabel("哪天去买").fill(day(1));
  await modal.getByRole("checkbox", { name: "指定时间" }).check();
  await modal.getByRole("button", { name: /发送 1 项/ }).click();
  await expect(modal).toHaveCount(0);
  expect((await lastPost(page, "purchases/family-todo"))!.body).toMatchObject({ startDate: day(1), startTime: "18:00", userIds: [] });
  await expect(view.locator(".inv-batch")).toHaveCount(0);
});

test("不支持的服务端不显示入口", async ({ page }) => {
  const view = await openPurchases(page, {
    ...CLOUD_SEED,
    inventory: { features: ["inventory.core", "inventory.purchase"] }
  });
  await expect(view.locator(".inv-buy-row").first()).toBeVisible();
  await expect(view.getByRole("button", { name: "发到家庭待办" })).toHaveCount(0);
});

test("个人空间没有家庭待办", async ({ page }) => {
  const view = await openPurchases(page);
  await view.locator(".inv-switcher-btn").click();
  await view.locator(".inv-switcher").getByText("我的物品").first().click();
  await view.locator(".inv-nav-item", { hasText: "采购" }).click();
  await expect(view.locator(".inv-title")).toHaveText("采购");
  await expect(view.getByRole("button", { name: "发到家庭待办" })).toHaveCount(0);
});
