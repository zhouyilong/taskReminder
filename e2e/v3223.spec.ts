import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.23：微盘分享（新建、我的分享、打开分享链接、聊天里的分享链接）。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;

const openDrive = async (page: Page, seed: Record<string, unknown> = {}) => {
  const metadata = { currentWindow: { label: "workbench-drive" }, currentWebview: { label: "workbench-drive", windowLabel: "workbench-drive" } };
  await page.addInitScript({ content: `${seeded({ cloud, ...seed })}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};` });
  await page.goto("/standalone.html");
  await expect(page.locator(".drv-row").first()).toBeVisible();
};
const menuItem = (page: Page, name: string) => page.locator(".context-menu").getByText(name, { exact: true });
const row = (page: Page, name: string) => page.locator(".drv-row", { hasText: name });
const apiCalls = async (page: Page, suffix: string) =>
  (await invokeCalls(page, "drive_api")).filter(call => String(call.args.path).endsWith(suffix)).map(call => call.args);

test("分享文件夹：设置有效期与提取码，复制带提取码的链接", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await openDrive(page);
  await row(page, "设计稿").getByLabel("更多操作").click();
  await menuItem(page, "分享…").click();
  const dialog = page.locator(".modal");
  await expect(dialog.locator(".drv-share-what")).toContainText("设计稿");
  await dialog.getByRole("radio", { name: "30 天" }).click();
  const password = await dialog.getByLabel("提取码", { exact: true }).inputValue();
  expect(password).toMatch(/^[a-z2-9]{4}$/);
  await dialog.getByRole("button", { name: "创建链接" }).click();

  const [created] = await apiCalls(page, "/shares");
  expect(created.path).toBe("drive/spaces/personal/shares");
  expect(created.body).toEqual({ ids: [expect.any(String)], expiresInDays: 30, password });
  await expect(dialog.getByLabel("分享链接")).toHaveValue("http://127.0.0.1:8080/s/Ab12Cd34E0");
  await expect(dialog.locator(".drv-share-pass")).toContainText(password);
  await dialog.getByText("链接里带上提取码").click();
  await expect(dialog.getByLabel("分享链接")).toHaveValue(`http://127.0.0.1:8080/s/Ab12Cd34E0?pwd=${password}`);
  await dialog.getByRole("button", { name: "复制链接", exact: true }).click();
  await expect(page.locator(".drv-toast")).toHaveText("已复制分享链接");
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toContain(`/s/Ab12Cd34E0?pwd=${password}`);
});

test("多选分享不设提取码，在“我的分享”里修改与取消", async ({ page }) => {
  await openDrive(page);
  await page.getByLabel("选择 报价单.xlsx").check();
  await page.getByLabel("选择 合影.png").check();
  await page.locator(".drv-selection").getByRole("button", { name: "分享" }).click();
  const dialog = page.locator(".modal");
  await expect(dialog.locator(".drv-share-what")).toContainText("等 2 项");
  await dialog.getByRole("radio", { name: "不设置" }).click();
  await expect(dialog.getByLabel("提取码", { exact: true })).toHaveCount(0);
  await dialog.getByRole("button", { name: "创建链接" }).click();
  await expect(dialog.locator(".drv-share-pass")).toHaveCount(0);
  const [created] = await apiCalls(page, "/shares");
  expect((created.body as any).password).toBeNull();
  expect((created.body as any).expiresInDays).toBe(7);
  await dialog.getByRole("button", { name: "完成" }).click();

  await page.getByRole("button", { name: "我的分享" }).click();
  await expect(page.locator(".drv-title")).toHaveText("我的分享");
  const share = page.locator(".drv-share-row");
  await expect(share).toHaveCount(1);
  await expect(share).toContainText("浏览 3 · 下载 1 · 保存 0");
  await expect(share.locator(".status-pill")).toContainText("天后过期");

  await share.getByLabel(/更多操作/).click();
  await menuItem(page, "修改提取码或有效期…").click();
  await dialog.getByRole("radio", { name: "永久" }).click();
  await dialog.getByRole("radio", { name: "自定义" }).click();
  await dialog.getByLabel("提取码", { exact: true }).fill("Ab-1");
  await dialog.getByRole("button", { name: "保存" }).click();
  await expect(dialog.locator(".drv-error")).toContainText("4–8 位字母或数字");
  await dialog.getByLabel("提取码", { exact: true }).fill("AB12");
  await dialog.getByRole("button", { name: "保存" }).click();
  await expect(dialog).toHaveCount(0);
  const patch = (await invokeCalls(page, "drive_api")).find(call => call.args.method === "PATCH")!;
  expect(patch.args.path).toBe("drive/shares/sh-1");
  expect(patch.args.body).toEqual({ expiresInDays: null, password: "ab12" });
  await expect(share.locator(".status-pill")).toHaveText("永久有效");

  await share.getByLabel(/更多操作/).click();
  await menuItem(page, "取消分享").click();
  await page.locator(".modal").getByRole("button", { name: "取消分享" }).click();
  await expect(share).toHaveCount(0);
  await expect(page.locator(".drv-hint")).toContainText("还没有分享");
});

test("打开分享链接：识别提取码、浏览并保存到微盘", async ({ page }) => {
  await openDrive(page);
  await page.getByRole("button", { name: "打开分享链接" }).click();
  const dialog = page.locator(".modal");
  await dialog.getByLabel("分享链接").fill("http://127.0.0.1:8080/s/Xy12Ab34Cd");
  await dialog.getByRole("button", { name: "打开", exact: true }).click();
  // 没带提取码：提示输入。
  await dialog.getByLabel("提取码").fill("zzzz");
  await dialog.getByRole("button", { name: "打开", exact: true }).click();
  await expect(dialog.locator(".drv-error")).toHaveText("提取码错误");
  await dialog.getByLabel("分享链接").fill("「旅行照片」来自任务提醒微盘的分享\n链接：http://127.0.0.1:8080/s/Xy12Ab34Cd\n提取码：k7m2");
  await expect(dialog.getByLabel("提取码")).toHaveValue("k7m2");
  await dialog.getByRole("button", { name: "打开", exact: true }).click();

  await expect(dialog.locator(".drv-share-head")).toContainText("爱丽丝 分享于");
  await dialog.locator(".drv-main", { hasText: "旅行照片" }).click();
  await expect(dialog.locator(".drv-row")).toHaveCount(2);
  await dialog.getByLabel("选择 行程.pdf").check();
  await dialog.getByRole("button", { name: "保存选中的到微盘" }).click();
  await page.locator(".modal").last().getByRole("button", { name: "保存到这里" }).click();
  await expect(dialog.locator(".drv-toast")).toHaveText("已保存到微盘");
  const [saved] = await apiCalls(page, "/save-share");
  expect(saved.path).toBe("drive/spaces/personal/save-share");
  expect(saved.body).toEqual({ code: "Xy12Ab34Cd", password: "k7m2", ids: ["s-3"], parentId: null });

  // 图片预览经分享来源取文件。
  await dialog.locator(".drv-main", { hasText: "海边.png" }).click();
  await expect.poll(async () => (await invokeCalls(page, "chat_file_bytes")).map(call => call.args.source)).toContainEqual({
    shareCode: "Xy12Ab34Cd",
    nodeId: "s-2",
    token: "0a1b2c"
  });
});

test("聊天里的分享链接在应用内打开", async ({ page }) => {
  const extra = `
    const chat = window.__TAURI_MOCK__.chat;
    chat.messages.push({ ...chat.messages[1], id: 30, content: "看看这个 http://127.0.0.1:8080/s/Xy12Ab34Cd?pwd=k7m2" });
  `;
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");\n${extra}` });
  await page.goto("/");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await page.locator(".chat-link", { hasText: "/s/Xy12Ab34Cd" }).click();
  const dialog = page.locator(".modal", { hasText: "分享的文件" });
  await expect(dialog.locator(".drv-share-head")).toContainText("旅行照片");
  expect(await invokeCalls(page, "chat_open_link")).toEqual([]);
  const open = (await invokeCalls(page, "drive_api")).find(call => String(call.args.path).startsWith("drive/shared/"))!;
  expect(open.args.body).toEqual({ password: "k7m2" });
});

test("旧服务端不显示分享入口", async ({ page }) => {
  await openDrive(page, { drive: { shareSupported: false } });
  await row(page, "设计稿").getByLabel("更多操作").click();
  await expect(menuItem(page, "打开")).toBeVisible();
  await expect(menuItem(page, "分享…")).toHaveCount(0);
  await expect(page.getByRole("button", { name: "我的分享" })).toHaveCount(0);
});
