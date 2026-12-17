import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// 聊天删除消息时“同时从对方的聊天记录中删除”勾选项。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };

const openAlice = async (page: Page, extra = "") => {
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ cloud })};\n${MOCK_SOURCE}\nlocalStorage.setItem("activeTab", "chat");\n${extra}`
  });
  await page.goto("/");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(3);
};

const askDelete = async (page: Page, text: string) => {
  await page.locator(".chat-row", { hasText: text }).locator(".chat-bubble").click({ button: "right" });
  await page.locator(".context-menu").getByRole("button", { name: "删除" }).click();
  return page.locator(".modal", { hasText: "删除消息" });
};

const OPTION = "同时从对方的聊天记录中删除";

test("删除自己发的消息可以勾选同时从对方的记录中删除，默认不勾选", async ({ page }) => {
  await openAlice(page);
  let confirm = await askDelete(page, "早上好");
  await expect(confirm.getByLabel(OPTION)).not.toBeChecked();
  await expect(confirm).toContainText("对方仍能看到");
  await confirm.getByLabel(OPTION).check();
  await expect(confirm).toContainText("不留撤回提示");
  // 鼠标还停在勾选框上时也要看得出已勾选（实色底，而不是悬停的浅色底）。
  const primary = await page.evaluate(() => {
    const probe = document.body.appendChild(document.createElement("i"));
    probe.style.color = "var(--primary)";
    const color = getComputedStyle(probe).color;
    probe.remove();
    return color;
  });
  await expect(confirm.getByLabel(OPTION)).toHaveCSS("background-color", primary);
  // 取消后再打开，恢复成不勾选。
  await confirm.getByRole("button", { name: "取消" }).click();
  confirm = await askDelete(page, "早上好");
  await expect(confirm.getByLabel(OPTION)).not.toBeChecked();
  await confirm.getByLabel(OPTION).check();
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(2);
  const calls = await invokeCalls(page, "chat_hide_messages");
  expect(calls.map(call => call.args)).toEqual([{ conversationId: "c-alice", payload: { messageIds: [1], forEveryone: true } }]);
});

test("不勾选时只从自己的记录中删除；对方发的消息没有该选项", async ({ page }) => {
  await openAlice(page);
  let confirm = await askDelete(page, "发布清单");
  await expect(confirm.getByRole("checkbox")).toHaveCount(0);
  await confirm.getByRole("button", { name: "取消" }).click();
  confirm = await askDelete(page, "早上好");
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(page.locator(".chat-bubble")).toHaveCount(2);
  const [call] = await invokeCalls(page, "chat_hide_messages");
  expect(call.args.payload).toEqual({ messageIds: [1], forEveryone: false });
});

test("服务端不支持时不显示该选项", async ({ page }) => {
  await openAlice(page, `window.__TAURI_MOCK__.chat.features = ["chat.hide", "chat.search"];`);
  const confirm = await askDelete(page, "早上好");
  await expect(confirm.getByRole("checkbox")).toHaveCount(0);
});

test("对方删除消息后，本机的消息随之消失", async ({ page }) => {
  await openAlice(page);
  await page.evaluate(() => {
    const mock = (window as any).__TAURI_MOCK__;
    mock.chat.hidden.push(3);
    mock.emit("chat-event", { type: "messages_hidden", conversationId: "c-alice", messageIds: [3], forEveryone: true });
  });
  await expect(page.locator(".chat-bubble")).toHaveCount(2);
  await expect(page.locator(".chat-item", { hasText: "爱丽丝" })).toContainText("发布清单");
});
