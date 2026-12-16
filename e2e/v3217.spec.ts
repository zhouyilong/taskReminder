import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.17：下雪特效、消息置顶与会话置顶、收藏、通话入口与记录、滚动截图。通话窗口在 call.spec.ts。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;

const openChat = async (page: Page, extra = "") => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");\n${extra}` });
  await page.goto("/");
  await expect(page.locator(".chat-item").first()).toBeVisible();
};
const openAlice = async (page: Page, extra = "") => {
  await openChat(page, extra);
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("爱丽丝");
};
const emit = (page: Page, event: string, payload: unknown) =>
  page.evaluate(([name, data]) => (window as any).__TAURI_MOCK__.emit(name, data), [event, payload] as const);
const incoming = (page: Page, id: number, content: string, conversationId = "c-alice") =>
  emit(page, "chat-event", {
    type: "message_created",
    conversationId,
    message: { id, conversationId, senderId: "u-alice", senderName: "爱丽丝", msgType: "text", content, createdAt: new Date().toISOString() }
  });
const menu = async (page: Page, text: string, action: string) => {
  await page.locator(".chat-bubble", { hasText: text }).click({ button: "right" });
  await page.locator(".context-menu").getByText(action, { exact: true }).click();
};

test("下雪：新消息提到下雪时播放，历史、其他会话与关闭后都不播放", async ({ page }) => {
  await openAlice(page, `window.__TAURI_MOCK__.chat.messages[1].content = "昨天下雪了";`);
  const snow = page.locator(".chat-snow");
  await expect(page.locator(".chat-bubble", { hasText: "昨天下雪了" })).toBeVisible();
  await incoming(page, 50, "外面下大雪了", "public-lobby");
  await expect(snow).toHaveCount(0);

  await page.getByLabel("消息内容").fill("下雪啦");
  await page.getByLabel("消息内容").press("Enter");
  await expect(snow).toBeVisible();
  // 画布上确实有雪，且不挡住鼠标。
  await expect
    .poll(() =>
      snow.evaluate((canvas: HTMLCanvasElement) => {
        const { data } = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height);
        return data.some((value, index) => index % 4 === 3 && value > 0);
      })
    )
    .toBe(true);
  expect(await snow.evaluate(element => getComputedStyle(element).pointerEvents)).toBe("none");
  // Esc 立即停止。
  await page.keyboard.press("Escape");
  await expect(snow).toHaveCount(0);

  await page.getByRole("button", { name: "聊天设置" }).click();
  await page.getByRole("checkbox", { name: /聊天特效/ }).click();
  await page.getByRole("button", { name: "完成" }).click();
  await incoming(page, 120, "下雪了");
  await expect(page.locator(".chat-bubble", { hasText: "下雪了" }).last()).toBeVisible();
  await expect(snow).toHaveCount(0);
  expect(await page.evaluate(() => localStorage.getItem("chatEffects"))).toBe("0");
});

test("置顶消息：所有人可见，点击定位，可取消；别人的改动即时更新", async ({ page }) => {
  await openAlice(page);
  await menu(page, "周五前把发布清单发我", "置顶");
  const bar = page.locator(".chat-pins");
  await expect(bar).toContainText("爱丽丝：周五前把发布清单发我");
  expect((await invokeCalls(page, "chat_set_pin"))[0].args).toEqual({ conversationId: "c-alice", messageId: 2, pinned: true });

  // 对方又置顶了一条：只有置顶人能取消。
  await page.evaluate(() =>
    (window as any).__TAURI_MOCK__.chat.pins.unshift({
      conversationId: "c-alice", messageId: 1, pinnedBy: "u-alice", pinnedByName: "爱丽丝", pinnedAt: new Date().toISOString()
    })
  );
  await emit(page, "chat-event", { type: "pins_changed", conversationId: "c-alice" });
  await bar.getByRole("button", { name: "共 2 条" }).click();
  await expect(bar.locator("li")).toHaveCount(2);
  await expect(bar.locator("li").first().getByRole("button", { name: "取消置顶" })).toHaveCount(0);
  await bar.locator("li").nth(1).getByTitle("定位到这条消息").click();
  await expect(bar.locator("li")).toHaveCount(0);

  await menu(page, "周五前把发布清单发我", "取消置顶");
  await expect(bar).toContainText("管理员：早上好");
  await expect(bar.getByRole("button")).toHaveCount(1);
});

test("会话置顶：右键置顶后排在最前，收起左栏后也一样", async ({ page }) => {
  await openChat(page);
  const items = page.locator(".chat-item");
  await expect(items.first()).toContainText("爱丽丝");
  await items.filter({ hasText: "公共大厅" }).click({ button: "right" });
  await page.locator(".context-menu").getByText("置顶", { exact: true }).click();
  await expect(items.first()).toContainText("公共大厅");
  await expect(items.first().getByLabel("已置顶")).toBeVisible();
  expect((await invokeCalls(page, "chat_update_conversation"))[0].args).toEqual({ conversationId: "public-lobby", payload: { pinned: true } });
  await items.first().click({ button: "right" });
  await page.locator(".context-menu").getByText("取消置顶", { exact: true }).click();
  await expect(items.first()).toContainText("爱丽丝");
});

test("收藏：从消息菜单收藏，可搜索、筛选、转发、定位与取消", async ({ page }) => {
  await openAlice(page);
  await menu(page, "周五前把发布清单发我", "收藏");
  await expect(page.locator(".chat-toast")).toHaveText("已收藏");
  await menu(page, "早上好", "收藏");

  await page.locator(".chat-item", { hasText: "公共大厅" }).click();
  await page.getByRole("button", { name: "我的收藏" }).click();
  const modal = page.locator(".modal", { hasText: "我的收藏" });
  const items = modal.locator(".chat-fav-item");
  await expect(items).toHaveCount(2);
  await modal.getByLabel("搜索收藏").fill("发布清单");
  await expect(items).toHaveCount(1);
  await modal.getByRole("button", { name: "图片", exact: true }).click();
  await expect(modal.getByText("没有匹配的收藏")).toBeVisible();
  await modal.getByRole("button", { name: "全部" }).click();

  await items.first().getByRole("button", { name: "转发" }).click();
  const forward = page.locator(".modal", { hasText: "转发消息" });
  await forward.locator(".chat-item", { hasText: "公共大厅" }).click();
  await forward.getByRole("button", { name: "转发给 公共大厅" }).click();
  await expect(page.locator(".modal")).toHaveCount(0);
  await expect(page.locator(".chat-bubble", { hasText: "周五前把发布清单发我" })).toBeVisible();

  // 从别的会话定位：切过去并高亮原消息。
  await page.getByRole("button", { name: "我的收藏" }).click();
  await items.filter({ hasText: "发布清单" }).getByRole("button", { name: "定位到原消息" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("爱丽丝");
  await expect(page.locator(".modal")).toHaveCount(0);

  await page.getByRole("button", { name: "我的收藏" }).click();
  await items.first().getByRole("button", { name: "取消收藏" }).click();
  await expect(items).toHaveCount(1);
});

test("收藏的图片按收藏取原图，可以预览", async ({ page }) => {
  await openChat(page);
  await page.evaluate(() => {
    (window as any).__TAURI_MOCK__.chat.favorites.push({
      id: 7, messageId: 999, conversationId: "gone", conversationKind: "group", conversationName: "旧项目组", senderId: "u-bob",
      senderName: "小波", msgType: "image", content: "设计稿.png", messageAt: new Date().toISOString(), favoritedAt: new Date().toISOString(),
      attachment: { name: "设计稿.png", size: 2048, mime: "image/png", sha256: "a".repeat(64), kind: "image", available: true }
    });
  });
  await page.getByRole("button", { name: "我的收藏" }).click();
  const item = page.locator(".chat-fav-item");
  await expect(item.locator("img")).toBeVisible();
  expect((await invokeCalls(page, "chat_file_bytes"))[0].args).toMatchObject({ source: { favoriteId: 7 } });
  await item.getByRole("button", { name: "定位到原消息" }).click();
  await expect(page.locator(".chat-toast")).toHaveText("你已不在这个会话中");
  await item.locator("img").click();
  await expect(page.locator(".image-viewer, .chat-viewer").first()).toBeVisible();
});

test("语音通话：私聊可以呼叫，通话记录点一下重新呼叫，群聊没有入口", async ({ page }) => {
  await openAlice(page);
  await page.getByRole("button", { name: "语音通话", exact: true }).click();
  await expect.poll(async () => (await invokeCalls(page, "call_start")).map(call => call.args)).toEqual([
    { conversationId: "c-alice", peer: { name: "爱丽丝", avatar: null } }
  ]);
  await emit(page, "chat-event", {
    type: "message_created",
    conversationId: "c-alice",
    message: {
      id: 60, conversationId: "c-alice", senderId: "u-alice", senderName: "爱丽丝", msgType: "call", content: "语音通话 未接听",
      createdAt: new Date().toISOString(), call: { result: "missed", durationSeconds: 0 }
    }
  });
  const record = page.locator(".chat-call-record");
  await expect(record).toHaveText("未接听");
  await expect(page.locator(".chat-item", { hasText: "爱丽丝" })).toContainText("[语音通话 未接听]");
  await record.click();
  await expect.poll(async () => (await invokeCalls(page, "call_start")).length).toBe(2);
  await page.locator(".chat-item", { hasText: "公共大厅" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("公共大厅");
  await expect(page.getByRole("button", { name: "语音通话", exact: true })).toHaveCount(0);
});

test("旧服务端没有声明的能力不显示入口", async ({ page }) => {
  await openAlice(page, `window.__TAURI_MOCK__.chat.features = ["chat.hide", "chat.search", "chat.files"];`);
  await expect(page.getByRole("button", { name: "我的收藏" })).toHaveCount(0);
  await expect(page.getByRole("button", { name: "语音通话", exact: true })).toHaveCount(0);
  await page.locator(".chat-bubble", { hasText: "早上好" }).click({ button: "right" });
  await expect(page.locator(".context-menu")).toContainText("转发");
  await expect(page.locator(".context-menu")).not.toContainText("置顶");
  await expect(page.locator(".context-menu")).not.toContainText("收藏");
  expect(await invokeCalls(page, "chat_list_pins")).toHaveLength(0);
});

test("滚动截图：从选区开始，遮罩里只留边框；选区太小时不可用", async ({ page }) => {
  await page.setViewportSize({ width: 1000, height: 600 });
  const info = { index: 0, width: 1500, height: 900, windows: [], insert: true };
  await page.addInitScript({ content: `${MOCK_SOURCE}\nwindow.__SCREENSHOT__ = ${JSON.stringify(info)};` });
  await page.goto("/screenshot.html");
  await expect.poll(async () => (await invokeCalls(page, "screenshot_ready")).length).toBe(1);
  const drag = async (from: [number, number], to: [number, number]) => {
    await page.mouse.move(...from);
    await page.mouse.down();
    await page.mouse.move((from[0] + to[0]) / 2, (from[1] + to[1]) / 2);
    await page.mouse.move(...to);
    await page.mouse.up();
  };
  const button = page.getByRole("button", { name: "滚动截图" });
  await drag([100, 100], [500, 140]);
  await expect(button).toBeDisabled();
  await drag([500, 140], [500, 300]);
  await button.click();
  await expect.poll(async () => (await invokeCalls(page, "screenshot_scroll_start")).map(call => call.args)).toEqual([
    { rect: { x: 150, y: 150, width: 600, height: 300 } }
  ]);
  await expect(page.locator(".shot-layer").first()).toBeHidden();
  await expect(page.locator(".shot-toolbar")).toHaveCount(0);
  await expect(page.locator(".shot-frame.is-scrolling")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await invokeCalls(page, "screenshot_cancel")).length).toBe(1);
});

test("滚动截图面板：显示进度与提示，自动滚动、完成、取消", async ({ page }) => {
  await page.setViewportSize({ width: 220, height: 400 });
  await page.addInitScript({ content: `${MOCK_SOURCE}\nwindow.__SCREENSHOT_SCROLL__ = true;` });
  await page.goto("/screenshot.html");
  const finish = page.getByRole("button", { name: "完成" });
  await expect(finish).toBeDisabled();
  await emit(page, "screenshot-scroll", { rows: 1280, status: "lost", auto: false });
  await expect(page.getByText("已截 1280 像素高")).toBeVisible();
  await expect(page.getByText("滚动太快，请往回滚一点再继续")).toBeVisible();
  expect(await page.locator("canvas").evaluate((canvas: HTMLCanvasElement) => [canvas.width, canvas.height])).toEqual([4, 2]);
  await page.getByRole("button", { name: "自动滚动" }).click();
  expect((await invokeCalls(page, "screenshot_scroll_auto"))[0].args).toEqual({ auto: true });
  await emit(page, "screenshot-scroll", { rows: 2000, status: "running", auto: true });
  await expect(page.getByRole("button", { name: "停止滚动" })).toBeVisible();
  // 内容不超出面板。
  expect(await page.evaluate(() => document.querySelector(".scroll-shot")!.scrollHeight)).toBeLessThanOrEqual(400);
  await finish.click();
  await page.getByRole("button", { name: "取消" }).click();
  expect(await invokeCalls(page, "screenshot_scroll_finish")).toHaveLength(1);
  expect(await invokeCalls(page, "screenshot_cancel")).toHaveLength(1);
});
