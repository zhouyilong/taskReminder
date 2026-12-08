import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.2：四象限、专注计时与回顾卡片。只断言界面与 invoke 参数。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const pad = (value: number) => String(value).padStart(2, "0");
const dateKey = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
const yesterday = () => {
  const date = new Date();
  date.setDate(date.getDate() - 1);
  return dateKey(date);
};

const openTab = async (app: Page, label: string) => {
  await app.locator(".sidebar").getByText(label, { exact: true }).click();
  await expect(app.locator(".section-title")).toHaveText(label);
};

test("四象限：拖动卡片同时修改优先级与加急", async ({ app }) => {
  await openTab(app, "四象限");
  const later = app.locator('[data-quadrant="later"]');
  const doNow = app.locator('[data-quadrant="do"]');
  // “写季度报告”优先级高、未加急：重要不紧急；“买菜”无优先级：不重要不紧急。
  await expect(app.locator('[data-quadrant="plan"]')).toContainText("写季度报告");
  const card = later.locator(".quadrant-item", { hasText: "买菜" });
  await expect(card).toBeVisible();

  const from = await card.boundingBox();
  const to = await doNow.locator(".quadrant-list").boundingBox();
  await app.mouse.move(from!.x + 40, from!.y + from!.height / 2);
  await app.mouse.down();
  await app.mouse.move(from!.x + 60, from!.y + 20, { steps: 3 });
  await app.mouse.move(to!.x + to!.width / 2, to!.y + 20, { steps: 8 });
  await app.mouse.up();

  await expect(doNow).toContainText("买菜");
  const [call] = await invokeCalls(app, "set_task_quadrant");
  expect(call.args).toMatchObject({ id: "t-groceries", priority: 3, urgent: true });
});

test("四象限：在象限中添加待办带上优先级与加急", async ({ app }) => {
  await openTab(app, "四象限");
  const input = app.locator('[data-quadrant="delegate"] .quadrant-add input');
  await input.fill("回复邮件");
  await input.press("Enter");
  await expect(app.locator('[data-quadrant="delegate"]')).toContainText("回复邮件");
  const [create] = await invokeCalls(app, "create_task");
  expect(create.args.payload).toMatchObject({ description: "回复邮件", priority: 0 });
  const urgent = await invokeCalls(app, "set_task_urgent");
  expect(urgent.at(-1)?.args).toMatchObject({ urgent: true });
});

test("专注：开始、暂停与结束番茄钟", async ({ app }) => {
  await openTab(app, "专注");
  await expect(app.locator(".focus-time")).toHaveText("25:00");
  await app.locator(".focus-task-select").selectOption({ label: "写季度报告" });
  await app.getByRole("button", { name: "开始专注 25 分钟" }).click();
  const [start] = await invokeCalls(app, "focus_start");
  expect(start.args.payload).toMatchObject({ mode: "pomodoro", taskId: "t-report" });
  await expect(app.locator(".focus-current-task")).toHaveText("写季度报告");
  // 计时中侧边栏显示剩余时间。
  await expect(app.locator(".tab-button", { hasText: "专注" }).locator(".tab-badge")).toBeVisible();

  await app.getByRole("button", { name: "暂停" }).click();
  await expect(app.locator(".focus-phase")).toHaveText("专注 · 已暂停");
  await app.getByRole("button", { name: "结束" }).click();
  expect(await invokeCalls(app, "focus_stop")).toHaveLength(1);
  await expect(app.getByRole("button", { name: "开始专注 25 分钟" })).toBeVisible();
});

test("专注：在待办右键开始计时并跳到专注页", async ({ app }) => {
  const row = app.locator(".table-row", { has: app.locator(".task-title-text", { hasText: "买菜" }) });
  await row.click({ button: "right" });
  await app.locator(".context-menu").getByText("开始计时").click();
  await expect(app.locator(".section-title")).toHaveText("专注");
  const [start] = await invokeCalls(app, "focus_start");
  expect(start.args.payload).toMatchObject({ mode: "stopwatch", taskId: "t-groceries" });
  await expect(app.locator(".focus-phase")).toHaveText("正计时");
});

test("回顾：首次打开弹出昨日回顾，知道了之后记为已看过", async ({ page }) => {
  const seed = { withDefaults: true, reviewState: { daily: "", weekly: "9999-12-31" } };
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` });
  await page.goto("/");
  const modal = page.locator(".modal", { hasText: "昨日回顾" });
  await expect(modal).toBeVisible();
  // 昨天完成的“交电费”、逾期的“预约牙医”。
  await expect(modal).toContainText("交电费");
  await expect(modal).toContainText("预约牙医");
  await modal.getByRole("button", { name: "知道了" }).click();
  await expect(modal).toBeHidden();
  const marks = await invokeCalls(page, "mark_review_shown");
  expect(marks.at(-1)?.args).toEqual({ scope: "day", key: yesterday() });
});
