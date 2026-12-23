import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.18：微盘（聊天侧栏、存入、从微盘选择、独立窗口）、打开文件夹、便签透明度。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;
const FILES = `
  const chat = window.__TAURI_MOCK__.chat;
  const attach = (id, name, kind) => chat.messages.push({
    ...chat.messages[1], id, content: name, msgType: kind,
    attachment: { id: "f-x" + id, name, size: 2048, mime: kind === "image" ? "image/png" : "application/pdf", kind, sha256: String(id).padEnd(64, "0"), available: true }
  });
  attach(20, "合同.pdf", "file");
  attach(21, "现场.png", "image");
`;

const openAlice = async (page: Page, extra = "") => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");\n${FILES}\n${extra}` });
  await page.goto("/");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("爱丽丝");
};
/** 工作台应用的独立窗口。 */
const openDrive = async (page: Page, seed: Record<string, unknown> = {}) => {
  const metadata = { currentWindow: { label: "workbench-drive" }, currentWebview: { label: "workbench-drive", windowLabel: "workbench-drive" } };
  await page.addInitScript({ content: `${seeded({ cloud, ...seed })}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};` });
  await page.goto("/standalone.html");
};
const menuItem = (page: Page, name: string) => page.locator(".context-menu").getByText(name, { exact: true });
const row = (page: Page, name: string) => page.locator(".drv-row", { hasText: name });
const apiCalls = async (page: Page, suffix: string) =>
  (await invokeCalls(page, "drive_api")).filter(call => String(call.args.path).endsWith(suffix)).map(call => call.args);

test("聊天右键文件与图片：打开文件夹", async ({ page }) => {
  await openAlice(page);
  await page.locator(".chat-bubble", { hasText: "合同.pdf" }).click({ button: "right" });
  await menuItem(page, "打开文件夹").click();
  await expect.poll(async () => (await invokeCalls(page, "chat_open_folder")).map(call => call.args)).toEqual([
    { source: { conversationId: "c-alice", messageId: 20 }, sha256: "20".padEnd(64, "0"), name: "合同.pdf", downloadId: expect.any(String) }
  ]);
  await page.locator(".chat-bubble img").last().click({ button: "right" });
  await expect(menuItem(page, "打开文件夹")).toBeVisible();
  // 菜单不超出窗口。
  const box = (await page.locator(".context-menu").boundingBox())!;
  const viewport = page.viewportSize()!;
  expect(box.y + box.height).toBeLessThanOrEqual(viewport.height);
  expect(box.x + box.width).toBeLessThanOrEqual(viewport.width);
});

test("聊天文件存入微盘，再在会话微盘里看到并定位", async ({ page }) => {
  await openAlice(page);
  await page.locator(".chat-bubble", { hasText: "合同.pdf" }).click({ button: "right" });
  await menuItem(page, "存入微盘…").click();
  const dialog = page.locator(".modal");
  await dialog.getByLabel("选择微盘").selectOption("c-alice");
  await dialog.locator(".drv-target-item", { hasText: "会议资料" }).click();
  await dialog.locator(".drv-modal-actions .button").last().click();
  await expect(page.locator(".chat-toast")).toHaveText("已存入微盘");
  const [saved] = await apiCalls(page, "/import");
  expect(saved.path).toBe("drive/spaces/c-alice/import");
  expect((saved.body as any).sources).toEqual([{ type: "message", conversationId: "c-alice", messageId: 20 }]);

  await page.getByRole("button", { name: "微盘", exact: true }).click();
  const panel = page.locator(".chat-drive-panel");
  await panel.locator(".drv-main", { hasText: "会议资料" }).click();
  await expect(row(page, "合同.pdf")).toContainText("来自聊天");
  await expect(row(page, "议程.docx")).toBeVisible();

  // 聊天文件页签列出会话里发过的全部文件。
  await panel.getByRole("tab", { name: "聊天文件" }).click();
  await expect(panel.locator(".drv-row")).toHaveCount(2);
  await panel.getByRole("button", { name: "图片", exact: true }).click();
  await expect(panel.locator(".drv-row")).toHaveCount(1);
  await expect(panel.locator(".drv-row")).toContainText("现场.png");

  await panel.getByRole("button", { name: "关闭" }).click();
  await expect(panel).toHaveCount(0);
});

test("从微盘选择文件放进草稿，发送时不再上传", async ({ page }) => {
  await openAlice(page);
  await page.getByRole("button", { name: "从微盘选择" }).click();
  const dialog = page.locator(".modal");
  await dialog.getByLabel("选择微盘").selectOption("personal");
  await row(page, "报价单.xlsx").locator(".drv-main").click();
  await row(page, "合影.png").locator(".drv-main").click();
  await dialog.getByRole("button", { name: "添加到草稿" }).click();
  await expect(dialog).toHaveCount(0);
  await page.evaluate(() => Object.assign((window as any).__TAURI_MOCK__.chat.files, {
    fd2: { id: "fd2", kind: "file", size: 4096, mime: "application/octet-stream", sha256: "2" },
    fd3: { id: "fd3", kind: "image", size: 10240, mime: "image/png", sha256: "3" }
  }));
  await page.getByLabel("消息内容").press("Enter");
  await expect.poll(async () => (await invokeCalls(page, "chat_send_message")).map(call => (call.args.payload as any).fileId).sort()).toEqual(["fd2", "fd3"]);
  expect(await invokeCalls(page, "chat_upload_path")).toEqual([]);
});

test("独立窗口：新建文件夹、上传、重命名、删除与恢复", async ({ page }) => {
  await openDrive(page);
  await expect(page.locator(".drv-space.is-active")).toContainText("我的微盘");
  await expect(page.locator(".drv-row")).toHaveCount(3);

  await page.getByRole("button", { name: "新建文件夹" }).click();
  await page.getByLabel("文件夹名称").fill("归档");
  await page.getByLabel("文件夹名称").press("Enter");
  await row(page, "归档").locator(".drv-main").click();

  await page.evaluate(() => {
    (window as any).__TAURI_MOCK__.chat.pickFiles = [{ path: "C:/tmp/周报.docx", name: "周报.docx", size: 3000 }];
  });
  await page.getByRole("button", { name: "上传", exact: true }).click();
  await expect(row(page, "周报.docx")).toBeVisible();

  await row(page, "周报.docx").getByLabel("更多操作").click();
  await menuItem(page, "重命名").click();
  await page.getByLabel("新名称").fill("第 50 周周报.docx");
  await page.getByLabel("新名称").press("Enter");
  await expect(row(page, "第 50 周周报.docx")).toBeVisible();
  // 回车后失焦不会重复提交。
  expect((await invokeCalls(page, "drive_api")).filter(call => call.args.method === "PATCH")).toHaveLength(1);

  await row(page, "第 50 周周报.docx").getByLabel("更多操作").click();
  await menuItem(page, "删除").click();
  await page.locator(".modal").getByRole("button", { name: "删除", exact: true }).click();
  await expect(page.locator(".drv-row")).toHaveCount(0);
  await page.getByRole("tab", { name: "回收站" }).click();
  await page.getByRole("button", { name: "恢复", exact: true }).click();
  await page.getByRole("tab", { name: "文件", exact: true }).click();
  await page.getByRole("button", { name: "全部文件" }).click();
  await row(page, "归档").locator(".drv-main").click();
  await expect(row(page, "第 50 周周报.docx")).toBeVisible();
});

test("独立窗口：多选发送到聊天；搜索、预览与定位", async ({ page }) => {
  await openDrive(page);
  await page.getByLabel("选择 报价单.xlsx").check();
  await page.evaluate(() => {
    (window as any).__TAURI_MOCK__.chat.files.fd2 = { id: "fd2", kind: "file", size: 4096, mime: "application/octet-stream", sha256: "2" };
  });
  await page.getByRole("button", { name: "发送到聊天" }).click();
  const dialog = page.locator(".modal");
  await dialog.locator(".drv-target-item", { hasText: "爱丽丝" }).click();
  await dialog.locator(".drv-modal-actions .button").last().click();
  await expect(page.locator(".drv-toast")).toContainText("已发送给 爱丽丝");
  expect((await invokeCalls(page, "chat_send_message"))[0].args).toMatchObject({ conversationId: "c-alice", payload: { fileId: "fd2", content: "报价单.xlsx" } });

  await page.getByLabel("搜索微盘").fill("首页");
  await expect(page.locator(".drv-row")).toHaveCount(1);
  await expect(row(page, "首页.png")).toContainText("设计稿");
  await row(page, "首页.png").locator(".drv-main").click();
  await expect(page.locator(".image-viewer, .chat-viewer").first()).toBeVisible();
  await page.keyboard.press("Escape");

  await page.evaluate(() => {
    (window as any).__TAURI_MOCK__.drive.nodes["c-alice"][1].source = { conversationId: "c-alice", messageId: 2 };
  });
  await page.locator(".drv-space", { hasText: "爱丽丝" }).click();
  await row(page, "会议资料").locator(".drv-main").click();
  await row(page, "议程.docx").click({ button: "right" });
  await menuItem(page, "定位到聊天").click();
  await expect.poll(async () => (await invokeCalls(page, "chat_locate_message")).map(call => call.args)).toEqual([{ conversationId: "c-alice", messageId: 2 }]);
});

test("旧服务端：不显示微盘入口，仍可打开文件夹", async ({ page }) => {
  await openAlice(page, `chat.features = chat.features.filter(item => item !== "chat.drive");`);
  await expect(page.getByRole("button", { name: "微盘", exact: true })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "从微盘选择" })).toHaveCount(0);
  await page.locator(".chat-bubble", { hasText: "合同.pdf" }).click({ button: "right" });
  await expect(menuItem(page, "打开文件夹")).toBeVisible();
  await expect(menuItem(page, "存入微盘…")).toHaveCount(0);
});

for (const [name, seed, title] of [
  ["本地模式", { cloud: { mode: "local" } }, "微盘需要云端模式"],
  ["旧服务端", { drive: { supported: false } }, "当前服务端不支持微盘"]
] as const) {
  test(`独立窗口说明页：${name}`, async ({ page }) => {
    await openDrive(page, seed);
    await expect(page.locator(".drv-gate .drv-title")).toHaveText(title);
  });
}

test("从微盘窗口定位：切到聊天并打开原消息", async ({ page }) => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "tasks");` });
  await page.goto("/");
  await expect(page.locator(".section-title").first()).toBeVisible();
  await expect.poll(async () => (await invokeCalls(page, "chat_list_conversations")).length).toBeGreaterThan(0);
  await page.evaluate(() => (window as any).__TAURI_MOCK__.emit("chat-locate-message", { conversationId: "c-alice", messageId: 2 }));
  await expect(page.locator(".chat-thread-name")).toHaveText("爱丽丝");
  await expect(page.locator(".chat-bubble", { hasText: "周五前把发布清单发我" })).toBeVisible();
});

test("便签透明度单独设置：只影响便签，取消时恢复", async ({ app: page }) => {
  await page.getByRole("button", { name: "设置" }).first().click();
  await page.getByRole("tab", { name: "外观" }).click();
  const range = page.getByLabel("便签透明度");
  await range.fill("0.5");
  const last = async () => (await invokeCalls(page, "emit_ui_state_changed")).at(-1)?.args;
  await expect.poll(last).toMatchObject({ windowOpacity: 1, stickyNoteOpacity: 0.5 });
  await page.locator(".modal").getByRole("button", { name: "取消" }).click();
  await expect.poll(last).toMatchObject({ windowOpacity: 1, stickyNoteOpacity: 1 });

  await page.getByRole("button", { name: "设置" }).first().click();
  await range.fill("0.7");
  await page.locator(".modal").getByRole("button", { name: "确认" }).click();
  await expect.poll(async () => (await invokeCalls(page, "save_settings")).at(-1)?.args.settings).toMatchObject({ windowOpacity: 1, stickyNoteOpacity: 0.7 });
  await expect.poll(last).toMatchObject({ stickyNoteOpacity: 0.7 });
});

test("便签集合与便签只跟随便签透明度", async ({ todoSticky: page }) => {
  const opacity = () => page.locator(".todo-sticky").evaluate(element => {
    let value = 1;
    for (let node: Element | null = element; node; node = node.parentElement) value *= Number(getComputedStyle(node).opacity);
    return value;
  });
  await page.evaluate(() => (window as any).__TAURI_MOCK__.emit("ui-state-changed", { uiScale: 1, theme: "dark", windowOpacity: 0.4, stickyNoteOpacity: 0.8 }));
  await expect.poll(opacity).toBeCloseTo(0.8, 2);
});
