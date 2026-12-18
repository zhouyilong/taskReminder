import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.16：个人头像与群头像、收纳照片查看器、截图与标注、新消息卡片的图片缩略图。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };

const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;

const openChat = async (page: Page) => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");` });
  await page.goto("/");
  await expect(page.locator(".chat-item").first()).toBeVisible();
};

const emit = (page: Page, event: string, payload: unknown) =>
  page.evaluate(([name, data]) => (window as any).__TAURI_MOCK__.emit(name, data), [event, payload] as const);

/** 在页面里生成一张 PNG，供选择文件用。 */
const pngFile = async (page: Page, width: number, height: number) => {
  const base64 = await page.evaluate(
    ([w, h]) => {
      const canvas = document.createElement("canvas");
      [canvas.width, canvas.height] = [w, h];
      const context = canvas.getContext("2d")!;
      context.fillStyle = "#c43e6e";
      context.fillRect(0, 0, w, h);
      return canvas.toDataURL("image/png").split(",")[1];
    },
    [width, height] as const
  );
  return { name: "头像.png", mimeType: "image/png", buffer: Buffer.from(base64, "base64") };
};

test("头像：裁剪后上传本人头像，可以移除；别人换头像即时更新", async ({ page }) => {
  await openChat(page);
  await page.getByRole("button", { name: "更换我的头像" }).click();
  const modal = page.locator(".modal", { hasText: "我的头像" });
  await modal.locator("input[type=file]").setInputFiles(await pngFile(page, 600, 300));
  const crop = modal.locator(".avatar-crop");
  await expect(crop.locator("img")).toBeVisible();
  // 滚轮放大后向右拖到头，仍然铺满取景框。
  await crop.hover();
  await page.mouse.wheel(0, -300);
  await page.mouse.down();
  await page.mouse.move(2000, 400, { steps: 4 });
  await page.mouse.up();
  const [frame, image] = [(await crop.boundingBox())!, (await crop.locator("img").boundingBox())!];
  expect(image.x).toBeLessThanOrEqual(frame.x + 0.5);
  expect(image.x + image.width).toBeGreaterThanOrEqual(frame.x + frame.width - 0.5);
  await modal.getByRole("button", { name: "保存" }).click();
  await expect(modal).toHaveCount(0);
  const [call] = await invokeCalls(page, "chat_set_avatar");
  expect(call.args.headers).toBeNull();
  expect(call.args.bytes as number).toBeGreaterThan(100);
  await expect(page.locator(".chat-me .chat-avatar-img")).toBeVisible();

  await page.getByRole("button", { name: "更换我的头像" }).click();
  await modal.getByRole("button", { name: "移除头像" }).click();
  await expect(modal.getByRole("button", { name: "选择图片" })).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(page.locator(".chat-me .chat-avatar-img")).toHaveCount(0);

  const alice = page.locator(".chat-item", { hasText: "爱丽丝" });
  await expect(alice.locator(".chat-avatar-img")).toHaveCount(0);
  const aliceId = await page.evaluate(() => (window as any).__TAURI_MOCK__.chat.contacts.find((c: any) => c.nickname === "爱丽丝").id);
  await emit(page, "chat-event", { type: "user_avatar_changed", userId: aliceId, avatar: "f".repeat(64) });
  await expect(alice.locator(".chat-avatar-img")).toBeVisible();
});

test("群头像：群主在群设置里上传", async ({ page }) => {
  await openChat(page);
  // v3.2.22：“新建群聊”在“+”菜单里。
  await page.getByRole("button", { name: "发起聊天" }).click();
  await page.locator(".context-menu").getByText("新建群聊", { exact: true }).click();
  const create = page.locator(".modal", { hasText: "新建群聊" });
  await create.getByLabel("群名称").fill("项目组");
  await create.locator(".chat-picker-item").first().click();
  await create.getByRole("button", { name: "确认" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("项目组");
  await page.getByRole("button", { name: "群设置" }).click();
  await page.getByRole("button", { name: "上传群头像" }).click();
  const modal = page.locator(".modal", { hasText: "群成员都能看到" });
  await modal.locator("input[type=file]").setInputFiles(await pngFile(page, 300, 300));
  await page.locator(".modal", { has: page.locator(".avatar-crop") }).getByRole("button", { name: "保存" }).click();
  await expect(page.locator(".chat-group-head .chat-avatar-img")).toBeVisible();
  const [call] = await invokeCalls(page, "chat_set_avatar");
  expect((call.args.headers as Record<string, string>)["x-conversation-id"]).toBeTruthy();
  await expect(page.getByRole("button", { name: "更换群头像" })).toBeVisible();
});

test("聊天截图：按钮发起，完成后放进草稿，按 Enter 才发送", async ({ page }) => {
  await openChat(page);
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await page.getByRole("button", { name: "截图", exact: true }).click();
  await expect.poll(async () => (await invokeCalls(page, "screenshot_start")).map(call => call.args)).toEqual([{ hideWindow: false }]);

  await emit(page, "screenshot-finished", null);
  const staged = page.locator(".chat-staged-item");
  await expect(staged).toHaveCount(1);
  await expect(staged.locator(".chat-file-name")).toHaveText(/^截图-\d{8}-\d{6}\.png$/);
  await expect(staged.locator("img")).toBeVisible();
  expect(await invokeCalls(page, "chat_upload_bytes")).toHaveLength(0);
  await page.getByLabel("消息内容").press("Enter");
  await expect.poll(async () => (await invokeCalls(page, "chat_upload_bytes")).length).toBe(1);

  // 记住“截图时隐藏当前窗口”。
  await page.getByRole("button", { name: "截图选项" }).click();
  await page.locator(".context-menu").getByText("截图时隐藏当前窗口").click();
  await page.getByRole("button", { name: "截图", exact: true }).click();
  await expect.poll(async () => (await invokeCalls(page, "screenshot_start")).at(-1)!.args).toEqual({ hideWindow: true });
});

test("不支持截图的系统不显示入口", async ({ page }) => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nwindow.__TAURI_MOCK__.chat.screenshotSupported = false;\nlocalStorage.setItem("activeTab", "chat");` });
  await page.goto("/");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.getByRole("button", { name: "添加图片" })).toBeVisible();
  await expect(page.getByRole("button", { name: "截图", exact: true })).toHaveCount(0);
});

// ---------- 截图窗口：画面 1500 × 900，页面 1000 × 600，即 150% 缩放 ----------

const openShot = async (page: Page) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  const info = { index: 0, width: 1500, height: 900, windows: [{ x: 300, y: 150, width: 600, height: 450 }], insert: true };
  await page.addInitScript({ content: `${MOCK_SOURCE}\nwindow.__SCREENSHOT__ = ${JSON.stringify(info)};` });
  await page.goto("/screenshot.html");
  await expect.poll(async () => (await invokeCalls(page, "screenshot_ready")).length).toBe(1);
};

const drag = async (page: Page, from: [number, number], to: [number, number]) => {
  await page.mouse.move(...from);
  await page.mouse.down();
  await page.mouse.move((from[0] + to[0]) / 2, (from[1] + to[1]) / 2);
  await page.mouse.move(...to);
  await page.mouse.up();
};

/** 导出的图片尺寸与指定像素（相对选区左上角）。 */
const exported = (page: Page, points: [number, number][]) =>
  page.evaluate(async list => {
    const bitmap = await createImageBitmap(new Blob([(window as any).__TAURI_MOCK__.chat.lastShot]));
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [bitmap.width, bitmap.height];
    const context = canvas.getContext("2d")!;
    context.drawImage(bitmap, 0, 0);
    return {
      width: bitmap.width,
      height: bitmap.height,
      pixels: list.map(([x, y]) => Array.from(context.getImageData(x, y, 1, 1).data).slice(0, 3))
    };
  }, points);

test("截图：框选、调整、标注，按物理像素导出", async ({ page }) => {
  await openShot(page);
  await drag(page, [100, 100], [500, 300]);
  const frame = page.locator(".shot-frame");
  await expect(frame.locator(".shot-size")).toHaveText("600 × 300");
  const toolbar = page.getByRole("toolbar", { name: "截图工具" });
  await expect(toolbar).toBeVisible();

  // 拖右下角放大，再整体平移，方向键微调 1 像素。
  await drag(page, [500, 300], [600, 400]);
  await expect(frame.locator(".shot-size")).toHaveText("750 × 450");
  await drag(page, [300, 200], [320, 220]);
  await expect.poll(async () => (await frame.boundingBox())!.x).toBeCloseTo(120, 0);
  await page.keyboard.press("ArrowLeft");
  await page.keyboard.press("ArrowRight");

  // 红色粗矩形：边框落在预期位置。
  await toolbar.getByRole("button", { name: "矩形" }).click();
  await toolbar.getByRole("button", { name: "粗" }).click();
  await drag(page, [220, 220], [320, 320]);
  // 画到选区外的部分不会导出；撤销后不留下。
  await toolbar.getByRole("button", { name: "画笔" }).click();
  await drag(page, [400, 200], [900, 200]);
  await page.keyboard.press("Control+z");

  await toolbar.getByRole("button", { name: "文字" }).click();
  await page.mouse.click(400, 300);
  await page.getByLabel("文字内容").fill("看这里");
  await page.keyboard.press("Escape");
  await expect(page.getByLabel("文字内容")).toHaveCount(0);
  await page.mouse.click(400, 300);
  await page.getByLabel("文字内容").fill("看这里");

  await toolbar.getByRole("button", { name: "完成" }).click();
  await expect.poll(async () => (await invokeCalls(page, "screenshot_finish")).length).toBe(1);
  // 选区左上角在画面 (180, 180)；矩形左边框中点在页面 (220, 270) → 画面 (330, 405) → 选区内 (150, 225)。
  const result = await exported(page, [
    [150, 225],
    [225, 225]
  ]);
  expect([result.width, result.height]).toEqual([750, 450]);
  expect(result.pixels[0]).toEqual([0xf5, 0x22, 0x2d]);
  // 没有标注的地方是原画面：x = 405、y = 405 的渐变色。
  expect(result.pixels[1][0]).toBe(Math.round((405 * 255) / 1500));
});

test("截图：单击选中窗口，马赛克盖住内容，Esc 取消", async ({ page }) => {
  await openShot(page);
  await page.mouse.move(400, 200);
  await expect(page.locator(".shot-frame.is-hint .shot-size")).toHaveText("600 × 450");
  await page.mouse.click(400, 200);
  await expect(page.locator(".shot-frame:not(.is-hint) .shot-size")).toHaveText("600 × 450");

  await page.getByRole("button", { name: "马赛克" }).click();
  await drag(page, [300, 200], [400, 200]);
  await page.keyboard.press("Enter");
  await expect.poll(async () => (await invokeCalls(page, "screenshot_finish")).length).toBe(1);
  // 马赛克按 15 像素一块：同一块内相邻像素颜色相同（原画面横向是渐变，每 6 像素变一次）。
  const { pixels } = await exported(page, [
    [226, 150],
    [238, 150]
  ]);
  expect(pixels[0]).toEqual(pixels[1]);

  // 右键回到重新选择，Esc 结束。
  await page.mouse.click(400, 200, { button: "right" });
  await expect(page.locator(".shot-toolbar")).toHaveCount(0);
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await invokeCalls(page, "screenshot_cancel")).length).toBe(1);
});

test("截图：画面读取失败时报告原因，不直接取消全部屏幕", async ({ page }) => {
  const info = { index: 1, width: 1500, height: 900, windows: [], insert: false };
  // 画面字节数与尺寸不符，创建 ImageData 会抛错。
  await page.addInitScript({
    content: `${MOCK_SOURCE}\nwindow.__SCREENSHOT__ = ${JSON.stringify(info)};\nwindow.__TAURI_MOCK__.shot = new Uint8ClampedArray(16);`
  });
  await page.goto("/screenshot.html");
  await expect.poll(async () => (await invokeCalls(page, "screenshot_failed")).length).toBe(1);
  expect((await invokeCalls(page, "screenshot_failed"))[0].args!.message).toContain("读取画面失败");
  expect(await invokeCalls(page, "screenshot_ready")).toHaveLength(0);
  expect(await invokeCalls(page, "screenshot_cancel")).toHaveLength(0);
});

// ---------- 新消息卡片 ----------

const image = { id: "f1", name: "截图.png", size: 10, mime: "image/png", sha256: "a".repeat(64), thumbnailSha256: "b".repeat(64), available: true };
const digest = (items: Record<string, unknown>[]) => ({ items, totalMessages: items.length, totalConversations: items.length, popup: true });
const item = (id: string, extra: Record<string, unknown> = {}) => ({ conversationId: id, name: `会话${id}`, kind: "direct", count: 1, preview: "在吗", messageId: 7, ...extra });

test("新消息卡片：图片显示缩略图，多个会话时用小图", async ({ page }) => {
  // 与 scheduler.rs 的 CHAT_IMAGE_HEIGHT 一致。
  await page.setViewportSize({ width: 340, height: 244 });
  const thumbnail = await page.evaluate(() => {
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [320, 180];
    const context = canvas.getContext("2d")!;
    context.fillStyle = "#1677ff";
    context.fillRect(0, 0, 320, 180);
    return canvas.toDataURL("image/png").split(",")[1];
  });
  const single = digest([item("a", { preview: "[图片]", image })]);
  await page.addInitScript({ content: `${MOCK_SOURCE}\nObject.assign(window.__TAURI_MOCK__.chat, ${JSON.stringify({ digest: single, thumbnail })});` });
  await page.goto("/notification.html");
  const large = page.locator(".chat-alert-image img");
  await expect(large).toBeVisible();
  const box = (await large.boundingBox())!;
  expect(box.height).toBeGreaterThan(90);
  const button = (await page.getByRole("button", { name: "查看", exact: true }).boundingBox())!;
  expect(button.y + button.height).toBeLessThanOrEqual(244);
  expect(box.y + box.height).toBeLessThanOrEqual(button.y);
  expect((await invokeCalls(page, "chat_file_bytes"))[0].args).toMatchObject({ source: { conversationId: "a", messageId: 7 }, thumbnail: true });
  await page.locator(".chat-alert-image").click();
  expect((await invokeCalls(page, "chat_alert_open"))[0].args).toEqual({ conversationId: "a" });

  await page.setViewportSize({ width: 340, height: 154 });
  await emit(page, "chat-digest", digest([item("b"), item("a", { preview: "[图片]", image })]));
  await expect(page.locator(".chat-alert-thumb")).toHaveCount(1);
  await expect(page.locator(".chat-alert-image")).toHaveCount(0);

  // 撤回后缩略图消失。
  await emit(page, "chat-digest", digest([item("b"), item("a", { preview: "撤回了一条消息" })]));
  await expect(page.locator(".chat-alert-thumb")).toHaveCount(0);
});

// ---------- 物品收纳 ----------

test("收纳：点击物品图片打开查看器，可缩放、切换、复制与另存", async ({ page }) => {
  const photos = ["1", "2"].map(n => ({ sha256: n.repeat(64), thumb: `${n}a`.repeat(32), width: 800, height: 600 }));
  await page.addInitScript({
    content: `${seeded({
      withDefaults: true,
      settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
      cloud: { ...cloud, userId: "u-me" }
    })}\nlocalStorage.setItem("activeTab", "workbench"); localStorage.setItem("workbench.openModes", JSON.stringify({ inventory: "tab" }));`
  });
  await page.goto("/");
  await page.evaluate(list => {
    const { db } = (window as any).__TAURI_MOCK__.inventory;
    db.items[0].photos = list;
    const canvas = document.createElement("canvas");
    [canvas.width, canvas.height] = [800, 600];
    canvas.getContext("2d")!.fillRect(0, 0, 800, 600);
    (window as any).__TAURI_MOCK__.inventoryPhoto = canvas.toDataURL("image/png").split(",")[1];
  }, photos);
  await page.locator(".workbench .wb-fav-tile", { hasText: "物品收纳" }).click();
  const card = page.locator(".inv-card", { has: page.locator(".inv-cover-badge") });
  await card.hover();
  await card.locator(".inv-card-zoom").click();
  const viewer = page.locator(".image-viewer");
  await expect(viewer).toContainText("1 / 2");
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  // 点卡片仍是打开详情。
  await card.locator(".inv-card-main").click();
  const cover = page.locator(".inv-detail-cover");
  await cover.click();
  await expect(viewer.locator("img")).toBeVisible();
  const scale = viewer.locator("output");
  const before = await scale.textContent();
  await viewer.getByRole("button", { name: "放大" }).click();
  await expect(scale).not.toHaveText(before!);
  await viewer.getByRole("button", { name: "下一张" }).click();
  await expect(viewer).toContainText("2 / 2");
  await viewer.getByRole("button", { name: "复制图片" }).click();
  await expect(viewer.getByRole("button", { name: "已复制" })).toBeVisible();
  await viewer.getByRole("button", { name: "另存为" }).click();
  expect((await invokeCalls(page, "inventory_copy_photo"))[0].args.sha256).toBe("2".repeat(64));
  expect((await invokeCalls(page, "inventory_save_photo"))[0].args.sha256).toBe("2".repeat(64));
  await page.keyboard.press("Escape");
  await expect(viewer).toHaveCount(0);
  await expect(page.locator(".inv-detail")).toBeVisible();
});

test("设置：可以修改截图快捷键", async ({ app }) => {
  await app.getByRole("button", { name: "设置" }).first().click();
  await app.getByText("快捷键", { exact: true }).first().click();
  const field = app.getByLabel("截图快捷键");
  await expect(field).toHaveValue(/X/);
  await field.focus();
  await app.keyboard.press("Control+Alt+j");
  await expect(field).toHaveValue(/J/);
});
