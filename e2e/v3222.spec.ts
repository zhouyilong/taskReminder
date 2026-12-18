import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, openRecurringForm, test } from "./fixtures";

// v3.2.22：提前提醒避开非工作日、聊天图标按钮、文件传输助手的微盘。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;

const openChat = async (page: Page) => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");` });
  await page.goto("/");
};

test("提前提醒可勾选避开非工作日，预览显示实际那天", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = await openRecurringForm(app);
  await form.getByPlaceholder("输入提醒描述").fill("信用卡还款");
  await form.locator("select").first().selectOption({ label: "每月固定时间" });
  const avoid = form.getByRole("checkbox", { name: "避开非工作日" });
  await expect(avoid).toHaveCount(0);
  await form.getByLabel("提前提醒").selectOption({ label: "提前 1 天" });
  await expect(form.locator(".recurring-preview")).toContainText("提前提醒在 2027-09-14");
  await avoid.check();
  await expect(form.locator(".recurring-preview")).toContainText("提前提醒在 2027-09-10");
  await form.getByRole("button", { name: "添加提醒" }).click();
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({ repeatMode: "MONTHLY", repeatOptions: { advanceDays: 1, advanceWorkday: true } });
  await expect(app.locator(".table-row", { hasText: "信用卡还款" })).toContainText("（提前 1 天，避开非工作日）");
});

test("聊天按钮改为图标：标题栏、加号菜单与会话头部", async ({ page }) => {
  await openChat(page);
  const heading = page.locator(".chat-heading-actions");
  await expect(heading.getByRole("button", { name: "聊天设置" })).toHaveText("");
  await expect(heading.getByRole("button", { name: "独立窗口" })).toHaveText("");

  await page.getByRole("button", { name: "发起聊天" }).click();
  const menu = page.locator(".context-menu");
  await expect(menu).toContainText("发起私聊");
  await menu.getByText("发起私聊", { exact: true }).click();
  await expect(page.locator(".segmented-item.active")).toHaveText("联系人");

  await page.locator(".segmented-item", { hasText: "会话" }).click();
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  const header = page.locator(".chat-thread-header");
  const mute = header.getByRole("button", { name: "免打扰" });
  await expect(mute).toHaveAttribute("aria-pressed", "false");
  await mute.click();
  await expect(header.getByRole("button", { name: "已免打扰" })).toHaveAttribute("aria-pressed", "true");
  for (const name of ["语音通话", "微盘", "搜索", "更多操作"]) {
    await expect(header.getByRole("button", { name, exact: true })).toHaveText("");
  }
});

test("微盘列表里有文件传输助手，排在我的微盘之后", async ({ page }) => {
  const metadata = { currentWindow: { label: "workbench-drive" }, currentWebview: { label: "workbench-drive", windowLabel: "workbench-drive" } };
  await page.addInitScript({ content: `${seeded({ cloud })}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};` });
  await page.goto("/standalone.html");
  const spaces = page.locator(".drv-space");
  await expect(spaces.nth(0)).toContainText("我的微盘");
  await expect(spaces.nth(1)).toContainText("文件传输助手");
  await spaces.nth(1).click();
  await expect(page.locator(".drv-head")).toContainText("只有你自己能看到");
  await expect
    .poll(async () => (await invokeCalls(page, "drive_api")).map(call => String(call.args.path)))
    .toContain("drive/spaces/c-transfer/snapshot");
});
