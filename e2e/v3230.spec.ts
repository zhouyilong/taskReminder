import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, openStickyNote, test } from "./fixtures";

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

const openPage = async (page: Page, path: string, seed: Record<string, unknown>, label?: string) => {
  const metadata = label
    ? `\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify({ currentWindow: { label }, currentWebview: { label, windowLabel: label } })};`
    : "";
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}${metadata}`
  });
  await page.goto(path);
};

const emit = (page: Page, name: string, payload: unknown) =>
  page.evaluate(({ event, data }) => {
    (window as unknown as { __TAURI_MOCK__: { emit: (n: string, p: unknown) => void } }).__TAURI_MOCK__.emit(event, data);
  }, { event: name, data: payload });

const openStandalone = (page: Page, label: string, extraSeed: Record<string, unknown> = {}) =>
  openPage(page, "/standalone.html", { ...CLOUD_SEED, ...extraSeed }, label);

test("便签集合列表支持行内按钮与右键菜单直接修改便签名称", async ({ page }) => {
  await openPage(page, "/sticky-todo-list.html", {
    tasks: [
      { id: "t-1", description: "原便签名称", status: "PENDING", createdAt: "2026-12-28T09:00:00" },
      { id: "t-2", description: "另一条待办", status: "PENDING", createdAt: "2026-12-28T09:05:00" }
    ]
  });

  const firstRow = page.locator(".todo-sticky-row", { hasText: "原便签名称" });
  await firstRow.hover();
  await firstRow.getByRole("button", { name: "重命名：原便签名称" }).click();
  const input = page.getByLabel("修改便签名称");
  await expect(input).toBeVisible();
  await input.fill("列表内已修改名称");
  await input.press("Enter");

  await expect(page.locator(".todo-sticky-text").first()).toHaveText("列表内已修改名称");
  const calls = await invokeCalls(page, "update_sticky_note_title");
  expect(calls).toHaveLength(1);
  expect(calls[0].args.payload).toEqual({ taskId: "t-1", title: "列表内已修改名称" });

  // 右键菜单进入重命名后按 Esc 取消不提交。
  const secondRow = page.locator(".todo-sticky-row", { hasText: "另一条待办" });
  await secondRow.click({ button: "right" });
  await page.getByRole("menuitem", { name: "重命名" }).click();
  const secondInput = page.getByLabel("修改便签名称");
  await secondInput.fill("临时改动");
  await secondInput.press("Escape");
  await expect(page.locator(".todo-sticky-text").nth(1)).toHaveText("另一条待办");
  expect(await invokeCalls(page, "update_sticky_note_title")).toHaveLength(1);
});

test("工作台与聊天独立窗口左上角显示版本号并支持点击更新", async ({ page }) => {
  const readyRelease = {
    id: "rel-3231",
    version: "3.2.31",
    notes: "## 新功能\n- 独立窗口直接更新",
    fileSize: 2048,
    sha256: "a".repeat(64)
  };
  await openStandalone(page, "workbench-inventory", {
    updater: {
      status: {
        revision: 1,
        phase: "idle",
        release: null,
        currentVersion: "3.2.31",
        downloadedBytes: 0,
        error: null,
        lastCheckedAt: null,
        platformSupported: true
      }
    }
  });

  const badge = page.locator(".standalone-tool-bar .app-version");
  await expect(badge).toHaveText("v3.2.31");
  await badge.click();
  expect(await invokeCalls(page, "check_for_updates")).toHaveLength(1);

  await emit(page, "updater-status", {
    revision: 2,
    phase: "ready",
    release: readyRelease,
    currentVersion: "3.2.31",
    downloadedBytes: 2048,
    error: null,
    lastCheckedAt: "2026-12-28T10:00:00",
    platformSupported: true
  });
  await expect(badge).toHaveClass(/has-update/);
  await badge.click();
  const modal = page.locator(".modal");
  await expect(modal).toContainText("确认软件更新");
  await expect(modal).toContainText("v3.2.31");
  await modal.getByRole("button", { name: "确认安装并重启" }).click();
  const installs = await invokeCalls(page, "install_ready_update");
  expect(installs).toHaveLength(1);
  expect(installs[0].args).toEqual({ releaseId: "rel-3231" });

  // 独立聊天窗口左上角同样显示当前版本号。
  await openStandalone(page, "chat");
  await expect(page.locator(".section-heading .app-version")).toHaveText("v3.2.31");
});

test("便签支持右键插入勾选框与常用 Markdown 语法", async ({ page }) => {
  await openStickyNote(page, "note", "准备会议纪要");
  const editor = page.locator(".ProseMirror");
  const firstPara = editor.locator("p").first();
  await expect(firstPara).toHaveText("准备会议纪要");

  await firstPara.click({ button: "right" });
  const menu = page.getByRole("menu", { name: "插入 Markdown 语法" });
  await expect(menu).toBeVisible();
  await menu.getByRole("menuitem", { name: /勾选框/ }).click();

  await expect(editor.locator("li")).toHaveCount(1);
  await expect(editor.locator("li")).toContainText("准备会议纪要");
  await expect(page.locator(".paper-note-progress-text")).toHaveText("0/1");

  // 已在勾选框中再次右键插入勾选框，会在下方新增一项未勾选任务。
  await editor.locator("li p").first().click({ button: "right" });
  await page.getByRole("menuitem", { name: /勾选框/ }).click();
  await expect(editor.locator("li")).toHaveCount(2);

  await page.getByTitle("关闭", { exact: true }).click();
  await expect.poll(async () => (await invokeCalls(page, "save_sticky_note_content")).length).toBe(1);
  const [save] = await invokeCalls(page, "save_sticky_note_content");
  const { content } = save.args.payload as { content: string };
  expect(content).toContain("[ ] 准备会议纪要");
});

test("便签勾选框勾选后自动下沉行，未勾选排在前面，并可一步撤销", async ({ page }) => {
  await openStickyNote(page, "note", "- [ ] 第一项\n- [ ] 第二项\n- [ ] 第三项");
  const editor = page.locator(".ProseMirror");
  const items = editor.locator("li p");
  await expect(items).toHaveText(["第一项", "第二项", "第三项"]);

  // 勾选第一项：自动下沉到列表末尾。
  await editor.locator("li .label-wrapper").first().click();
  await expect(items).toHaveText(["第二项", "第三项", "第一项"]);
  await expect(page.locator(".paper-note-progress-text")).toHaveText("1/3");

  // 再勾选当前的“第二项”：沉到“第一项”之后。
  await editor.locator("li .label-wrapper").first().click();
  await expect(items).toHaveText(["第三项", "第一项", "第二项"]);
  await expect(page.locator(".paper-note-progress-text")).toHaveText("2/3");

  // 取消勾选“第二项”：回到未勾选区末尾，排在已勾选的“第一项”前面。
  await editor.locator("li .label-wrapper").last().click();
  await expect(items).toHaveText(["第三项", "第二项", "第一项"]);
  await expect(page.locator(".paper-note-progress-text")).toHaveText("1/3");

  // 按一次撤销恢复上一次勾选与排序。
  await page.keyboard.press("ControlOrMeta+z");
  await expect(items).toHaveText(["第三项", "第一项", "第二项"]);
});
