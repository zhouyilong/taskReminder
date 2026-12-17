import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.4：更新日志、离线立即重连、聊天删除 / 清空 / 历史搜索、提醒弹窗中的聊天新消息卡片。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };

const boot = async (page: Page, seed: Record<string, unknown>, path = "/", setup?: () => void) => {
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` });
  if (setup) await page.addInitScript(setup);
  await page.goto(path);
};

const emit = (page: Page, event: string, payload: unknown) =>
  page.evaluate(
    ([name, data]) => (window as unknown as { __TAURI_MOCK__: { emit: (n: string, d: unknown) => void } }).__TAURI_MOCK__.emit(name as string, data),
    [event, payload] as const
  );

test("设置中查看更新日志，可切换版本", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "软件更新" }).click();
  await app.locator("#software-update-settings").getByRole("button", { name: "查看更新日志" }).click();
  const modal = app.locator(".modal", { hasText: "更新日志" });
  await expect(modal.locator(".changelog-title")).toHaveText("v3.2.21");
  await expect(modal.locator(".changelog-version.active")).toContainText("当前");
  await modal.locator(".changelog-version", { hasText: "v3.1.1" }).click();
  await expect(modal.locator(".changelog-title")).toHaveText("v3.1.1");
  await expect(modal.locator(".changelog-notes")).toContainText("聊天");
});

test("升级后标题栏提示本版本更新内容，看过后不再提示", async ({ page }) => {
  await boot(page, {}, "/", () => localStorage.setItem("changelogLastSeenVersion", "3.2.2"));
  const hint = page.locator(".app-version-news");
  await expect(hint).toHaveText("新");
  await hint.click();
  await expect(page.locator(".modal .changelog-title")).toHaveText("v3.2.21");
  await page.locator(".modal").getByRole("button", { name: "关闭" }).click();
  await expect(hint).toHaveCount(0);
  expect(await page.evaluate(() => localStorage.getItem("changelogLastSeenVersion"))).toBe("3.2.21");
});

test("离线时点击左上角徽标立即重连", async ({ page }) => {
  await boot(page, { cloud });
  const badge = page.locator(".mode-badge");
  await expect(badge).toContainText("管理员");
  await emit(page, "cloud-status", { ...cloud, state: "offline", pendingCount: 2, error: "连接超时", retryAt: Date.now() + 9_000 });
  await expect(badge).toContainText("已离线（2 条待同步）");
  await expect(badge).toHaveAttribute("title", /秒后自动重连\n点击立即重连/);
  await badge.click();
  const [call] = await invokeCalls(page, "cloud_reconnect");
  expect(call.args).toEqual({ force: true });
  await expect(badge).toContainText("管理员");
});

const openThread = async (page: Page) => {
  await boot(page, { cloud }, "/", () => localStorage.setItem("activeTab", "chat"));
  await expect(page.locator(".section-title")).toHaveText("聊天");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(3);
};

test("聊天删除消息只对自己，并可清空聊天记录", async ({ page }) => {
  await openThread(page);
  await page.locator(".chat-row", { hasText: "发布清单" }).locator(".chat-bubble").click({ button: "right" });
  await page.locator(".context-menu").getByRole("button", { name: "删除" }).click();
  const confirm = page.locator(".modal", { hasText: "删除消息" });
  await expect(confirm).toContainText("对方仍能看到");
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(2);
  const [hide] = await invokeCalls(page, "chat_hide_messages");
  expect(hide.args).toEqual({ conversationId: "c-alice", payload: { messageIds: [2], forEveryone: false } });

  await page.getByRole("button", { name: "更多操作" }).click();
  await page.locator(".context-menu").getByRole("button", { name: "清空聊天记录" }).click();
  await page.locator(".modal", { hasText: "清空聊天记录" }).getByRole("button", { name: "确认" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(0);
  await expect(page.locator(".chat-item", { hasText: "爱丽丝" })).toContainText("暂无消息");
});

test("搜索历史消息并定位到上下文", async ({ page }) => {
  // 80 条历史消息：最新一页只加载 50 条，第 5 条需要按上下文加载。
  const old = Array.from({ length: 80 }, (_, i) => ({
    id: 1000 + i, conversationId: "c-alice", senderId: "u-alice", senderName: "爱丽丝", msgType: "text",
    content: i === 4 ? "季度发布清单 v1" : `闲聊 ${i}`, replyToId: null, replyTo: null, clientMsgId: null,
    createdAt: new Date(Date.now() - (200 - i) * 60_000).toISOString(), recalledAt: null, recalledBy: null
  }));
  await boot(page, { cloud, chat: { messages: old } }, "/", () => localStorage.setItem("activeTab", "chat"));
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(50);

  await page.getByTitle("搜索本会话的历史消息").click();
  await page.getByLabel("搜索聊天记录").fill("发布 清单");
  const result = page.locator(".chat-search-item");
  await expect(result).toHaveCount(1);
  await expect(result.locator(".chat-search-mark").first()).toHaveText("发布");
  await result.click();

  await expect(page.locator(".chat-search-panel")).toHaveCount(0);
  await expect(page.locator(".chat-row.is-highlight")).toContainText("季度发布清单 v1");
  const around = (await invokeCalls(page, "chat_list_messages")).find(call => call.args.aroundId !== undefined);
  expect(around?.args).toMatchObject({ conversationId: "c-alice", aroundId: 1004 });
  await page.getByRole("button", { name: "回到最新消息" }).click();
  await expect(page.locator(".chat-bubble").last()).toHaveText("闲聊 79");
});

test("没有提醒时弹窗显示合并后的聊天新消息卡片", async ({ page }) => {
  const digest = {
    items: [
      { conversationId: "c-alice", name: "爱丽丝", kind: "direct", count: 3, preview: "在吗" },
      { conversationId: "g-1", name: "项目组", kind: "group", count: 1, preview: "小波：收到" }
    ],
    totalMessages: 5,
    totalConversations: 3,
    popup: true
  };
  await boot(page, { chat: { digest } }, "/notification.html");
  const card = page.locator(".notification-window.is-chat");
  await expect(card.locator(".notification-kind")).toHaveText("5 条新消息");
  await expect(card.locator(".chat-alert-item")).toHaveCount(2);
  await expect(card.locator(".chat-alert-more")).toHaveText("还有 1 个会话有新消息");
  await card.locator(".chat-alert-item", { hasText: "项目组" }).click();
  const [open] = await invokeCalls(page, "chat_alert_open");
  expect(open.args).toEqual({ conversationId: "g-1" });

  await card.locator(".notification-actions").getByRole("button", { name: "忽略" }).click();
  expect(await invokeCalls(page, "chat_alert_dismiss")).toHaveLength(1);
  await emit(page, "chat-digest", { ...digest, items: [], totalMessages: 0, totalConversations: 0, popup: false });
  await expect(card).toHaveCount(0);
});
