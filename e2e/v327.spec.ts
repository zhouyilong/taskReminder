import type { Page } from "@playwright/test";
import { expect, invokeCalls, openStickyNote, test } from "./fixtures";

// v3.2.7：扫码登录、便签集合与便签窗口的优先级 / 加急。

const pushQr = (page: Page, ...items: Array<Record<string, unknown>>) =>
  page.evaluate(list => {
    (window as unknown as { __TAURI_MOCK__: { qr: { queue: unknown[] } } }).__TAURI_MOCK__.qr.queue.push(...list);
  }, items);

const openLogin = async (app: Page) => {
  await app.locator('.titlebar button[title="设置"]').click();
  await app.locator(".mode-card", { hasText: "云端模式" }).click();
  await expect(app.locator(".cloud-auth-card")).toBeVisible();
};

test("扫码登录：显示二维码，手机扫码后提示确认，确认后继续切换云端", async ({ app }) => {
  await openLogin(app);
  const card = app.locator(".cloud-auth-card");
  await card.getByRole("tab", { name: "扫码登录" }).click();
  await expect(card.getByRole("img", { name: "扫码登录二维码" })).toBeVisible();
  await expect(card.locator(".qr-login-title")).toHaveText("用任务提醒手机 App 扫码登录");
  await expect(card.locator(".qr-login-countdown")).toContainText("秒后过期");

  await pushQr(app, { status: "scanned", scannerName: "管理员" });
  await expect(card.locator(".qr-login-title")).toHaveText("已扫码，请在手机上确认");
  await expect(card.locator(".qr-login-detail")).toHaveText("扫码账号：管理员");
  await expect(card.locator(".qr-login-mask.is-scanned")).toBeVisible();

  await pushQr(app, { status: "confirmed", scannerName: "管理员", username: "admin" });
  // 与密码登录相同：登录后进入“切换至云端模式”确认
  await expect(app.locator(".modal-header", { hasText: "切换至云端模式" })).toBeVisible();
  await expect(app.locator(".cloud-auth-card")).toHaveCount(0);
  const polls = await invokeCalls(app, "cloud_qr_login_poll");
  expect(polls.at(-1)!.args).toMatchObject({ sessionId: "qr-1", knownStatus: "scanned" });
});

test("扫码登录：过期后点击二维码刷新，切回账号密码时取消", async ({ app }) => {
  await openLogin(app);
  const card = app.locator(".cloud-auth-card");
  await card.getByRole("tab", { name: "扫码登录" }).click();
  await pushQr(app, { status: "expired" });
  await expect(card.locator(".qr-login-title")).toHaveText("二维码已过期");
  await card.locator(".qr-login-frame").click();
  await expect(card.locator(".qr-login-title")).toHaveText("用任务提醒手机 App 扫码登录");
  expect(await invokeCalls(app, "cloud_qr_login_start")).toHaveLength(2);

  await card.getByRole("tab", { name: "账号密码" }).click();
  await expect(card.locator('input[placeholder="请输入用户名"]')).toBeVisible();
  await expect.poll(async () => (await invokeCalls(app, "cloud_qr_login_cancel")).map(call => call.args.sessionId)).toEqual([
    "qr-2"
  ]);
});

test("便签集合：显示优先级标记，点击标记或右键修改优先级", async ({ todoSticky: page }) => {
  const report = page.locator(".todo-sticky-row", { hasText: "写季度报告" });
  await expect(report.locator(".todo-sticky-priority")).toHaveText("高");
  await expect(page.locator(".todo-sticky-row", { hasText: "预约牙医" }).locator(".todo-sticky-priority")).toHaveText("低");

  await report.locator(".todo-sticky-priority").click();
  const menu = page.locator(".todo-sticky-menu");
  await expect(menu.getByRole("menuitemradio", { name: "高" })).toHaveAttribute("aria-checked", "true");
  await expect(menu.getByRole("menuitem", { name: "复制标题" })).toHaveCount(0);
  await menu.getByRole("menuitemradio", { name: "中" }).click();
  await expect(report.locator(".todo-sticky-priority")).toHaveText("中");

  // 没有优先级的悬停显示按钮
  const ideas = page.locator(".todo-sticky-row", { hasText: "读书笔记" });
  await expect(ideas.locator(".todo-sticky-priority")).toHaveCount(0);
  await ideas.hover();
  await ideas.getByRole("button", { name: "设置优先级：读书笔记" }).click();
  await menu.getByRole("menuitemradio", { name: "高" }).click();
  await expect(ideas.locator(".todo-sticky-priority")).toHaveText("高");

  // 右键菜单同时有优先级与其他操作
  await ideas.click({ button: "right" });
  await expect(menu.getByRole("menuitem", { name: "复制标题" })).toBeVisible();
  await menu.getByRole("menuitemradio", { name: "无" }).click();
  await expect(ideas.locator(".todo-sticky-priority")).toHaveCount(0);

  const calls = await invokeCalls(page, "set_task_priority");
  expect(calls.map(call => call.args)).toEqual([
    { id: "t-report", priority: 2 },
    { id: "t-ideas", priority: 3 },
    { id: "t-ideas", priority: 0 }
  ]);
});

test("便签窗口：标题前显示优先级与加急，可在菜单里修改", async ({ page }) => {
  await openStickyNote(page, "t-report");
  const trigger = page.locator(".paper-note-priority-trigger");
  await expect(trigger.locator(".paper-note-priority-chip")).toHaveText("高");
  await expect(trigger.locator(".paper-note-urgent-chip")).toHaveCount(0);

  await trigger.click();
  const menu = page.locator(".paper-note-priority-menu");
  await menu.getByRole("menuitemradio", { name: "低" }).click();
  await expect(trigger.locator(".paper-note-priority-chip")).toHaveText("低");
  await expect(menu).toHaveCount(0);

  await trigger.click();
  await menu.getByRole("menuitemcheckbox", { name: "加急" }).click();
  await expect(trigger.locator(".paper-note-urgent-chip")).toHaveText("急");
  await expect(menu.getByRole("menuitemcheckbox", { name: "加急" })).toHaveAttribute("aria-checked", "true");

  expect((await invokeCalls(page, "set_task_priority")).map(call => call.args)).toEqual([{ id: "t-report", priority: 1 }]);
  expect((await invokeCalls(page, "set_task_urgent")).map(call => call.args)).toEqual([{ id: "t-report", urgent: true }]);
});

test("便签窗口：没有优先级时显示设置按钮，记事便签不显示", async ({ page }) => {
  await openStickyNote(page, "t-ideas");
  await expect(page.locator(".paper-note-priority-trigger")).toHaveAttribute("aria-label", "设置优先级与加急");
  await page.locator(".paper-note-header").hover();
  await page.getByRole("button", { name: "移出便签集合（转为记事，不再作为待办）" }).click();
  await expect(page.locator(".paper-note-priority")).toHaveCount(0);
});
