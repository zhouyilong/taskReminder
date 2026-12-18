import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

const mock = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const boot = async (page: Page, label = "main", uploadDelay = 0) => {
  await page.addInitScript({ content: `
    window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ cloud, chat: { uploadDelay } })};
    ${mock}
    window.__TAURI_INTERNALS__.metadata.currentWindow.label = ${JSON.stringify(label)};
    window.__CHAT_TARGET__ = "c-alice";
    localStorage.setItem("activeTab", "chat");
  ` });
  await page.goto(label === "main" ? "/" : "/standalone.html");
  if (label === "main") await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  if (!label.startsWith("workbench-")) await expect(page.locator(".chat-bubble")).toHaveCount(3);
};

const pick = async (page: Page, names: string[], image = false) => {
  await page.evaluate(values => {
    const mock = (window as any).__TAURI_MOCK__;
    mock.chat.pickFiles = values.map(name => ({ path: "C:/files/" + name, name, size: 1024000 }));
  }, names);
  await page.getByRole("button", { name: image ? "添加图片" : "添加文件" }).click();
};

test("多附件草稿按会话保留，移除、引用、上传进度与顺序发送", async ({ page }) => {
  await boot(page, "main", 700);
  const row = page.locator(".chat-row", { hasText: "发布清单" });
  await row.locator(".chat-bubble").hover();
  await row.getByRole("button", { name: "回复" }).click();
  await pick(page, ["a.pdf", "b.pdf"]);
  await pick(page, ["c.png"], true);
  await page.getByLabel("移除 b.pdf").click();
  await page.getByLabel("消息内容").fill("一起看");
  await page.locator(".chat-item", { hasText: "公共大厅" }).click();
  await expect(page.locator(".chat-staged")).toHaveCount(0);
  await page.locator(".chat-item", { hasText: "[草稿]" }).click();
  await expect(page.locator(".chat-staged-item")).toHaveCount(2);
  await expect(page.getByLabel("消息内容")).toHaveValue("一起看");
  expect(await invokeCalls(page, "chat_upload_path")).toHaveLength(0);
  await page.getByLabel("消息内容").press("Enter");
  await expect(page.getByRole("progressbar", { name: "a.pdf 上传进度" })).toHaveAttribute("value", "45");
  await expect(page.locator(".chat-staged")).toHaveCount(0);
  await expect.poll(async () => (await invokeCalls(page, "chat_send_message")).length).toBe(3);
  const payloads = (await invokeCalls(page, "chat_send_message")).map(call => call.args.payload);
  expect(payloads).toMatchObject([
    { content: "a.pdf", msgType: "file", replyToId: 2 },
    { content: "c.png", msgType: "image", replyToId: null },
    { content: "一起看", replyToId: null }
  ]);
});

test("粘贴截图先预览，图片气泡跟随尺寸，缩放、切换、关闭与主题布局", async ({ page }) => {
  await boot(page);
  await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    canvas.width = 1440;
    canvas.height = 480;
    const blob = await new Promise<Blob>(resolve => canvas.toBlob(value => resolve(value!)));
    const transfer = new DataTransfer();
    transfer.items.add(new File([blob], "image.png", { type: "image/png" }));
    (window as any).__TAURI_MOCK__.chat.png = canvas.toDataURL().split(",")[1];
    document.querySelector(".chat-input")!.dispatchEvent(new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true }));
  });
  await expect(page.locator(".chat-staged-preview")).toBeVisible();
  expect(await invokeCalls(page, "chat_upload_bytes")).toHaveLength(0);
  await pick(page, ["图.png"], true);
  await page.getByLabel("消息内容").press("Enter");
  const images = page.locator(".chat-image-img:not(.is-pending)");
  await expect(images).toHaveCount(2);
  for (const width of [1200, 1200, 900]) {
    await page.setViewportSize({ width, height: 740 });
    await page.getByTitle("切换主题").click();
    if (width > 980) await page.locator(".sidebar-toggle").click();
    const bounds = await images.last().evaluate(img => ({
      image: img.getBoundingClientRect().toJSON(),
      bubble: img.closest(".chat-bubble")!.getBoundingClientRect().toJSON(),
      overflow: img.closest(".chat-messages")!.scrollWidth - img.closest(".chat-messages")!.clientWidth
    }));
    expect(bounds.image.width).toBeGreaterThan(160);
    expect(bounds.image.width / bounds.image.height).toBeCloseTo(3, 1);
    expect(bounds.bubble.height - bounds.image.height).toBeLessThan(4);
    expect(bounds.bubble.width - bounds.image.width).toBeLessThan(4);
    expect(bounds.overflow).toBe(0);
  }
  await images.last().click();
  const dialog = page.getByRole("dialog", { name: "查看图片" });
  await expect(dialog.getByRole("img")).toBeVisible();
  await dialog.getByLabel("上一张").click();
  await expect(dialog.getByLabel("下一张")).toBeVisible();
  await dialog.getByText("原始大小").click();
  await expect(dialog.locator("output")).toHaveText("100%");
  await dialog.getByLabel("放大").click();
  await expect(dialog.locator("output")).toHaveText("125%");
  await dialog.getByLabel("缩小").click();
  await expect(dialog.locator("output")).toHaveText("100%");
  const large = dialog.getByRole("img");
  const before = await large.boundingBox();
  await page.mouse.move(400, 340);
  await page.mouse.down();
  await page.mouse.move(460, 340);
  await page.mouse.up();
  expect((await large.boundingBox())!.x).toBeGreaterThan(before!.x);
  await page.mouse.wheel(0, -120);
  await expect(dialog.locator("output")).toHaveText("115%");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
});

test("独立聊天直接定位会话、搜索与转发，不加载主窗口数据", async ({ page }) => {
  await page.setViewportSize({ width: 860, height: 640 });
  await boot(page, "chat");
  await expect(page.locator(".sidebar, .titlebar, .chat-popout")).toHaveCount(0);
  expect(await invokeCalls(page, "list_active_tasks")).toHaveLength(0);
  await page.getByLabel("消息内容").press("Control+f");
  await expect(page.getByLabel("搜索聊天记录")).toBeFocused();
  await page.keyboard.press("Escape");
  await page.locator(".chat-bubble").first().click({ button: "right" });
  await page.locator(".context-menu").getByText("转发").click();
  await page.locator(".chat-forward-list").getByText("公共大厅").click();
  await page.getByRole("button", { name: "转发给 公共大厅" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("公共大厅");
  await expect(page.locator(".chat-bubble")).toHaveText("早上好");
  expect((await invokeCalls(page, "chat_send_message"))[0].args).toMatchObject({ conversationId: "public-lobby" });
});

test("独立入口携带会话和应用标识，工作台应用独立加载", async ({ page }) => {
  await boot(page);
  await page.locator(".chat-popout").click();
  await page.locator(".sidebar").getByText("工作台", { exact: true }).click();
  await expect(page.locator(".section-title").first()).toHaveText("工作台");
  await page.getByLabel("在独立窗口打开 JSON 格式化").click();
  await page.locator(".wb-card-main", { hasText: "工作日计算" }).click();
  await page.locator(".wb-appbar").getByText("独立窗口").click();
  expect((await invokeCalls(page, "open_standalone")).map(call => call.args)).toEqual([
    { appKey: null, conversationId: "c-alice" },
    { appKey: "json-format", conversationId: null },
    { appKey: "workday-calc", conversationId: null }
  ]);
  const tool = await page.context().newPage();
  await boot(tool, "workbench-json-format");
  await expect(tool.locator(".wba")).toBeVisible();
  await expect(tool.locator(".sidebar, .wb-appbar")).toHaveCount(0);
  await tool.close();
});


test("上传成功后发送失败，重试复用文件并在独立窗口窄屏下保留操作", async ({ page }) => {
  await page.setViewportSize({ width: 480, height: 480 });
  await boot(page, "chat");
  await page.evaluate(() => { (window as any).__TAURI_MOCK__.chat.failSends = 1; });
  await pick(page, ["大文件.zip"]);
  await page.getByLabel("消息内容").press("Enter");
  await page.locator(".chat-send-state").getByText("重试").click();
  await expect(page.locator(".chat-send-state")).toHaveCount(0);
  expect(await invokeCalls(page, "chat_upload_path")).toHaveLength(1);
  const sends = await invokeCalls(page, "chat_send_message");
  expect(sends).toHaveLength(2);
  expect(sends[1].args).toEqual(sends[0].args);
  await page.getByRole("button", { name: "返回", exact: true }).click();
  await expect(page.locator(".chat-list")).toBeVisible();
});

test("聊天气泡只加载缩略图，打开和翻页按原图哈希加载", async ({ page }) => {
  await boot(page);
  await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    const chat = (window as any).__TAURI_MOCK__.chat;
    canvas.width = 320;
    canvas.height = 160;
    chat.thumbnail = canvas.toDataURL("image/jpeg").split(",")[1];
    canvas.width = 1600;
    canvas.height = 800;
    chat.png = canvas.toDataURL().split(",")[1];
  });
  await pick(page, ["图1.png", "图2.png"], true);
  await page.getByLabel("消息内容").press("Enter");
  const images = page.locator(".chat-image-img:not(.is-pending)");
  await expect(images).toHaveCount(2);
  await expect(images.last()).toHaveJSProperty("naturalWidth", 320);
  const calls = async () => (await invokeCalls(page, "chat_file_bytes")).map(call => call.args);
  const thumbs = await calls();
  expect(thumbs).toHaveLength(2);
  expect(thumbs.every(call => call.thumbnail)).toBe(true);
  await images.last().click();
  const dialog = page.getByRole("dialog", { name: "查看图片" });
  await expect(dialog.getByRole("img")).toHaveJSProperty("naturalWidth", 1600);
  await dialog.getByLabel("上一张").click();
  await expect(dialog.getByRole("img")).toHaveJSProperty("naturalWidth", 1600);
  const originals = (await calls()).slice(2);
  expect(originals).toHaveLength(2);
  for (const original of originals) {
    expect(original.thumbnail).toBe(false);
    expect(original.sha256).not.toBe(thumbs.find(t => t.messageId === original.messageId)!.sha256);
  }
  await dialog.getByText("另存为").click();
  expect((await invokeCalls(page, "chat_save_file")).at(-1)!.args.sha256).toBe(originals[1].sha256);
});
