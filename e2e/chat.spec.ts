import { expect, invokeCalls, test as base } from "./fixtures";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";

// 在线聊天（v3.1.1）：主窗口在云端模式下的关键流程。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };

const openChat = async (page: Page, seed: Record<string, unknown> = {}) => {
  const content = JSON.stringify({ cloud, ...seed });
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${content};\n${MOCK_SOURCE}` });
  await page.addInitScript(() => localStorage.setItem("activeTab", "chat"));
  await page.goto("/");
  await expect(page.locator(".section-title")).toHaveText("聊天");
  await expect(page.locator(".chat-layout")).toBeVisible();
};

const emit = (page: Page, event: string, payload: unknown) =>
  page.evaluate(
    ([name, data]) => (window as unknown as { __TAURI_MOCK__: { emit: (n: string, d: unknown) => void } }).__TAURI_MOCK__.emit(name as string, data),
    [event, payload] as const
  );

const session = (page: Page, name: string) => page.locator(".chat-item", { has: page.locator(".chat-item-name", { hasText: name }) });

const test = base.extend<{ chat: Page }>({
  chat: async ({ page }, use) => {
    await openChat(page);
    await use(page);
  }
});

test("未读角标随打开会话清除并上报已读", async ({ chat }) => {
  const tab = chat.locator(".sidebar .tab-button", { hasText: "聊天" });
  await expect(tab.locator(".tab-badge")).toHaveText("2");
  await session(chat, "爱丽丝").click();
  await expect(chat.locator(".chat-bubble")).toHaveCount(3);
  await expect(tab.locator(".tab-badge")).toHaveCount(0);
  const calls = await invokeCalls(chat, "chat_mark_read");
  expect(calls.at(-1)!.args).toEqual({ conversationId: "c-alice", payload: { lastReadMsgId: 3 } });
});

test("输入框工具图标在左下角，表情面板不盖住输入区", async ({ chat }) => {
  await session(chat, "爱丽丝").click();
  const box = async (selector: string) => (await chat.locator(selector).boundingBox())!;
  const input = await box(".chat-input");
  const tools = await box(".chat-toolbar");
  const send = await box(".chat-send");
  expect(tools.y).toBeGreaterThanOrEqual(input.y + input.height);
  expect(Math.abs(tools.y - send.y)).toBeLessThan(2);
  expect(tools.x).toBeLessThan(send.x);
  await chat.getByRole("button", { name: "表情", exact: true }).click();
  const picker = await box(".chat-emoji-picker");
  expect(picker.y).toBeGreaterThanOrEqual(0);
  expect(picker.y + picker.height).toBeLessThanOrEqual(input.y);
});

test("正文按纯文本渲染，链接交给系统浏览器", async ({ chat }) => {
  await session(chat, "爱丽丝").click();
  const bubble = chat.locator(".chat-bubble").last();
  await expect(bubble).toContainText("<img src=x onerror=alert(1)>");
  await expect(bubble.locator("img")).toHaveCount(0);
  await expect(bubble.locator(".chat-code")).toHaveText("pnpm build");
  await bubble.locator(".chat-link").click();
  const [call] = await invokeCalls(chat, "chat_open_link");
  expect(call.args).toEqual({ url: "https://example.com/guide" });
  await expect(chat.locator(".section-title")).toHaveText("聊天");
});

test("引用回复发送，失败后可用同一幂等键重试", async ({ page }) => {
  await openChat(page, { chat: { failSends: 1 } });
  await session(page, "爱丽丝").click();
  const target = page.locator(".chat-row", { hasText: "发布清单" });
  await target.locator(".chat-bubble").hover();
  await target.getByRole("button", { name: "回复" }).click();
  const input = page.getByLabel("消息内容");
  await input.fill("收到");
  await input.press("Shift+Enter");
  await input.pressSequentially("今晚发");
  await input.press("Enter");

  await expect(page.locator(".chat-send-state.is-failed")).toContainText("网络请求失败");
  await page.getByRole("button", { name: "重试" }).click();
  await expect(page.locator(".chat-send-state")).toHaveCount(0);
  await expect(page.locator(".chat-row.is-own").last().locator(".chat-quote")).toContainText("发布清单");

  const calls = await invokeCalls(page, "chat_send_message");
  expect(calls).toHaveLength(2);
  const [first, second] = calls.map(call => call.args.payload as Record<string, unknown>);
  expect(first).toMatchObject({ content: "收到\n今晚发", replyToId: 2 });
  expect(second.clientMsgId).toBe(first.clientMsgId);
});

test("消息转为待办", async ({ chat }) => {
  await session(chat, "爱丽丝").click();
  const target = chat.locator(".chat-row", { hasText: "发布清单" });
  await target.locator(".chat-bubble").click({ button: "right" });
  await chat.locator(".context-menu").getByRole("button", { name: "转为待办" }).click();
  const modal = chat.locator(".modal", { hasText: "新建待办" });
  await expect(modal.getByPlaceholder("任务标题")).toHaveValue("周五前把发布清单发我");
  await expect(modal.locator(".ProseMirror")).toContainText("来自聊天 · 爱丽丝");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toHaveCount(0);
  const [call] = await invokeCalls(chat, "create_task");
  expect(call.args.payload).toMatchObject({ description: "周五前把发布清单发我", reminderTime: null });
});

test("实时新消息、撤回与离线降级", async ({ chat }) => {
  await session(chat, "爱丽丝").click();
  await expect(chat.locator(".chat-bubble")).toHaveCount(3);
  const message = {
    id: 50, conversationId: "c-alice", senderId: "u-alice", senderName: "爱丽丝", msgType: "text",
    content: "在吗", createdAt: new Date().toISOString()
  };
  await emit(chat, "chat-event", {
    type: "message_created", conversationId: "c-alice", conversationKind: "direct",
    conversationName: "爱丽丝", muted: false, message
  });
  await expect(chat.locator(".chat-bubble").last()).toHaveText("在吗");
  await emit(chat, "chat-event", {
    type: "message_recalled", conversationId: "c-alice", messageId: 50, recalledBy: "u-alice", recalledAt: new Date().toISOString()
  });
  await expect(chat.locator(".chat-notice")).toHaveText("爱丽丝 撤回了一条消息");

  await emit(chat, "cloud-status", { ...cloud, state: "offline", pendingCount: 0, serverUrl: "https://tasks.example.test" });
  // v3.2.5 起离线时仍可发送，失败的消息在连接恢复后自动重发。
  await expect(chat.locator(".chat-banner")).toContainText("消息仍可发送");
});

test("建群后可打开群设置", async ({ chat }) => {
  // v3.2.22：“新建群聊”在“+”菜单里。
  await chat.getByRole("button", { name: "发起聊天" }).click();
  await chat.locator(".context-menu").getByText("新建群聊", { exact: true }).click();
  const modal = chat.locator(".modal", { hasText: "新建群聊" });
  await modal.getByLabel("群名称").fill("项目组");
  await modal.locator(".chat-picker-item", { hasText: "爱丽丝" }).locator("input").check();
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(chat.locator(".chat-thread-name")).toHaveText("项目组");
  await chat.getByRole("button", { name: "群设置" }).click();
  await expect(chat.locator(".chat-member")).toHaveCount(2);
  const [call] = await invokeCalls(chat, "chat_create_group");
  expect(call.args.payload).toEqual({ name: "项目组", memberIds: ["u-alice"] });
});

test("切回本地模式时离开聊天页并隐藏入口", async ({ chat }) => {
  await emit(chat, "cloud-status", { ...cloud, mode: "local", state: "local" });
  await expect(chat.locator(".section-title")).toHaveText("今天");
  await expect(chat.locator(".sidebar").getByText("聊天", { exact: true })).toHaveCount(0);
});

test("服务端未开启聊天时给出提示", async ({ page }) => {
  const content = JSON.stringify({ cloud, chat: { enabled: false } });
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${content};\n${MOCK_SOURCE}` });
  await page.addInitScript(() => localStorage.setItem("activeTab", "chat"));
  await page.goto("/");
  await expect(page.locator(".chat-placeholder")).toContainText("聊天不可用");
  expect(await invokeCalls(page, "chat_list_conversations")).toHaveLength(0);
});
