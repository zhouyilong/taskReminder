import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.12：紧凑提醒弹窗、物品收纳打开方式、主窗口心跳。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" };
const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud
};

const emit = (page: Page, event: string, payload: unknown) =>
  page.evaluate(
    ([name, data]) => (window as unknown as { __TAURI_MOCK__: { emit: (n: string, d: unknown) => void } }).__TAURI_MOCK__.emit(name as string, data),
    [event, payload]
  );

const reminder = {
  recordId: "rec-1",
  reminderId: "t-1",
  reminderType: "TASK",
  description: "提交季度报告给财务部门，并抄送项目组全体成员，附上本季度的预算执行情况说明",
  snoozeMinutes: 10,
  scheduledTime: null,
  sound: false,
  generatedTodo: null
};

/** 弹窗窗口实际大小（与 scheduler.rs 的 NOTIFICATION_WIDTH / NOTIFICATION_HEIGHT 一致）。 */
const POPUP = { width: 340, height: 154 };

const openPopup = async (page: Page, queue: unknown[]) => {
  await page.setViewportSize(POPUP);
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ notificationQueue: queue })};\n${MOCK_SOURCE}` });
  await page.goto("/notification.html");
  await expect(page.locator(".notification-window")).toBeVisible();
};

/** 卡片内容都在窗口内、没有被裁掉。 */
const expectFits = async (page: Page, selector: string) => {
  const box = await page.locator(selector).last().boundingBox();
  expect(box).not.toBeNull();
  expect(box!.y + box!.height).toBeLessThanOrEqual(POPUP.height);
  expect(box!.x + box!.width).toBeLessThanOrEqual(POPUP.width);
};

test("紧凑提醒弹窗：一行标题、两行正文，操作与稍后提醒都在窗口内", async ({ page }) => {
  await openPopup(page, [reminder, { ...reminder, recordId: "rec-2", description: "第二条" }]);
  const card = page.locator(".notification-window");
  await expect(card.locator(".notification-title")).toContainText("任务提醒");
  await expect(card.locator(".notification-queue-count")).toHaveText("1 / 2");
  await expect(card.getByRole("button", { name: "全部知道了" })).toBeVisible();
  await expect(card.locator(".notification-meta")).toContainText("已停留");
  await expectFits(page, ".notification-actions .button");
  await card.getByRole("button", { name: "稍后提醒" }).click();
  await expect(card.locator(".notification-custom-snooze input")).toBeFocused();
  await expectFits(page, ".notification-actions.is-snooze .button");
  await expectFits(page, ".notification-custom-hint");
  await card.getByRole("button", { name: "返回" }).click();
  await card.getByRole("button", { name: "完成" }).click();
  expect(await invokeCalls(page, "complete_notification")).toHaveLength(1);
});

test("错过的提醒用红色强调并标出原定时间；聊天卡片三个会话也放得下", async ({ page }) => {
  await openPopup(page, [{ ...reminder, scheduledTime: "2020-01-01T09:00:00" }]);
  await expect(page.locator(".notification-window")).toHaveClass(/is-missed/);
  await expect(page.locator(".notification-missed")).toContainText("原定");
  await page.getByRole("button", { name: "知道了" }).click();
  await expect(page.locator(".notification-window")).toHaveCount(0);
  await emit(page, "chat-digest", {
    items: [
      { conversationId: "a", kind: "direct", name: "爱丽丝", preview: "明天的会议改到下午三点", count: 2 },
      { conversationId: "b", kind: "group", name: "项目组", preview: "鲍勃：发布清单已更新", count: 1 },
      { conversationId: "c", kind: "channel", name: "公共大厅", preview: "早上好", count: 1 }
    ],
    totalMessages: 4,
    totalConversations: 4,
    popup: true
  });
  const chat = page.locator(".notification-window.is-chat");
  await expect(chat.locator(".chat-alert-item")).toHaveCount(3);
  await expect(chat.locator(".chat-alert-more")).toHaveText("还有 1 个会话有新消息");
  await expectFits(page, ".notification-window.is-chat .chat-alert-item");
  await expectFits(page, ".notification-window.is-chat .notification-actions .button");
});

const openWorkbench = async (page: Page, modes?: Record<string, string>) => {
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(CLOUD_SEED)};\n${MOCK_SOURCE}` });
  await page.addInitScript(saved => {
    localStorage.setItem("activeTab", "workbench");
    if (saved) localStorage.setItem("workbench.openModes", JSON.stringify(saved));
  }, modes ?? null);
  await page.goto("/");
  return page.locator(".workbench");
};

test("物品收纳默认在独立窗口打开，可从卡片在主窗口内打开", async ({ page }) => {
  const view = await openWorkbench(page);
  await view.locator(".wb-fav-tile", { hasText: "物品收纳" }).click();
  expect((await invokeCalls(page, "open_standalone")).map(call => call.args)).toEqual([
    { appKey: "inventory", conversationId: null }
  ]);
  await expect(view.locator(".wb-appbar")).toHaveCount(0);
  // 其他应用仍在工作台内打开。
  await view.locator(".wb-card", { hasText: "JSON 格式化" }).locator(".wb-card-main").click();
  await expect(view.locator(".wb-tab.is-active")).toContainText("JSON 格式化");
  await view.locator(".wb-home-btn").click();
  await view.getByLabel("在主窗口内打开 物品收纳").click();
  await expect(view.locator(".wb-tab.is-active")).toContainText("物品收纳");
  expect(await invokeCalls(page, "open_standalone")).toHaveLength(1);
});

test("设置里改为主窗口内打开后立即生效并记在本机", async ({ page }) => {
  const view = await openWorkbench(page);
  await page.getByRole("button", { name: "设置", exact: true }).click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "应用设置" }) });
  await modal.getByRole("tab", { name: "通用" }).click();
  const select = modal.getByLabel("物品收纳打开方式");
  await expect(select).toHaveValue("window");
  await select.selectOption("tab");
  expect(await page.evaluate(() => localStorage.getItem("workbench.openModes"))).toBe(JSON.stringify({ inventory: "tab" }));
  await page.keyboard.press("Escape");
  await expect(modal).toHaveCount(0);
  await view.locator(".wb-fav-tile", { hasText: "物品收纳" }).click();
  await expect(view.locator(".wb-tab.is-active")).toContainText("物品收纳");
  expect(await invokeCalls(page, "open_standalone")).toHaveLength(0);
});

test("主窗口回应后端心跳", async ({ app }) => {
  await expect.poll(() => app.evaluate(() => (window as unknown as { __TAURI_MOCK__: { calls: { cmd: string }[] } }).__TAURI_MOCK__.calls.some(c => c.cmd === "plugin:event|listen"))).toBe(true);
  await emit(app, "main-window-ping", 7);
  await expect.poll(async () => (await invokeCalls(app, "main_window_pong")).map(call => call.args)).toEqual([{ seq: 7 }]);
});
