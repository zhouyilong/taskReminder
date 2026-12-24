import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.26：聊天、收藏与微盘保存文件的进度与取消。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
const seeded = (seed: Record<string, unknown>) => `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}`;
const MB = 1024 * 1024;
const FILES = `
  const chat = window.__TAURI_MOCK__.chat;
  chat.holdDownloads = true;
  const attach = (id, name, kind, size) => chat.messages.push({
    ...chat.messages[1], id, content: name, msgType: kind,
    attachment: { id: "f-x" + id, name, size, mime: kind === "image" ? "image/png" : "application/zip", kind, sha256: String(id).padEnd(64, "0"), available: true }
  });
  attach(20, "方案.zip", "file", ${48 * MB});
  attach(21, "录像.zip", "file", ${40 * MB});
  attach(22, "现场.png", "image", ${8 * MB});
`;

const openAlice = async (page: Page) => {
  await page.addInitScript({ content: `${seeded({ cloud })}\nlocalStorage.setItem("activeTab", "chat");\n${FILES}` });
  await page.goto("/");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(page.locator(".chat-thread-name")).toHaveText("爱丽丝");
};
const card = (page: Page, name: string) => page.locator(".chat-file", { hasText: name });
const bar = (page: Page) => page.locator(".chat-thread .download-bar");
const menuItem = (page: Page, name: string) => page.locator(".context-menu").getByText(name, { exact: true });
/** 推进最近开始的一个下载。 */
const drive = (page: Page, action: "progress" | "finish" | "fail", value?: number | string) =>
  page.evaluate(
    ([name, arg]) => {
      const { downloads } = (window as any).__TAURI_MOCK__.chat;
      downloads[downloads.length - 1][name as string](arg);
    },
    [action, value] as const
  );

test("保存文件：文件消息与输入框上方显示进度，完成后可打开文件夹", async ({ page }) => {
  await openAlice(page);
  await card(page, "方案.zip").getByRole("button", { name: "保存" }).click();
  await expect(bar(page)).toContainText("0%");
  await drive(page, "progress", 12 * MB);
  await expect(bar(page)).toContainText("方案.zip");
  await expect(bar(page)).toContainText("25%");
  await expect(card(page, "方案.zip")).toContainText("25%");
  await expect(card(page, "方案.zip").getByRole("progressbar")).toHaveAttribute("value", "25");
  // 收完之后在写入磁盘，不再提供取消。
  await drive(page, "progress", 48 * MB);
  await expect(bar(page)).toContainText("正在写入…");
  await expect(bar(page).getByRole("button", { name: "取消" })).toHaveCount(0);
  await drive(page, "finish");
  await expect(bar(page)).toContainText("已保存");
  await card(page, "方案.zip").getByRole("button", { name: "打开文件夹" }).click();
  expect((await invokeCalls(page, "chat_reveal_file")).at(-1)!.args).toEqual({ path: "C:/Users/me/Downloads/方案.zip" });
});

test("右键另存为也有进度，取消后可以重新保存", async ({ page }) => {
  await openAlice(page);
  const save = async () => {
    await page.locator(".chat-bubble", { hasText: "方案.zip" }).click({ button: "right" });
    await menuItem(page, "另存为…").click();
  };
  await save();
  await drive(page, "progress", 24 * MB);
  await expect(bar(page)).toContainText("50%");
  await bar(page).getByRole("button", { name: "取消" }).click();
  await expect(bar(page)).toContainText("已取消");
  await expect(card(page, "方案.zip").getByRole("button", { name: "保存" })).toBeEnabled();
  await expect(card(page, "方案.zip").getByRole("button", { name: "打开文件夹" })).toHaveCount(0);
  const [first] = await invokeCalls(page, "chat_save_file");
  expect((await invokeCalls(page, "chat_cancel_download"))[0].args).toEqual({ downloadId: first.args.downloadId });
  await save();
  await drive(page, "finish");
  await expect(bar(page)).toContainText("已保存");
});

test("同一文件不重复下载，多个文件显示总数，切换会话后进度仍在", async ({ page }) => {
  await openAlice(page);
  const save = async (name: string) => {
    await page.locator(".chat-bubble", { hasText: name }).click({ button: "right" });
    await menuItem(page, "另存为…").click();
  };
  await save("方案.zip");
  await expect(bar(page)).toContainText("方案.zip");
  await save("方案.zip");
  expect(await invokeCalls(page, "chat_save_file")).toHaveLength(1);
  await save("录像.zip");
  await drive(page, "progress", 10 * MB);
  await expect(bar(page)).toContainText("录像.zip");
  await expect(bar(page)).toContainText("共 2 个");
  await page.locator(".chat-item").filter({ hasNotText: "爱丽丝" }).first().click();
  await expect(page.locator(".chat-thread-name")).not.toHaveText("爱丽丝");
  await expect(bar(page)).toContainText("25%");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await expect(card(page, "录像.zip")).toContainText("25%");
});

test("下载失败：提示原因并去掉进度", async ({ page }) => {
  await openAlice(page);
  const messages: string[] = [];
  page.on("dialog", dialog => {
    messages.push(dialog.message());
    void dialog.accept();
  });
  await card(page, "方案.zip").getByRole("button", { name: "保存" }).click();
  await expect(bar(page)).toBeVisible();
  await drive(page, "fail", "下载文件失败：连接中断");
  await expect(bar(page)).toHaveCount(0);
  await expect(card(page, "方案.zip").getByRole("button", { name: "保存" })).toBeEnabled();
  const shown = [...messages, ...(await invokeCalls(page, "plugin:dialog|message")).map(call => JSON.stringify(call.args))];
  expect(shown.join()).toContain("连接中断");
});

test("图片查看器与微盘窗口里保存也有进度", async ({ page }) => {
  await openAlice(page);
  await page.locator(".chat-bubble .chat-image-img").last().click();
  const viewer = page.locator(".image-viewer");
  await viewer.getByRole("button", { name: "另存为" }).click();
  await drive(page, "progress", 2 * MB);
  await expect(viewer.locator(".download-bar")).toContainText("25%");
  await viewer.getByRole("button", { name: "取消" }).click();
  await expect(viewer.locator(".download-bar")).toContainText("已取消");
});

test("微盘独立窗口：另存为显示进度", async ({ page }) => {
  const metadata = { currentWindow: { label: "workbench-drive" }, currentWebview: { label: "workbench-drive", windowLabel: "workbench-drive" } };
  await page.addInitScript({
    content: `${seeded({ cloud })}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};\nwindow.__TAURI_MOCK__.chat.holdDownloads = true;`
  });
  await page.goto("/standalone.html");
  const file = page.locator(".drv-row", { hasText: "." }).first();
  await file.click({ button: "right" });
  await menuItem(page, "另存为…").click();
  await expect(page.locator(".drv-browser .download-bar")).toBeVisible();
  await drive(page, "finish");
  await expect(page.locator(".drv-browser .download-bar")).toContainText("已保存");
});

// “今天”页“需要关注”与今日专注。

const member = { ...cloud, userId: "u-me", username: "zhou", nickname: "周" };
const panel = (page: Page) => page.locator(".attention-panel");
const rows = (page: Page) => panel(page).locator(".attention-row");
const apiPaths = async (page: Page, cmd = "inventory_api") => (await invokeCalls(page, cmd)).map(call => String(call.args.path));
/** 让启动后的等待与合并等待立即到点。 */
const settle = (page: Page) => page.clock.fastForward(6000);

/** 这里只验证物品与阅读；家庭日历的条目见 v3227.spec.ts。 */
const openToday = async (page: Page, seed: Record<string, unknown> = { cloud: member }, script = "") => {
  // 固定在中午，避免 UTC 与本地日期不同。
  await page.clock.install({ time: new Date("2026-12-22T12:00:00") });
  await page.addInitScript({
    content: `${seeded({ family: { entries: [] }, ...seed })}\nif (!sessionStorage.getItem("e2e")) { localStorage.setItem("activeTab", "today"); sessionStorage.setItem("e2e", "1"); }\n${script}`
  });
  await page.goto("/");
  await expect(page.locator(".section-title")).toHaveText("今天");
};
const loaded = async (page: Page) => {
  await expect.poll(async () => (await invokeCalls(page, "inventory_cache_load")).length).toBeGreaterThan(0);
  await settle(page);
  await expect(panel(page)).toBeVisible();
};

test("今天页列出两个应用里要处理的事，超过 5 条收起，角标与条数一致", async ({ page }) => {
  await openToday(page);
  await expect(panel(page)).toHaveCount(0);
  await loaded(page);
  await expect(panel(page).locator(".attention-count")).toHaveText("6");
  await expect(rows(page)).toHaveCount(5);
  await expect(rows(page).nth(0)).toContainText("小张 想为你制定读书计划");
  await expect(rows(page).nth(1)).toContainText("小张 邀请你加入家庭“张家老宅”");
  await expect(rows(page).nth(2)).toContainText("投影仪（借给 小王）");
  await expect(rows(page).nth(3)).toContainText("布洛芬缓释胶囊");
  await expect(rows(page).nth(3).locator(".status-pill")).toHaveText("过期 3 天");
  await expect(rows(page).nth(4)).toContainText("纯牛奶 250ml");
  await panel(page).getByRole("button", { name: "还有 1 条" }).click();
  await expect(rows(page).nth(5)).toContainText("朵朵 · 本月书单");
  // 30 天内到期的护照、已有采购项的抽纸不在这里。
  await expect(panel(page)).not.toContainText("护照");
  await expect(panel(page)).not.toContainText("抽纸");

  await page.locator(".tab-button", { hasText: "工作台" }).click();
  await expect(page.locator(".wb-badge").first()).toBeVisible();
});

test("没有改动时不重复请求明细，收到通知后只补拉那个空间", async ({ page }) => {
  await openToday(page);
  await loaded(page);
  await expect(panel(page).locator(".attention-count")).toHaveText("6");
  const before = await apiPaths(page);
  expect(before.filter(path => path.endsWith("inventory/spaces"))).toHaveLength(1);
  await page.evaluate(() => {
    const { inventory, emit } = (window as any).__TAURI_MOCK__;
    const milk = inventory.db.items.find((item: any) => item.name.startsWith("纯牛奶"));
    const space = inventory.db.spaces.find((item: any) => item.id === milk.spaceId);
    milk.expireDate = null;
    milk.seq = space.seq += 1;
    for (let i = 0; i < 5; i += 1) emit("inventory-changed", { spaceId: space.id, seq: space.seq, kind: "data" });
  });
  await settle(page);
  await expect(panel(page)).not.toContainText("纯牛奶");
  const added = (await apiPaths(page)).slice(before.length);
  expect(added).toHaveLength(1);
  expect(added[0]).toContain("/changes?after=");
});

test("加入待办后不再显示；待办完成而物品没更新时重新出现，不再提供加入", async ({ page }) => {
  await openToday(page);
  await loaded(page);
  const milk = rows(page).filter({ hasText: "纯牛奶" });
  await milk.getByRole("button", { name: "加入待办" }).click();
  await expect(milk).toHaveCount(0);
  await expect(panel(page).getByRole("status")).toContainText("已加入待办");
  const [call] = await invokeCalls(page, "inventory_create_todo");
  expect(call.args).toMatchObject({ kind: "expire", date: "2026-12-25", title: "[物品] 纯牛奶 250ml 到期（2026-12-25）", content: "位置：储藏室 › 货架" });

  await page.evaluate(() => {
    const { inventory, emit } = (window as any).__TAURI_MOCK__;
    inventory.db.doneTodos = [...inventory.db.todos];
    emit("data-updated", null);
  });
  await expect(milk).toHaveCount(1);
  await expect(milk.getByRole("button", { name: "加入待办" })).toHaveCount(0);
});

test("右键不再显示这条，重启后仍然有效", async ({ page }) => {
  await openToday(page);
  await loaded(page);
  await rows(page).filter({ hasText: "布洛芬" }).click({ button: "right" });
  await menuItem(page, "不再显示这条").click();
  await expect(rows(page).filter({ hasText: "布洛芬" })).toHaveCount(0);
  await expect(panel(page).locator(".attention-count")).toHaveText("5");
  await page.reload();
  await loaded(page);
  await expect(panel(page).locator(".attention-count")).toHaveText("5");
  await expect(panel(page)).not.toContainText("布洛芬");
});

test("点击打开应用的对应位置：物品为独立窗口，阅读在工作台内切到那位读者", async ({ page }) => {
  await openToday(page);
  await loaded(page);
  await rows(page).filter({ hasText: "布洛芬" }).locator(".attention-main").click();
  const [call] = await invokeCalls(page, "open_standalone");
  expect(call.args).toMatchObject({ appKey: "inventory", target: { app: "inventory", view: "reminders", itemId: expect.any(String), spaceId: expect.any(String) } });

  await panel(page).getByRole("button", { name: "还有 1 条" }).click();
  await rows(page).filter({ hasText: "朵朵" }).locator(".attention-main").click();
  await expect(page.locator(".section-title").first()).toBeVisible();
  await expect(page.locator(".wb-app-host")).toContainText("本月书单");
});

test("物品管理窗口按带入的位置打开；有弹窗时收到新的位置不切换", async ({ page }) => {
  await page.addInitScript({
    content: `${seeded({ cloud: member })}
      const db = window.__TAURI_MOCK__.inventory.db;
      const milk = db.items.find(item => item.name.startsWith("纯牛奶"));
      window.__WORKBENCH_TARGET__ = { app: "inventory", spaceId: milk.spaceId, view: "reminders", itemId: milk.id };`
  });
  await page.addInitScript(() => {
    const internals = (window as any).__TAURI_INTERNALS__;
    internals.metadata.currentWindow.label = "workbench-inventory";
    internals.metadata.currentWebview.label = "workbench-inventory";
  });
  await page.goto("/standalone.html");
  await expect(page.locator(".inv-nav-item.is-active")).toContainText("提醒");
  await expect(page.locator(".inv-detail")).toContainText("纯牛奶");

  const jump = (view: string) =>
    page.evaluate(name => {
      const { inventory, emit } = (window as any).__TAURI_MOCK__;
      const personal = inventory.db.spaces.find((space: any) => space.kind === "personal");
      emit("workbench-open-target", { app: "inventory", spaceId: personal.id, view: name });
    }, view);
  await page.locator(".inv-nav-item", { hasText: "全部物品" }).click();
  await page.getByRole("button", { name: "添加物品" }).first().click();
  await expect(page.locator(".modal")).toBeVisible();
  await jump("purchases");
  await expect(page.locator(".modal")).toBeVisible();
  await expect(page.locator(".inv-nav-item.is-active")).toContainText("全部物品");
  await page.locator(".modal").getByRole("button", { name: "取消" }).click();
  await expect(page.locator(".modal")).toHaveCount(0);
  await jump("purchases");
  await expect(page.locator(".inv-nav-item.is-active")).toContainText("采购");
});

test("离线时显示上次的内容并注明同步时间", async ({ page }) => {
  await openToday(page);
  await loaded(page);
  await expect(panel(page).locator(".attention-count")).toHaveText("6");
  await page.evaluate(() => {
    const { inventory, emit } = (window as any).__TAURI_MOCK__;
    inventory.db.offline = true;
    emit("inventory-changed", null);
  });
  await settle(page);
  await expect(panel(page).locator(".attention-meta")).toContainText("离线，显示");
  await expect(rows(page)).toHaveCount(5);
});

test("工作台设置关掉后不再显示也不再请求，恢复默认后重新出现", async ({ page }) => {
  await openToday(page);
  await loaded(page);
  await page.locator(".tab-button", { hasText: "工作台" }).click();
  await page.getByRole("button", { name: "工作台设置" }).click();
  const toggle = page.locator(".wbs-app", { hasText: "物品管理" }).getByRole("checkbox");
  await expect(toggle).toBeChecked();
  await toggle.uncheck();
  await page.locator(".wbs-foot").getByRole("button", { name: "完成" }).click();
  await page.locator(".tab-button", { hasText: "今天" }).click();
  await expect(panel(page).locator(".attention-count")).toHaveText("2");
  await expect(panel(page)).not.toContainText("布洛芬");
  const before = (await apiPaths(page)).length;
  await page.evaluate(() => (window as any).__TAURI_MOCK__.emit("inventory-changed", null));
  await settle(page);
  expect((await apiPaths(page)).length).toBe(before);

  await page.locator(".tab-button", { hasText: "工作台" }).click();
  await page.getByRole("button", { name: "工作台设置" }).click();
  await page.locator(".wbs-foot").getByRole("button", { name: "恢复默认" }).click();
  await expect(toggle).toBeChecked();
  await page.locator(".wbs-foot").getByRole("button", { name: "完成" }).click();
  await page.locator(".tab-button", { hasText: "今天" }).click();
  await expect(panel(page)).toContainText("布洛芬");
});

test("本地模式没有需要关注；今天有专注记录时显示今日专注", async ({ page }) => {
  await openToday(page, {
    timeSessions: [
      { id: "s1", taskId: null, description: "写方案", kind: "POMODORO", startedAt: "2026-12-22T09:00:00", endedAt: "2026-12-22T09:25:00", durationSeconds: 1500, completed: true }
    ]
  });
  const tile = page.locator(".stat-tile", { hasText: "今日专注" });
  await expect(tile).toContainText("25");
  await settle(page);
  await expect(panel(page)).toHaveCount(0);
  expect(await invokeCalls(page, "inventory_status")).toHaveLength(0);
  await tile.click();
  await expect(page.locator(".section-title")).toHaveText("专注");
});
