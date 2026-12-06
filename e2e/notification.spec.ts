import { test, expect, invokeCalls } from "./fixtures";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const reminder = {
  recordId: "rec-popup",
  reminderId: "t-report",
  reminderType: "TASK",
  description: "写季度报告",
  snoozeMinutes: 10,
  scheduledTime: null,
  sound: false
};

/** 用虚拟时钟打开提醒弹窗窗口，队列里放一条未处理的提醒。 */
const openPopup = async (page: Page, attentionUntilHandled: boolean) => {
  await page.clock.install();
  const seed = JSON.stringify({ notificationQueue: [reminder] });
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${seed};\n${MOCK_SOURCE}` });
  await page.addInitScript(persist => {
    const internals = (window as unknown as { __TAURI_INTERNALS__: { invoke: Function } }).__TAURI_INTERNALS__;
    const invoke = internals.invoke.bind(internals);
    internals.invoke = async (cmd: string, args: unknown) => {
      const result = await invoke(cmd, args);
      return cmd === "get_settings" ? { ...(result as object), attentionUntilHandled: persist } : result;
    };
  }, attentionUntilHandled);
  await page.goto("/notification.html");
  await expect(page.locator(".notification-body")).toHaveText("写季度报告");
};

test("持续到处理时弹窗超过 15 分钟也不自动关闭", async ({ page }) => {
  await openPopup(page, true);
  await expect(page.locator(".notification-meta")).toContainText("已停留");
  await expect(page.locator(".notification-meta")).not.toContainText("剩余");
  await expect(page.locator(".notification-progress")).toHaveCount(0);

  await page.clock.runFor("20:00");
  await expect(page.locator(".notification-body")).toHaveText("写季度报告");
  expect(await invokeCalls(page, "ack_notification")).toHaveLength(0);
});

test("未勾选持续到处理时保留 15 分钟自动关闭", async ({ page }) => {
  await openPopup(page, false);
  await expect(page.locator(".notification-meta")).toContainText("剩余");
  await expect(page.locator(".notification-progress")).toHaveCount(1);

  await page.clock.runFor("15:05");
  await expect(page.locator(".notification-window")).toHaveCount(0);
  const calls = await invokeCalls(page, "ack_notification");
  expect(calls).toHaveLength(1);
  expect((calls[0].args.payload as { action: string }).action).toBe("DISMISSED");
});

test("提前提醒（v3.2.0）：标题与说明，只能“知道了”", async ({ page }) => {
  const advance = {
    ...reminder,
    recordId: "rec-advance",
    reminderType: "RECURRING",
    description: "妈妈生日",
    advanceOf: "2099-09-15T20:00:00"
  };
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ notificationQueue: [advance] })};\n${MOCK_SOURCE}` });
  await page.goto("/notification.html");
  await expect(page.locator(".notification-body")).toHaveText("妈妈生日");
  await expect(page.locator(".notification-title")).toContainText("提前提醒");
  await expect(page.locator(".notification-advance")).toContainText("2099年9月15日");
  await expect(page.getByRole("button", { name: "稍后提醒" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "知道了" })).toBeVisible();
});

test("多次提醒与周年（v3.2.0）：弹窗标出第几次与第几周年", async ({ page }) => {
  const items = [
    { ...reminder, recordId: "rec-point", pointIndex: 2, pointCount: 3 },
    { ...reminder, recordId: "rec-anniversary", reminderType: "RECURRING", description: "结婚纪念日", anniversary: 10 }
  ];
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ notificationQueue: items })};\n${MOCK_SOURCE}` });
  await page.goto("/notification.html");
  await expect(page.locator(".notification-title")).toContainText("第 2/3 次");
});
