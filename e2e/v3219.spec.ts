import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, openRecurringForm, test } from "./fixtures";

// v3.2.19：设置保存的错误提示、聊天设置、提醒弹窗大小、间隔提醒的休息时段。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const open = async (page: Page, tab: string, seed: Record<string, unknown> = {}) => {
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}\nlocalStorage.setItem("activeTab", ${JSON.stringify(tab)});`
  });
  await page.goto("/");
  await expect(page.locator(".section-title").first()).toBeVisible();
};
const openSettings = async (page: Page, tab: string) => {
  await page.getByRole("button", { name: "设置", exact: true }).first().click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "应用设置" }) });
  await modal.getByRole("tab", { name: tab, exact: true }).click();
  return modal;
};

test("设置保存失败时写明原因并停在原处，修好后可以再次保存", async ({ page }) => {
  await open(page, "tasks", { failures: { save_settings: "database is locked" } });
  const modal = await openSettings(page, "提醒");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal.getByRole("alert")).toHaveText("保存失败：database is locked");
  await page.evaluate(() => delete (window as any).__TAURI_MOCK__.failures.save_settings);
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toHaveCount(0);
});

test("分钟数留空时指出是哪一项，不提交", async ({ page }) => {
  await open(page, "tasks");
  const modal = await openSettings(page, "提醒");
  await modal.locator('input[type="number"]').fill("");
  await modal.getByRole("tab", { name: "通用" }).click();
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal.getByRole("alert")).toContainText("稍后提醒分钟数");
  await expect(modal.getByRole("tab", { name: "提醒", exact: true })).toHaveAttribute("aria-selected", "true");
  expect(await invokeCalls(page, "save_settings")).toHaveLength(0);
});

test("开机自启没改时不写系统自启项；改动被拦截时其他设置照常保存并说明", async ({ page }) => {
  await open(page, "tasks", { failures: { set_autostart: "拒绝访问。 (os error 5)" } });
  let modal = await openSettings(page, "通用");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toHaveCount(0);
  expect(await invokeCalls(page, "set_autostart")).toHaveLength(0);

  modal = await openSettings(page, "通用");
  await modal.getByLabel("开机自启").check();
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal.getByRole("alert")).toContainText("其他设置已保存，但开机自启修改失败");
  await expect(modal.getByRole("alert")).toContainText("拒绝访问");
  await expect(modal.getByLabel("开机自启")).not.toBeChecked();
  expect(await invokeCalls(page, "save_settings")).toHaveLength(2);
});

test("退出登录等待确认：点取消不退出", async ({ page }) => {
  await open(page, "tasks", { cloud, confirmAnswer: "Cancel" });
  const modal = await openSettings(page, "云端同步");
  await modal.getByRole("button", { name: "退出登录" }).click();
  await expect.poll(async () => (await invokeCalls(page, "plugin:dialog|message")).length).toBe(1);
  expect(await invokeCalls(page, "cloud_logout")).toHaveLength(0);
});

test("提醒弹窗大小：可预览、恢复默认，保存后写入设置", async ({ page }) => {
  await open(page, "tasks");
  const modal = await openSettings(page, "提醒");
  const slider = modal.getByLabel("提醒弹窗大小");
  await expect(slider).toHaveValue("100");
  await expect(modal.getByRole("button", { name: "恢复默认" })).toHaveCount(0);
  await slider.fill("150");
  await modal.getByRole("button", { name: "预览弹窗" }).click();
  expect((await invokeCalls(page, "preview_notification_popup")).map(call => call.args)).toEqual([{ scale: 150, screen: "cursor" }]);
  await modal.getByRole("button", { name: "恢复默认" }).click();
  await expect(slider).toHaveValue("100");
  await slider.fill("180");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toHaveCount(0);
  expect((await invokeCalls(page, "save_settings"))[0].args).toMatchObject({ settings: { notificationScale: 180 } });
});

test("弹窗页面显示预览示例，点击立即收起，有提醒时提醒优先", async ({ page }) => {
  await page.setViewportSize({ width: 340, height: 154 });
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = { notificationPreviewing: true };\n${MOCK_SOURCE}` });
  await page.goto("/notification.html");
  const sample = page.locator(".notification-window.is-preview");
  await expect(sample).toContainText("大小预览");
  const box = await sample.locator(".notification-actions .button").last().boundingBox();
  expect(box!.y + box!.height).toBeLessThanOrEqual(154);
  await sample.click();
  expect(await invokeCalls(page, "end_notification_preview")).toHaveLength(1);
  const emit = (event: string, payload: unknown) =>
    page.evaluate(([name, data]) => (window as any).__TAURI_MOCK__.emit(name, data), [event, payload] as const);
  await emit("notification-queue", [
    { recordId: "r", reminderId: "t", reminderType: "TASK", description: "开会", snoozeMinutes: 5, scheduledTime: null, sound: false }
  ]);
  await expect(page.locator(".notification-body")).toHaveText("开会");
  await emit("notification-preview", false);
  await expect(page.locator(".notification-body")).toHaveText("开会");
});

test("聊天设置集中在一处，默认不在提醒框显示消息内容", async ({ page }) => {
  await open(page, "chat", { cloud });
  await expect(page.locator(".section-heading input")).toHaveCount(0);
  await page.getByRole("button", { name: "聊天设置" }).click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "聊天设置" }) });
  const popup = modal.getByRole("checkbox", { name: /新消息弹出提醒/ });
  const content = modal.getByRole("checkbox", { name: /显示消息内容/ });
  await expect(popup).toBeChecked();
  await expect(modal.getByRole("checkbox", { name: /提示音/ })).toBeChecked();
  await expect(modal.getByRole("checkbox", { name: /聊天特效/ })).toBeChecked();
  await expect(content).not.toBeChecked();
  await content.click();
  await expect(content).toBeChecked();
  await popup.click();
  await expect(content).toBeDisabled();
  expect((await invokeCalls(page, "chat_set_preferences")).map(call => call.args.preferences)).toEqual([
    { notificationEnabled: true, soundEnabled: true, showContent: true, openInMain: false },
    { notificationEnabled: false, soundEnabled: true, showContent: true, openInMain: false }
  ]);
  await modal.getByRole("button", { name: "完成" }).click();
  await expect(modal).toHaveCount(0);
});

test("区间间隔可以加多段休息时段，提交到附加参数", async ({ page }) => {
  await open(page, "recurring");
  const form = await openRecurringForm(page);
  await form.getByPlaceholder("输入提醒描述").fill("喝水");
  await form.getByRole("button", { name: "更多选项" }).click();
  const add = form.getByRole("button", { name: "添加时段" });
  await add.click();
  await add.click();
  await add.click();
  await expect(form.locator(".rest-period")).toHaveCount(3);
  await expect(form.locator(".recurring-preview")).toContainText("接下来");
  await form.getByRole("button", { name: "移除休息时段 3" }).click();
  await form.getByRole("button", { name: "添加提醒" }).click();
  await expect.poll(async () => (await invokeCalls(page, "create_recurring_task")).length).toBe(1);
  expect((await invokeCalls(page, "create_recurring_task"))[0].args).toMatchObject({
    payload: {
      repeatMode: "INTERVAL_RANGE",
      repeatOptions: { restPeriods: [{ start: "12:00", end: "14:00" }, { start: "18:00", end: "19:00" }] }
    }
  });
  // 再次新建时草稿复位，更多选项收起。
  await openRecurringForm(page);
  await expect(form.getByPlaceholder("输入提醒描述")).toHaveValue("");
  await expect(form.getByRole("button", { name: "更多选项" })).toHaveAttribute("aria-expanded", "false");
  await expect(form.locator(".rest-period")).toHaveCount(0);
  await expect(page.locator(".col-rule", { hasText: "12:00 - 14:00、18:00 - 19:00 不提醒" })).toBeVisible();
});
