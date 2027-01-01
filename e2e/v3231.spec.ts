import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

/** 按指定平台打开主窗口（页面按 navigator 判断 Mac 与 Windows）。 */
const openOn = async (page: Page, platform: "MacIntel" | "Win32", tab = "tasks", fullscreen = false) => {
  await page.addInitScript({
    content: `window.__TAURI_MOCK_PLATFORM__ = ${JSON.stringify(platform)};
window.__TAURI_MOCK_FULLSCREEN__ = ${fullscreen};
localStorage.setItem("activeTab", ${JSON.stringify(tab)});
window.__TAURI_MOCK_SEED__ = ${JSON.stringify(CLOUD_SEED)};
${MOCK_SOURCE}`
  });
  await page.goto("/");
  await expect(page.locator(".titlebar")).toBeVisible();
};

test("Mac 标题栏给红黄绿按钮留位，整条可拖动，双击交给拖动区域处理", async ({ page }) => {
  await openOn(page, "MacIntel");
  const bar = page.locator(".titlebar");
  await expect(bar).toHaveAttribute("data-tauri-drag-region", "deep");
  await expect(bar.locator(".titlebar-controls")).toHaveCount(0);
  await expect(bar).toHaveCSS("padding-left", "88px");
  await bar.locator(".app-title").dblclick();
  expect(await invokeCalls(page, "plugin:window|maximize")).toHaveLength(0);
});

test("Mac 全屏时标题栏不留空", async ({ page }) => {
  await openOn(page, "MacIntel", "tasks", true);
  await expect(page.locator(".titlebar")).toHaveCSS("padding-left", "14px");
});

test("Windows 标题栏的按钮、拖动区域与双击最大化不变", async ({ page }) => {
  await openOn(page, "Win32");
  const bar = page.locator(".titlebar");
  await expect(bar).not.toHaveAttribute("data-tauri-drag-region", /.*/);
  await expect(bar.locator(".titlebar-left")).toHaveAttribute("data-tauri-drag-region", "");
  await expect(bar.locator(".titlebar-controls button")).toHaveCount(3);
  await expect(bar).toHaveCSS("padding-left", "14px");
  await bar.locator(".app-title").dblclick();
  await expect.poll(async () => (await invokeCalls(page, "plugin:window|maximize")).length).toBe(1);
});

for (const [platform, command, hint] of [
  ["MacIntel", "hide_window", "⌘+B"],
  ["Win32", "plugin:window|hide", "Ctrl+B"]
] as const) {
  test(`聊天页按 Esc 隐藏窗口，提示用本机的修饰键（${platform}）`, async ({ page }) => {
    await openOn(page, platform, "chat");
    await expect(page.locator(".chat-aside-toggle").first()).toHaveAttribute("title", new RegExp(hint.replace("+", "\\+")));
    await page.keyboard.press("Escape");
    await expect.poll(async () => (await invokeCalls(page, command)).length).toBeGreaterThan(0);
  });
}
