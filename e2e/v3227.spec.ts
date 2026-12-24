import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// v3.2.27：家庭日历应用（独立窗口）、家庭提醒弹窗，以及主窗口、便签与本地接口里的家庭内容。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");
const SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};
// 周三：看牙在当天，游泳课每周三，倒垃圾每天。
const NOW = new Date("2027-01-06T10:00:00+08:00");
const label = "workbench-family";
const metadata = { currentWindow: { label }, currentWebview: { label, windowLabel: label } };

const openFamily = async (page: Page, seed: Record<string, unknown> = {}) => {
  await page.clock.setFixedTime(NOW);
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ ...SEED, ...seed })};\n${MOCK_SOURCE}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(metadata)};`
  });
  await page.goto("/standalone.html");
};
type FamilyMock = { __TAURI_MOCK__: { family: { db: { offline: boolean; entries: Array<{ id: string; title: string }> }; changed: () => void } } };
const requests = async (page: Page, method: string) => (await invokeCalls(page, "family_api")).map(call => call.args as { method: string; path: string; body: Record<string, unknown> }).filter(args => args.method === method);
const cell = (page: Page, day: string) => page.locator(`[data-drop-day="${day}"]`);
const pill = (page: Page, day: string, title: string) => cell(page, day).locator(".fam-pill", { hasText: title });

test("快速添加识别日期、时间与家人", async ({ page }) => {
  await openFamily(page);
  await page.getByLabel(/快速添加/).fill("周六下午3点到5点 妈妈带小明看电影");
  await expect(page.locator(".fam-quick-hint")).toContainText("15:00–17:00");
  await page.keyboard.press("Enter");
  await expect(page.locator(".fam-toast")).toContainText("已添加日程");
  const [{ body }] = await requests(page, "POST");
  expect(body).toMatchObject({ kind: "event", title: "妈妈带小明看电影", startDate: "2027-01-09", startTime: "15:00", endTime: "17:00", people: ["p-mom", "p-kid"], reminders: [30] });
  await expect(pill(page, "2027-01-09", "看电影")).toBeVisible();
});

test("重复内容：改一次只影响这一次；删除这次及以后可以撤销", async ({ page }) => {
  await openFamily(page);
  await pill(page, "2027-01-13", "游泳课").dblclick();
  await expect(page.getByText("这一次会变成单独的一条")).toBeVisible();
  await page.getByLabel("标题").fill("游泳考试");
  await page.getByRole("button", { name: "保存" }).click();
  await expect(pill(page, "2027-01-13", "游泳考试")).toBeVisible();
  await expect(pill(page, "2027-01-20", "游泳课")).toBeVisible();
  expect((await requests(page, "POST"))[0].path).toContain("/split");

  await pill(page, "2027-01-20", "游泳课").click({ button: "right" });
  await page.locator(".context-menu").getByRole("button", { name: "删除" }).click();
  await page.getByRole("button", { name: /这次及以后/ }).click();
  await expect(pill(page, "2027-01-20", "游泳课")).toHaveCount(0);
  await expect(pill(page, "2027-01-06", "游泳课")).toHaveCount(1);
  await page.getByRole("button", { name: "撤销" }).click();
  await expect(pill(page, "2027-01-20", "游泳课")).toBeVisible();
});

test("拖到另一天改期，时间不变；周视图拖到另一个时段改时间", async ({ page }) => {
  await openFamily(page);
  await page.setViewportSize({ width: 1200, height: 900 });
  const drag = async (day: string, title: string, target: string) => {
    const from = (await pill(page, day, title).boundingBox())!;
    const to = (await cell(page, target).boundingBox())!;
    await page.mouse.move(from.x + 20, from.y + 8);
    await page.mouse.down();
    await page.mouse.move(to.x + 30, to.y + 30, { steps: 6 });
    await expect(page.locator(".fam-drag")).toBeVisible();
    await page.mouse.up();
  };
  await drag("2027-01-06", "带小明看牙", "2027-01-08");
  await expect(pill(page, "2027-01-08", "带小明看牙")).toBeVisible();
  const [{ body }] = await requests(page, "PATCH");
  expect(body).toMatchObject({ startDate: "2027-01-08" });
  expect(body).not.toHaveProperty("startTime", null);

  await page.getByRole("tab", { name: "周", exact: true }).click();
  await drag("2027-01-08|15", "带小明看牙", "2027-01-07|13");
  await expect(pill(page, "2027-01-07|13", "13:00")).toBeVisible();
});

test("待办：完成与取消，家人的改动实时出现", async ({ page }) => {
  await openFamily(page);
  await page.getByRole("button", { name: /^待办/ }).first().click();
  await page.getByRole("checkbox", { name: "完成：装书架", exact: true }).click();
  await expect(page.getByRole("checkbox", { name: "取消完成：装书架" })).toBeChecked();
  // 完成后这一行移到另一组、名称也变了，不能用 uncheck()（它会再按原名称核对）。
  await page.getByRole("checkbox", { name: "取消完成：装书架" }).click();
  await expect(page.getByRole("checkbox", { name: "完成：装书架", exact: true })).not.toBeChecked();
  await page.evaluate(() => {
    const { family } = (window as unknown as FamilyMock).__TAURI_MOCK__;
    family.db.entries.find(entry => entry.id === "e-shelf")!.title = "装新书架";
    family.changed();
  });
  await expect(page.getByText("装新书架")).toBeVisible();
});

test("离线时可以看、不能改", async ({ page }) => {
  await openFamily(page, { family: { offline: true } });
  await expect(page.locator(".fam-offline")).toBeVisible();
  await expect(pill(page, "2027-01-06", "带小明看牙")).toBeVisible();
  await expect(page.getByRole("button", { name: "新建" })).toBeDisabled();
});

test("没有家庭、旧服务端与本地模式都有说明", async ({ page }) => {
  await openFamily(page, { family: { empty: true } });
  await expect(page.getByRole("button", { name: "创建家庭" })).toBeVisible();
  await openFamily(page, { family: { supported: false } });
  await expect(page.getByText("当前服务端不支持家庭日历")).toBeVisible();
  await openFamily(page, { settings: { appMode: "local" }, cloud: { mode: "local", state: "local", loggedIn: false } });
  await expect(page.getByText("家庭日历需要云端模式")).toBeVisible();
});

// ---------- 提醒弹窗 ----------

const POPUP = { width: 340, height: 154 };
const reminder = (kind: "event" | "todo", extra: Record<string, unknown> = {}) => ({
  recordId: "rec-1",
  reminderId: "e-power",
  reminderType: "FAMILY",
  description: kind === "event" ? "带小明去口腔医院看牙并且顺路把上次落下的病历和医保卡取回来" : "交电费",
  snoozeMinutes: 10,
  scheduledTime: null,
  sound: false,
  family: { spaceId: "space-family", spaceName: "我家", kind, entryId: "e-power", occurrence: "once", startsAt: kind === "event" ? "2027-01-06T15:00" : "2027-01-06", location: kind === "event" ? "口腔医院三楼儿童牙科" : "" },
  ...extra
});
const openPopup = async (page: Page, item: unknown, offline = false) => {
  await page.setViewportSize(POPUP);
  await page.clock.setFixedTime(NOW);
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ ...SEED, notificationQueue: [item], family: { offline } })};\n${MOCK_SOURCE}` });
  await page.goto("/notification.html");
  await expect(page.locator(".notification-window")).toBeVisible();
};
/** 每个控件都完整显示在窗口里，互不重叠。 */
const expectFits = async (page: Page) => {
  const boxes = await page.locator(".notification-header, .notification-body, .notification-family, .notification-meta, .notification-actions").evaluateAll(items =>
    items.map(item => {
      const { top, bottom, right } = item.getBoundingClientRect();
      return { top, bottom, right };
    })
  );
  boxes.forEach((box, index) => {
    expect(box.bottom).toBeLessThanOrEqual(POPUP.height);
    expect(box.right).toBeLessThanOrEqual(POPUP.width);
    if (index) expect(box.top).toBeGreaterThanOrEqual(boxes[index - 1].bottom - 1);
  });
};

test("家庭日程的弹窗：写明时间、地点与家庭，没有“完成”", async ({ page }) => {
  await openPopup(page, reminder("event"));
  const card = page.locator(".notification-window");
  await expect(card.locator(".notification-title")).toContainText("家庭日程");
  await expect(card.locator(".notification-title")).toContainText("我家");
  await expect(card.locator(".notification-family")).toHaveText("今天 15:00 · 口腔医院三楼儿童牙科");
  await expect(card.getByRole("button", { name: "完成" })).toHaveCount(0);
  await expectFits(page);
  await card.getByRole("button", { name: "稍后提醒" }).click();
  await card.getByRole("button", { name: "15 分钟" }).click();
  const [call] = await invokeCalls(page, "snooze_notification");
  expect(call.args).toMatchObject({ payload: { reminderType: "FAMILY", minutes: 15 } });
});

test("家庭待办的弹窗：连不上时提示并保留，联网后可以完成", async ({ page }) => {
  await openPopup(page, reminder("todo", { scheduledTime: "2027-01-05T09:00:00" }), true);
  const card = page.locator(".notification-window");
  await expect(card.locator(".notification-title")).toContainText("家庭待办");
  await expect(card.locator(".notification-family")).toHaveText("今天 · 我家");
  await card.getByRole("button", { name: "完成" }).click();
  await expect(card.getByRole("alert")).toContainText("连不上服务器");
  await expectFits(page);
  await page.evaluate(() => ((window as unknown as FamilyMock).__TAURI_MOCK__.family.db.offline = false));
  await card.getByRole("button", { name: "完成" }).click();
  await expect(card).toHaveCount(0);
});

/** 打开其他窗口（主窗口、便签集合、家庭便签），标签与数据可指定。 */
const openWindow = async (page: Page, options: { path?: string; label?: string; tab?: string; seed?: Record<string, unknown> }) => {
  const { path = "/", label = "main", tab, seed = {} } = options;
  const meta = { currentWindow: { label }, currentWebview: { label, windowLabel: label } };
  await page.clock.install({ time: NOW });
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ ...SEED, ...seed })};\n${MOCK_SOURCE}\nwindow.__TAURI_INTERNALS__.metadata = ${JSON.stringify(meta)};${tab ? `localStorage.setItem("activeTab", "${tab}");` : ""}`
  });
  await page.goto(path);
};
/** 模拟别人改了一条内容。 */
const editByOthers = (page: Page, id: string, patch: Record<string, unknown>) =>
  page.evaluate(
    ([entryId, changes]) => {
      const { family } = (window as unknown as { __TAURI_MOCK__: { family: { db: { entries: Array<Record<string, unknown>> }; changed: () => void } } }).__TAURI_MOCK__;
      const entry = family.db.entries.find(item => item.id === entryId)!;
      Object.assign(entry, changes, { updatedBy: "p-mom" }, "note" in changes ? { noteRev: (entry.noteRev as number) + 1 } : {});
      family.changed();
    },
    [id, patch] as [string, Record<string, unknown>]
  );
const setOffline = (page: Page, offline: boolean) =>
  page.evaluate(value => {
    const { family } = (window as unknown as FamilyMock).__TAURI_MOCK__;
    family.db.offline = value;
    family.changed();
  }, offline);

test("主日历叠加家庭内容：可以隐藏，待办可以勾掉", async ({ page }) => {
  await openWindow(page, { tab: "calendar" });
  const pills = page.locator(".calendar-pill.is-family");
  await expect(pills.filter({ hasText: "带小明看牙" })).toHaveCount(1);
  await expect(pills.filter({ hasText: "去外婆家" }).first()).toBeVisible();
  const row = page.locator(".calendar-day-item", { hasText: "倒垃圾" });
  await row.getByRole("checkbox").click();
  await expect(row.getByRole("checkbox")).toBeChecked();
  expect((await requests(page, "POST"))[0]).toMatchObject({ path: "family/spaces/space-family/entries/e-trash/complete", body: { occurrence: "2027-01-06", done: true } });
  await page.getByRole("button", { name: "隐藏家庭" }).click();
  await expect(pills).toHaveCount(0);
  await expect(page.getByRole("button", { name: "显示家庭" })).toBeVisible();
  expect(await page.evaluate(() => localStorage.getItem("calendarFamily"))).toBe("0");
});

test("今天页：只列与我有关的，勾掉待办，点开到家庭日历", async ({ page }) => {
  await openWindow(page, { tab: "today" });
  const trash = page.locator(".timeline-body", { hasText: "倒垃圾" });
  await expect(trash.locator(".timeline-note.is-family")).toHaveText("全家");
  // 看牙只选了妈妈和小明，不提醒我。
  await expect(page.locator(".timeline-body", { hasText: "带小明看牙" })).toHaveCount(0);
  await trash.getByRole("checkbox").click();
  await expect(trash.getByRole("checkbox")).toBeChecked();
  await trash.dblclick();
  await expect.poll(async () => (await invokeCalls(page, "open_standalone")).at(-1)?.args).toMatchObject({ appKey: "family", target: { app: "family", date: "2027-01-06", entryId: "e-trash", occurrence: "2027-01-06" } });
});

test("需要关注：列出逾期的家庭待办，忽略后不再出现", async ({ page }) => {
  await openWindow(page, { tab: "today" });
  const row = page.locator(".attention-row", { hasText: "交电费" });
  await expect(row).toBeVisible();
  await row.click({ button: "right" });
  await page.locator(".context-menu").getByRole("button", { name: "不再显示这条" }).click();
  await expect(row).toHaveCount(0);
});

test("便签集合：家庭待办单独一组，勾掉、打开便签、隐藏与恢复", async ({ page }) => {
  await openWindow(page, { path: "/sticky-todo-list.html", label: "sticky-todo-list", seed: { todoSticky: { open: true } } });
  const rows = page.locator(".todo-sticky-row.is-family");
  await expect(rows.locator(".todo-sticky-text")).toHaveText(["交电费", "倒垃圾", "装书架"]);
  await expect(page.locator(".todo-sticky-group")).toContainText("3 项");

  // 勾掉后稍等才提交，期间再点一次撤销。
  const power = rows.filter({ hasText: "交电费" });
  await power.getByRole("checkbox").click();
  await power.getByRole("checkbox").click();
  await page.clock.runFor(1500);
  expect(await requests(page, "POST")).toHaveLength(0);
  await power.getByRole("checkbox").click();
  await page.clock.runFor(1500);
  await expect(rows).toHaveCount(2);
  expect((await requests(page, "POST"))[0].body).toEqual({ occurrence: "once", done: true });

  await rows.filter({ hasText: "装书架" }).dblclick();
  expect((await invokeCalls(page, "open_family_sticky"))[0].args).toEqual({ entryId: "e-shelf", besideWindow: "sticky-todo-list" });

  // 离线时能看不能勾。
  await setOffline(page, true);
  await expect(rows.first().getByRole("checkbox")).toBeDisabled();

  await page.getByRole("button", { name: /家庭/ }).first().click();
  await expect(rows).toHaveCount(0);
  await page.locator(".todo-sticky-group").click({ button: "right" });
  await page.getByRole("menuitem", { name: "隐藏家庭待办" }).click();
  await expect(page.locator(".todo-sticky-group")).toHaveCount(0);
  expect((await invokeCalls(page, "set_todo_sticky_family"))[0].args).toEqual({ visible: false });
});

test("便签集合：只有家庭待办、自己的一条都没有时，两边都看得清", async ({ page }) => {
  await openWindow(page, { path: "/sticky-todo-list.html", label: "sticky-todo-list", seed: { withDefaults: false, todoSticky: { open: true } } });
  await expect(page.locator(".todo-sticky-row.is-family")).toHaveCount(3);
  await expect(page.locator(".todo-sticky-count").first()).toHaveText("没有待办");
});

const openNote = (page: Page, id = "e-power") => openWindow(page, { path: "/sticky-family.html", label: `sticky-family-${id}` });

test("家庭便签：改标题与备注自动保存，别人的改动直接显示", async ({ page }) => {
  await openNote(page);
  const editor = page.locator(".ProseMirror");
  await expect(editor).toContainText("户号在冰箱上");
  await expect(page.locator(".family-sticky-info")).toContainText("我家 · 我 · 昨天");
  await editByOthers(page, "e-power", { note: "妈妈写的" });
  await expect(editor).toContainText("妈妈写的");
  await expect(page.getByRole("alert")).toHaveCount(0);

  await editor.click();
  await page.keyboard.press("End");
  await page.keyboard.type("，我补一句");
  await page.getByPlaceholder("标题").fill("交这个月电费");
  await page.clock.runFor(6000);
  await expect.poll(async () => (await requests(page, "PATCH")).length).toBe(1);
  const { body } = (await requests(page, "PATCH"))[0];
  // 末尾的换行由服务端去掉。
  expect({ ...body, note: String(body.note).trimEnd() }).toEqual({ title: "交这个月电费", note: "妈妈写的，我补一句", noteRev: 1 });
  await expect(page.locator(".paper-note-save-hint")).toHaveText("已保存");
});

test("家庭便签：备注冲突时让我选，用对方的之前先复制我的", async ({ page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await openNote(page);
  const editor = page.locator(".ProseMirror");
  await editor.click();
  await page.keyboard.press("End");
  await page.keyboard.type("，我写的");
  await page.clock.runFor(300);
  await editByOthers(page, "e-power", { note: "妈妈改的" });
  const alert = page.getByRole("alert");
  await expect(alert).toContainText("妈妈 刚改过备注");
  await expect(editor).toContainText("我写的");
  // 选之前不会覆盖对方的。
  await page.clock.runFor(6000);
  expect(await requests(page, "PATCH")).toHaveLength(0);
  await page.getByRole("button", { name: /用对方的/ }).click();
  await expect(alert).toHaveCount(0);
  await expect(editor).toHaveText("妈妈改的");
  expect(await page.evaluate(() => navigator.clipboard.readText())).toContain("我写的");

  await page.keyboard.press("End");
  await editor.click();
  await page.keyboard.type("我再写");
  await page.clock.runFor(300);
  await editByOthers(page, "e-power", { note: "妈妈又改了" });
  await page.getByRole("button", { name: "用我的" }).click();
  await expect(alert).toHaveCount(0);
  const last = (await requests(page, "PATCH")).at(-1)!.body;
  expect(last).toMatchObject({ noteRev: 2 });
  expect(last.note).toContain("我再写");
});

test("家庭便签：离线只读，做完或被删除后自动关闭，没保存的文字先保留", async ({ page }) => {
  await openNote(page);
  await setOffline(page, true);
  await expect(page.locator(".paper-note-save-hint")).toHaveText("离线，只能查看");
  await expect(page.getByTitle("离线时不能完成")).toBeDisabled();
  await setOffline(page, false);
  await expect(page.locator(".paper-note-save-hint")).toHaveText("");

  const editor = page.locator(".ProseMirror");
  await editor.click();
  await page.keyboard.type("还没保存");
  await page.clock.runFor(300);
  await editByOthers(page, "e-power", { deletedAt: "2027-01-06T02:00:00.000Z" });
  await expect(page.getByRole("alert")).toContainText("已被删除");
  expect(await invokeCalls(page, "close_family_sticky")).toHaveLength(0);
  await page.getByRole("button", { name: "直接关闭" }).click();
  await expect.poll(async () => (await invokeCalls(page, "close_family_sticky")).length).toBe(1);
});

test("家庭便签：完成这一次后关闭，颜色与锚定只存本机", async ({ page }) => {
  await openNote(page, "e-trash");
  await page.getByTitle(/锚定便签/).click();
  await page.getByTitle(/便签颜色/).click();
  await page.getByTitle("蓝色").click();
  expect((await invokeCalls(page, "set_family_sticky_pinned"))[0].args).toEqual({ entryId: "e-trash", pinned: true });
  expect((await invokeCalls(page, "set_family_sticky_color"))[0].args).toEqual({ entryId: "e-trash", color: "blue" });
  await expect(page.locator("html")).toHaveClass(/sticky-color-blue/);
  await page.getByTitle("完成这一次并关闭").click();
  await expect.poll(async () => (await invokeCalls(page, "close_family_sticky")).length).toBeGreaterThan(0);
  expect((await requests(page, "POST"))[0].body).toEqual({ occurrence: "2027-01-06", done: true });
});

test("“便签”页：家庭便签有标记，不能删除，可以恢复便签集合里的家庭待办", async ({ page }) => {
  await openWindow(page, { tab: "stickies", seed: { todoSticky: { hideFamily: true } } });
  const row = page.locator("tr.table-row", { hasText: "交电费" });
  await expect(row).toContainText("家庭");
  await expect(row).toContainText("户号在冰箱上");
  await row.click({ button: "right" });
  const menu = page.locator(".context-menu");
  await expect(menu.getByRole("button")).toHaveText(["打开", "标记完成", "在家庭日历中查看"]);
  await menu.getByRole("button", { name: "打开" }).click();
  await expect(row).toContainText("显示中");
  await row.getByRole("button", { name: "关闭" }).click();
  await expect(row).toContainText("已关闭");
  await page.getByRole("radio", { name: "记事" }).click();
  await expect(row).toHaveCount(0);
  await page.getByRole("button", { name: "显示家庭待办" }).click();
  await expect(page.getByRole("button", { name: "显示家庭待办" })).toHaveCount(0);
  expect((await invokeCalls(page, "set_todo_sticky_family"))[0].args).toEqual({ visible: true });
});

test("便签里“在家庭日历中查看”由主窗口打开；用标签打开时显示主窗口", async ({ page }) => {
  await openWindow(page, { tab: "today" });
  await expect(page.locator(".section-title")).toHaveText("今天");
  const request = () =>
    page.evaluate(() => {
      const { emit } = (window as unknown as { __TAURI_MOCK__: { emit: (event: string, payload: unknown) => void } }).__TAURI_MOCK__;
      emit("family-open-target", { app: "family", page: "todos", entryId: "e-power" });
    });
  await request();
  await expect.poll(async () => (await invokeCalls(page, "open_standalone")).at(-1)?.args).toMatchObject({ appKey: "family", target: { entryId: "e-power" } });
  expect(await invokeCalls(page, "show_main_window")).toHaveLength(0);

  await page.evaluate(() => localStorage.setItem("workbench.openModes", JSON.stringify({ family: "tab" })));
  await page.reload();
  await expect(page.locator(".section-title")).toHaveText("今天");
  await request();
  await expect.poll(async () => (await invokeCalls(page, "show_main_window")).length).toBe(1);
  await expect(page.getByLabel("标题", { exact: true })).toHaveValue("交电费");
});

test("设置：开放家庭日历给 AI 前先确认", async ({ page }) => {
  await openWindow(page, { tab: "today" });
  await page.getByRole("button", { name: "设置", exact: true }).click();
  await page.getByRole("tab", { name: "AI 与本地接口" }).click();
  const section = page.locator("#local-api-settings");
  await section.getByText("启用本地接口").click();
  await expect(section).toContainText("AI 不能访问家庭日历");
  await section.getByRole("radio", { name: "家庭日历：所在的全部家庭" }).click();
  const confirm = page.locator(".modal", { hasText: "允许 AI 访问家庭日历" });
  await expect(confirm).toContainText("经本地 AI");
  await confirm.getByRole("button", { name: "取消" }).click();
  await expect(section.getByRole("radio", { name: "家庭日历：不允许" })).toBeChecked();
  await section.getByRole("radio", { name: "家庭日历：所在的全部家庭" }).click();
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(section).toContainText("可以查看全家的日程与待办");
  expect((await invokeCalls(page, "save_local_api_config")).at(-1)!.args.config).toMatchObject({ familyScope: "all", readingScope: "none" });
});
