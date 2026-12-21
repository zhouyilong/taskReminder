import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, test } from "./fixtures";

// 工作台应用的独立窗口：内容随窗口大小撑满，窗口很矮时可以滚动。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

const openTool = async (page: Page, key: string) => {
  const label = `workbench-${key}`;
  const metadata = { currentWindow: { label }, currentWebview: { label, windowLabel: label } };
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(SEED)};\n${MOCK_SOURCE}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};`
  });
  await page.goto("/standalone.html");
};

for (const [key, selector] of [["inventory", ".inv-layout"], ["reading", ".rd-layout"], ["drive", ".drv-root"]]) {
  test(`独立窗口最大化后内容撑满高度：${key}`, async ({ page }) => {
    await page.setViewportSize({ width: 1920, height: 1009 });
    await openTool(page, key);
    const root = page.locator(selector);
    await expect(root).toBeVisible();
    // 容器下内边距 16px。
    const bottom = async () => {
      const box = (await root.boundingBox())!;
      return Math.round(box.y + box.height);
    };
    await expect.poll(bottom).toBe(1009 - 16);

    await page.setViewportSize({ width: 1100, height: 460 });
    const body = page.locator(".standalone-tool-body");
    await expect.poll(() => body.evaluate(el => el.scrollHeight > el.clientHeight)).toBe(true);
  });
}

test("物品管理：搜索框与右侧按钮在同一水平线", async ({ page }) => {
  await openTool(page, "inventory");
  const middle = async (selector: string) => {
    const box = (await page.locator(selector).first().boundingBox())!;
    return box.y + box.height / 2;
  };
  await expect(page.locator(".inv-search .input")).toBeVisible();
  expect(Math.abs((await middle(".inv-search .input")) - (await middle(".inv-topbar > .button")))).toBeLessThanOrEqual(1);
});
