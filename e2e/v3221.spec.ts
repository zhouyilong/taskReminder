import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.21：文件传输助手、从提醒打开聊天的位置、独立窗口锚定。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;

const openChat = async (page: Page) => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");` });
  await page.goto("/");
};
const openWindow = async (page: Page, label: string) => {
  const metadata = { currentWindow: { label }, currentWebview: { label, windowLabel: label } };
  await page.addInitScript({ content: `${seeded({ cloud })}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};` });
  await page.goto("/standalone.html");
};
const menuItem = (page: Page, name: string) => page.locator(".context-menu").getByText(name, { exact: true });

test("文件传输助手有专用图标，发送后只有删除没有撤回", async ({ page }) => {
  await openChat(page);
  const item = page.locator(".chat-item", { hasText: "文件传输助手" });
  await expect(item.locator(".chat-avatar.is-transfer svg")).toBeVisible();
  await expect(item.locator(".chat-dot")).toHaveCount(0);
  await item.click();
  const header = page.locator(".chat-thread-header");
  await expect(header).toContainText("在自己的设备之间传文字和文件");
  await expect(header.getByRole("button", { name: "免打扰" })).toHaveCount(0);
  await expect(header.getByRole("button", { name: "语音通话" })).toHaveCount(0);

  await page.locator(".chat-input").fill("会议室密码 8848");
  await page.locator(".chat-input").press("Enter");
  const bubble = page.locator(".chat-bubble", { hasText: "会议室密码 8848" });
  await expect(bubble).toBeVisible();
  // 列表预览不写“我：”。
  await expect(item.locator(".chat-item-preview")).toHaveText("会议室密码 8848");
  expect(await invokeCalls(page, "chat_send_typing")).toHaveLength(0);

  await bubble.click({ button: "right" });
  await expect(menuItem(page, "转为待办")).toBeVisible();
  await expect(menuItem(page, "撤回")).toHaveCount(0);
  await menuItem(page, "删除").click();
  const dialog = page.locator(".modal", { hasText: "删除消息" });
  await expect(dialog).toContainText("无法恢复");
  await expect(dialog.getByRole("checkbox")).toHaveCount(0);
});

test("文件传输助手有自己的微盘，聊天文件按本会话列出", async ({ page }) => {
  await openChat(page);
  await page.locator(".chat-item", { hasText: "文件传输助手" }).click();
  await page.locator(".chat-thread-header").getByRole("button", { name: "微盘" }).click();
  const panel = page.locator(".chat-drive-panel");
  await expect(panel).toContainText("只有你自己能看到");
  await panel.getByRole("tab", { name: "聊天文件" }).click();
  await expect
    .poll(async () => (await invokeCalls(page, "drive_api")).map(call => String(call.args.path)))
    .toEqual(expect.arrayContaining(["drive/spaces/c-transfer/snapshot", "drive/spaces/c-transfer/chat-files"]));
});

test("可以把消息转发到文件传输助手", async ({ page }) => {
  await openChat(page);
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await page.locator(".chat-bubble").first().click({ button: "right" });
  await menuItem(page, "转发").click();
  const target = page.locator(".chat-forward-list .chat-item", { hasText: "文件传输助手" });
  await expect(target.locator(".is-transfer")).toBeVisible();
  await target.click();
  await page.getByRole("button", { name: "转发给 文件传输助手" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("文件传输助手");
});

test("聊天设置：从提醒打开聊天默认用独立窗口，可改为主窗口", async ({ page }) => {
  await openChat(page);
  await page.getByRole("button", { name: "聊天设置" }).click();
  const option = page.getByRole("checkbox", { name: /从提醒打开聊天时使用主窗口/ });
  await expect(option).not.toBeChecked();
  await option.click();
  await expect(option).toBeChecked();
  expect((await invokeCalls(page, "chat_set_preferences")).at(-1)?.args.preferences).toMatchObject({ openInMain: true });
  // 主窗口的聊天页没有锚定按钮。
  await expect(page.locator(".window-pin")).toHaveCount(0);
});

for (const label of ["chat", "workbench-timestamp", "workbench-drive"]) {
  test(`独立窗口 ${label} 可以锚定与取消`, async ({ page }) => {
    await openWindow(page, label);
    const pin = page.locator(".window-pin");
    // 聊天窗口只显示图标（v3.2.22），名称在 aria-label。
    const name = label === "chat" ? (value: string) => expect(pin).toHaveAttribute("aria-label", value) : (value: string) => expect(pin).toHaveText(value);
    await name("锚定");
    await pin.click();
    await name("已锚定");
    await expect(pin).toHaveAttribute("aria-pressed", "true");
    await pin.click();
    await name("锚定");
    expect((await invokeCalls(page, "set_standalone_pinned")).map(call => call.args)).toEqual([{ pinned: true }, { pinned: false }]);
  });
}
