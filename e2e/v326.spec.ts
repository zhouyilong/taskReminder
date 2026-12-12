import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.6：侧边栏分组、设置分页、唤醒主窗口快捷键、聊天表情 / 图片与文件 / 正在输入 / Esc 隐藏主窗口。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };

const openChat = async (page: Page) => {
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ cloud })};\n${MOCK_SOURCE}` });
  await page.addInitScript(() => localStorage.setItem("activeTab", "chat"));
  await page.goto("/");
  await expect(page.locator(".section-title")).toHaveText("聊天");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(3);
};

const emit = (page: Page, event: string, payload: unknown) =>
  page.evaluate(
    ([name, data]) => (window as unknown as { __TAURI_MOCK__: { emit: (n: string, d: unknown) => void } }).__TAURI_MOCK__.emit(name as string, data),
    [event, payload] as const
  );

const setPickFiles = (page: Page, files: Array<{ path: string; name: string; size: number }>) =>
  page.evaluate(list => {
    (window as unknown as { __TAURI_MOCK__: { chat: { pickFiles: unknown } } }).__TAURI_MOCK__.chat.pickFiles = list;
  }, files);

test("侧边栏按组折叠，折叠状态保存在本机，当前页所在组不能折叠", async ({ app }) => {
  const sidebar = app.locator(".sidebar");
  await expect(sidebar.locator(".sidebar-group-title")).toHaveText(["计划", "任务", "工具"]);
  // 当前在“待办事项”，所在的“任务”组锁定展开。
  await expect(sidebar.getByRole("button", { name: "任务" })).toBeDisabled();

  await sidebar.getByRole("button", { name: "工具" }).click();
  await expect(sidebar.getByRole("button", { name: "工具" })).toHaveAttribute("aria-expanded", "false");
  await expect(sidebar.locator(".tab-button", { hasText: "统计" })).toBeHidden();
  // 底部固定项不受影响。
  await expect(sidebar.locator(".tab-button", { hasText: "回收站" })).toBeVisible();

  await app.reload();
  await expect(app.locator(".sidebar .tab-button", { hasText: "统计" })).toBeHidden();
  await app.locator(".sidebar").getByRole("button", { name: "工具" }).click();
  await expect(app.locator(".sidebar .tab-button", { hasText: "统计" })).toBeVisible();

  // 收起侧边栏时组标题变成分隔线，所有入口都显示。
  await app.locator(".sidebar").getByRole("button", { name: "计划" }).click();
  await app.locator(".sidebar-toggle").click();
  await expect(app.locator(".sidebar.collapsed .tab-button[title='今天']")).toBeVisible();
});

test("设置按分页切换并记住上次的分页；可修改唤醒主窗口快捷键", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "应用设置" }) });
  await expect(modal.getByRole("tab", { name: "云端同步" })).toHaveAttribute("aria-selected", "true");
  await expect(modal.getByText("运行模式")).toBeVisible();
  await expect(modal.locator(".form-row", { hasText: "已完成待办保留" })).toBeHidden();

  await modal.getByRole("tab", { name: "快捷键" }).click();
  const row = modal.locator(".form-row", { hasText: "显示/隐藏主窗口" });
  await expect(row.locator("input")).toHaveValue(/Alt \+ T/);
  await row.getByRole("button", { name: "清除" }).click();
  await expect(row.locator("input")).toHaveValue("未设置");
  await modal.getByRole("button", { name: "确认" }).click();
  const calls = await invokeCalls(app, "save_settings");
  expect((calls.at(-1)!.args.settings as { mainWindowShortcut: string }).mainWindowShortcut).toBe("");
  await expect.poll(async () => (await invokeCalls(app, "apply_quick_add_shortcut")).length).toBeGreaterThan(0);

  await app.getByRole("button", { name: "设置", exact: true }).click();
  await expect(modal.getByRole("tab", { name: "快捷键" })).toHaveAttribute("aria-selected", "true");
  await expect(modal.getByText("主窗口快捷键")).toBeVisible();
});

test("聊天：插入表情、上报正在输入并显示对方正在输入", async ({ page }) => {
  await openChat(page);
  const input = page.getByLabel("消息内容");
  await input.fill("你好");
  await input.press("End");
  await page.getByRole("button", { name: "表情" }).click();
  await page.locator(".chat-emoji-picker").getByRole("tab", { name: "手势" }).click();
  await page.locator(".chat-emoji-picker .chat-emoji", { hasText: "👍" }).click();
  await expect(input).toHaveValue("你好👍");
  // 最近使用里能看到刚用过的表情。
  await page.locator(".chat-emoji-picker").getByRole("tab", { name: "最近" }).click();
  await expect(page.locator(".chat-emoji-picker .chat-emoji")).toHaveText(["👍"]);
  await input.click();
  await expect(page.locator(".chat-emoji-picker")).toBeHidden();

  await input.pressSequentially("呀");
  await expect.poll(async () => (await invokeCalls(page, "chat_send_typing")).length).toBeGreaterThan(0);
  expect((await invokeCalls(page, "chat_send_typing"))[0].args).toEqual({ conversationId: "c-alice" });

  await emit(page, "chat-event", { type: "typing", conversationId: "c-alice", userId: "u-alice", userName: "爱丽丝" });
  await expect(page.locator(".chat-typing")).toHaveText("对方正在输入…");
  // 对方发出消息后提示消失。
  await emit(page, "chat-event", {
    type: "message_created",
    conversationId: "c-alice",
    conversationKind: "direct",
    conversationName: "爱丽丝",
    muted: false,
    message: {
      id: 50, conversationId: "c-alice", senderId: "u-alice", senderName: "爱丽丝", msgType: "text", content: "好的",
      replyToId: null, replyTo: null, clientMsgId: null, createdAt: new Date().toISOString(), recalledAt: null, recalledBy: null
    }
  });
  await expect(page.locator(".chat-typing")).toHaveCount(0);
});

test("聊天：发送文件与图片，图片可放大，Esc 先关预览再隐藏主窗口", async ({ page }) => {
  await openChat(page);
  await setPickFiles(page, [{ path: "C:/docs/报告.pdf", name: "报告.pdf", size: 2048 }]);
  await page.getByRole("button", { name: "添加文件" }).click();
  await expect(page.locator(".chat-staged")).toContainText("报告.pdf");
  expect(await invokeCalls(page, "chat_upload_path")).toHaveLength(0);
  await page.getByRole("button", { name: "发送", exact: true }).click();
  const fileBubble = page.locator(".chat-bubble", { hasText: "报告.pdf" });
  await expect(fileBubble).toContainText("2.0 KB");
  const sends = await invokeCalls(page, "chat_send_message");
  expect(sends.at(-1)!.args.payload).toMatchObject({ content: "报告.pdf", msgType: "file", fileId: "f-1" });
  await expect(page.locator(".chat-item", { hasText: "爱丽丝" })).toContainText("[文件] 报告.pdf");

  await fileBubble.getByRole("button", { name: "保存" }).click();
  await expect(fileBubble.getByRole("button", { name: "打开文件夹" })).toBeVisible();
  await fileBubble.getByRole("button", { name: "打开文件夹" }).click();
  expect((await invokeCalls(page, "chat_reveal_file"))[0].args).toEqual({ path: "C:/Users/me/Downloads/报告.pdf" });

  // 超过上限的不发送并提示。
  await setPickFiles(page, [{ path: "C:/big.png", name: "big.png", size: 11 * 1024 * 1024 }]);
  const messages: string[] = [];
  page.once("dialog", dialog => {
    messages.push(dialog.message());
    void dialog.dismiss();
  });
  await page.getByRole("button", { name: "添加图片" }).click();
  await expect.poll(() => messages[0] ?? "").toContain("图片不能超过 10.0 MB");

  await setPickFiles(page, [{ path: "C:/pics/截图.png", name: "截图.png", size: 4096 }]);
  await page.getByRole("button", { name: "添加图片" }).click();
  await expect(page.locator(".chat-staged-preview")).toBeVisible();
  await page.getByRole("button", { name: "发送", exact: true }).click();
  const image = page.locator(".chat-image-img").last();
  await expect(image).toBeVisible();
  expect((await invokeCalls(page, "chat_send_message")).at(-1)!.args.payload).toMatchObject({ msgType: "image" });
  await image.click();
  await expect(page.locator(".chat-image-preview")).toBeVisible();

  await page.keyboard.press("Escape");
  await expect(page.locator(".chat-image-preview")).toHaveCount(0);
  expect(await invokeCalls(page, "plugin:window|hide")).toHaveLength(0);
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await invokeCalls(page, "plugin:window|hide")).length).toBe(1);
});
