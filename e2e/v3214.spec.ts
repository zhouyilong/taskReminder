import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, test } from "./fixtures";

// 断言的是非 Mac 的快捷键文案。
test.use({ mockPlatform: "Linux x86_64" });

// v3.2.14：聊天复制原图、呼出聊天快捷键、工作台搜索框对齐、子应用“阅读成长”。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const CLOUD_SEED = {
  withDefaults: true,
  settings: { appMode: "cloud", cloudUserId: "u-me", cloudUsername: "zhou", cloudNickname: "周" },
  cloud: { mode: "cloud", state: "connected", loggedIn: true, userId: "u-me", username: "zhou", nickname: "周", role: "user" }
};

const boot = async (page: Page, seed: Record<string, unknown> | null, tab: string, openModes?: Record<string, string>) => {
  const content = seed ? `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` : MOCK_SOURCE;
  await page.addInitScript({ content });
  await page.addInitScript(
    ([activeTab, modes]) => {
      try {
        localStorage.setItem("activeTab", activeTab);
        if (modes) localStorage.setItem("workbench.openModes", modes);
      } catch {
        // 忽略
      }
    },
    [tab, openModes ? JSON.stringify(openModes) : ""] as const
  );
  await page.goto("/");
};

const openReading = async (page: Page, seed: Record<string, unknown> | null = CLOUD_SEED) => {
  await boot(page, seed, "workbench");
  const view = page.locator(".workbench");
  await view.locator(".wb-fav-tile", { hasText: "阅读成长" }).click();
  return view;
};

type ApiCall = { method: string; path: string; body: Record<string, unknown> | null };
const readingCalls = async (page: Page, method: string, pathPart: string) =>
  (await invokeCalls(page, "reading_api"))
    .map(call => call.args as unknown as ApiCall)
    .filter(call => call.method === method && call.path.includes(pathPart));

test("聊天：右键图片与图片查看器都能复制原图", async ({ page }) => {
  const cloud = { mode: "cloud", state: "connected", loggedIn: true, userId: "u-admin", username: "admin", nickname: "管理员" };
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ cloud })};\n${MOCK_SOURCE}\nlocalStorage.setItem("activeTab", "chat");` });
  await page.goto("/");
  await page.locator(".chat-item", { hasText: "爱丽丝" }).click();
  await page.evaluate(() => {
    (window as any).__TAURI_MOCK__.chat.pickFiles = [{ path: "C:/files/图.png", name: "图.png", size: 1024 }];
  });
  await page.getByRole("button", { name: "添加图片" }).click();
  await page.getByLabel("消息内容").press("Enter");
  const image = page.locator(".chat-image-img:not(.is-pending)").last();
  await expect(image).toBeVisible();

  await image.click({ button: "right" });
  await page.locator(".context-menu").getByText("复制图片").click();
  await expect(page.locator(".chat-toast")).toHaveText("已复制图片");
  const calls = await invokeCalls(page, "chat_copy_image");
  expect(calls).toHaveLength(1);
  expect(calls[0].args).toMatchObject({ source: { conversationId: "c-alice" } });
  expect(String(calls[0].args.sha256)).toHaveLength(64);

  await image.click();
  const dialog = page.getByRole("dialog", { name: "查看图片" });
  await dialog.getByRole("button", { name: "复制图片" }).click();
  await expect(dialog.getByRole("button", { name: "已复制" })).toBeVisible();
  expect(await invokeCalls(page, "chat_copy_image")).toHaveLength(2);
});

test("设置：可修改与清除呼出聊天的快捷键", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "应用设置" }) });
  await modal.getByRole("tab", { name: "快捷键" }).click();
  const row = modal.locator(".form-row", { hasText: "呼出聊天" });
  await expect(row.locator("input")).toHaveValue(/Alt \+ C/);
  await row.locator("input").focus();
  await row.locator("input").press("Control+Alt+M");
  await expect(row.locator("input")).toHaveValue(/Alt \+ M/);
  await modal.getByRole("button", { name: "确认" }).click();
  let saved = (await invokeCalls(app, "save_settings")).at(-1)!.args.settings as { chatShortcut: string };
  expect(saved.chatShortcut).toBe("CommandOrControl+Alt+M");

  await app.getByRole("button", { name: "设置", exact: true }).click();
  await row.getByRole("button", { name: "清除" }).click();
  await expect(row.locator("input")).toHaveValue("未设置");
  await modal.getByRole("button", { name: "确认" }).click();
  saved = (await invokeCalls(app, "save_settings")).at(-1)!.args.settings as { chatShortcut: string };
  expect(saved.chatShortcut).toBe("");
});

test("快捷键呼出聊天时主窗口已在前面：切到聊天页，再按一次隐藏", async ({ page }) => {
  await boot(page, CLOUD_SEED, "tasks");
  await expect(page.locator(".section-title").first()).toBeVisible();
  await page.evaluate(() => (window as any).__TAURI_MOCK__.emit("chat-shortcut", null));
  await expect(page.locator(".chat-view, .chat-layout").first()).toBeVisible();
  await page.evaluate(() => (window as any).__TAURI_MOCK__.emit("chat-shortcut", null));
  await expect.poll(async () => (await invokeCalls(page, "plugin:window|hide")).length).toBeGreaterThan(0);
});

test("工作台：搜索框与“管理常用”按钮同高、垂直居中对齐", async ({ page }) => {
  await boot(page, null, "workbench");
  const search = page.locator(".wb-search .input");
  const button = page.getByRole("button", { name: "管理常用" });
  await expect(search).toBeVisible();
  for (const width of [1200, 900]) {
    await page.setViewportSize({ width, height: 760 });
    const a = (await search.boundingBox())!;
    const b = (await button.boundingBox())!;
    if (width > 980) {
      expect(Math.abs(a.y + a.height / 2 - (b.y + b.height / 2))).toBeLessThanOrEqual(1);
      expect(Math.abs(a.height - b.height)).toBeLessThanOrEqual(1);
    }
  }
});

test("阅读成长：本地模式说明需要云端模式", async ({ page }) => {
  const view = await openReading(page, null);
  await expect(view.locator(".rd-gate")).toContainText("阅读成长需要云端模式");
});

test("阅读成长：服务端不支持时提示升级", async ({ page }) => {
  const view = await openReading(page, { ...CLOUD_SEED, reading: { supported: false } });
  await expect(view.locator(".rd-gate")).toContainText("当前服务端版本不支持阅读成长");
});

test("阅读成长：代管读者的概览、记录阅读、读完一本书", async ({ page }) => {
  const view = await openReading(page);
  // 读者列表：我 + 朵朵；有一条“为你制定计划”的请求。
  await expect(view.locator(".rd-reader")).toHaveCount(2);
  await expect(view.locator(".rd-reader").first()).toContainText("我");
  await expect(view.locator(".rd-invite-card")).toContainText("小张 想为你制定读书计划");
  await view.locator(".rd-reader", { hasText: "朵朵" }).click();
  await expect(view.locator(".rd-head h1")).toHaveText("朵朵");
  await expect(view.locator(".rd-head")).toContainText("8 岁");
  await expect(view.locator(".rd-streak")).toContainText("连续 2 天");
  const plan = view.locator(".rd-plan", { hasText: "本月书单" });
  await expect(plan).toBeVisible();
  await expect(plan.locator(".rd-metric", { hasText: "书目" })).toContainText("0 / 2 本");

  // 记录阅读：默认选在读的书，勾选读完。
  await view.getByRole("button", { name: "记录阅读" }).first().click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "记录阅读" }) });
  await expect(modal.locator("select")).toHaveValue("b-1");
  await modal.getByRole("button", { name: "30", exact: true }).click();
  await modal.getByLabel("亲子共读").check();
  await modal.getByLabel("读完了这本书").check();
  await modal.getByRole("button", { name: "完成打卡" }).click();
  await expect(page.locator(".rd-toast.is-celebrate")).toContainText("读完了《小王子》");
  const posted = (await readingCalls(page, "POST", "readers/r-kid/logs")).at(-1)!;
  expect(posted.body).toMatchObject({ bookId: "b-1", minutes: 30, together: true, finishBook: true });
  await expect(view.locator(".rd-streak")).toContainText("连续 3 天");
  await expect(plan.locator(".rd-metric", { hasText: "书目" })).toContainText("1 / 2 本");

  // 记录页：今天一条，可修改。
  await view.getByRole("tab", { name: "记录" }).click();
  await expect(view.locator(".rd-log-date").first()).toContainText("今天");
  await expect(view.locator(".rd-log").first()).toContainText("亲子共读");
  await expect(view.locator(".rd-log", { hasText: "喜欢狐狸" })).toContainText("妈妈 记录");
});

test("阅读成长：用模板新建计划，书架加书并带封面，统计书墙", async ({ page }) => {
  const view = await openReading(page);
  await view.locator(".rd-reader", { hasText: "朵朵" }).click();

  // 书架：加入一本书（粘贴封面图片）。
  await view.getByRole("tab", { name: "书架" }).click();
  await expect(view.locator(".rd-shelf-item")).toHaveCount(3);
  await view.getByRole("button", { name: "加入书架" }).click();
  const bookModal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "加入书架" }) });
  await bookModal.getByLabel("书名 *").fill("夏洛的网");
  await bookModal.getByLabel("作者").fill("E·B·怀特");
  await page.evaluate(async () => {
    const canvas = document.createElement("canvas");
    canvas.width = 300;
    canvas.height = 400;
    const blob = await new Promise<Blob>(resolve => canvas.toBlob(value => resolve(value!), "image/png"));
    const transfer = new DataTransfer();
    transfer.items.add(new File([blob], "cover.png", { type: "image/png" }));
    document.querySelector(".rd-book-form")!.dispatchEvent(new ClipboardEvent("paste", { clipboardData: transfer, bubbles: true }));
  });
  await expect.poll(async () => (await invokeCalls(page, "reading_upload_cover")).length).toBe(2);
  await bookModal.getByRole("button", { name: "保存" }).click();
  const book = (await readingCalls(page, "POST", "readers/r-kid/books")).at(-1)!;
  expect(book.body).toMatchObject({ title: "夏洛的网", author: "E·B·怀特", status: "want", cover: { sha256: "b".repeat(64) } });
  await expect(view.locator(".rd-shelf-item")).toHaveCount(4);

  // 计划：每周 5 天模板，选书，设置每日提醒。
  await view.getByRole("tab", { name: "计划" }).click();
  await view.getByRole("button", { name: "新建计划" }).click();
  const planModal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "新建读书计划" }) });
  await planModal.locator(".rd-template", { hasText: "每周 5 天" }).click();
  await expect(planModal.getByLabel("计划名称 *")).toHaveValue(/周计划$/);
  await planModal.getByLabel("从书架选择").selectOption({ label: "夏洛的网（想读）" });
  await expect(planModal.locator(".rd-pick-list li")).toHaveCount(1);
  await planModal.getByRole("button", { name: "创建计划" }).click();
  const created = (await readingCalls(page, "POST", "readers/r-kid/plans")).at(-1)!;
  expect(created.body).toMatchObject({ period: "week", dailyMinutes: 30, weeklyDays: 5 });
  expect((created.body!.books as Array<{ bookId: string }>).map(item => item.bookId)).toEqual([book.body!.id]);
  await expect(view.locator(".rd-plan")).toHaveCount(2);

  const weekPlan = view.locator(".rd-plan", { hasText: "周计划" });
  await weekPlan.getByRole("button", { name: "每日提醒" }).click();
  const reminder = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "设置每日阅读提醒" }) });
  await expect(reminder.getByLabel("提醒内容")).toHaveValue(/^朵朵读书 30 分钟/);
  await reminder.getByLabel("仅法定工作日").check();
  await reminder.getByRole("button", { name: "创建提醒" }).click();
  const recurring = (await invokeCalls(page, "create_recurring_task")).at(-1)!.args.payload as Record<string, unknown>;
  expect(recurring).toMatchObject({ repeatMode: "WORKDAY", scheduleTime: "20:00", tags: ["阅读"] });
  expect(recurring.endsOn).toBe((created.body as { endDate: string }).endDate);

  // 统计：今年读完的书出现在书墙。
  await view.getByRole("tab", { name: "统计" }).click();
  await expect(view.locator(".rd-wall-item")).toHaveCount(1);
  await expect(view.locator(".rd-bars .rd-bar-col")).toHaveCount(12);
});

test("阅读成长：添加代管读者、同意为你制定计划的请求、邀请共同管理人", async ({ page }) => {
  const view = await openReading(page);
  await view.getByRole("button", { name: "添加读者" }).click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "添加读者" }) });
  await modal.getByLabel("昵称 *").fill("小宝");
  await modal.getByLabel("出生年份").fill("2021");
  await modal.getByRole("button", { name: "添加", exact: true }).click();
  await expect(view.locator(".rd-reader")).toHaveCount(3);
  await expect(view.locator(".rd-head h1")).toHaveText("小宝");
  await expect(view.locator(".rd-empty")).toContainText("还没有进行中的计划");

  // 为有账号的人制定计划：搜索并发出请求。
  await view.getByRole("button", { name: "添加读者" }).click();
  await modal.getByRole("radio", { name: /为有账号的人制定计划/ }).click();
  await modal.getByLabel("搜索账号或昵称").fill("爸爸");
  await modal.locator(".rd-user-list li", { hasText: "爸爸" }).getByRole("button", { name: "发送请求" }).click();
  expect((await readingCalls(page, "POST", "plan-requests")).at(-1)!.body).toEqual({ userId: "u-dad" });
  await modal.getByRole("button", { name: "关闭" }).click();
  await expect(view.locator(".rd-invite-card.is-sent")).toContainText("为 爸爸 制定计划");

  // 同意小张为我制定计划。
  await view.locator(".rd-invite-card", { hasText: "小张" }).getByRole("button", { name: "同意" }).click();
  expect(await readingCalls(page, "POST", "invites/inv-1/accept")).toHaveLength(1);
  await expect(view.locator(".rd-head h1")).toHaveText("我的阅读");
  await view.getByRole("tab", { name: "管理人" }).click();
  await expect(view.locator(".rd-section-head h2", { hasText: "谁在帮我制定计划" })).toBeVisible();
  await expect(view.locator(".rd-user-list li", { hasText: "小张" })).toContainText("共同管理人");

  // 朵朵：邀请爸爸共同管理。
  await view.locator(".rd-reader", { hasText: "朵朵" }).click();
  await view.getByPlaceholder("搜索账号或昵称（至少 2 个字）").fill("dad");
  await view.locator(".rd-invite .rd-user-list li", { hasText: "爸爸" }).getByRole("button", { name: "邀请" }).click();
  expect((await readingCalls(page, "POST", "readers/r-kid/invites")).at(-1)!.body).toEqual({ userIds: ["u-dad"] });
  await expect(view.locator(".rd-section", { hasText: "等待对方同意" })).toContainText("爸爸");
});

test("阅读成长：计时阅读结束后带入分钟数；离线只读；窄窗口与浅色主题", async ({ page }) => {
  const view = await openReading(page);
  await view.locator(".rd-reader", { hasText: "朵朵" }).click();
  await page.clock.install();
  // 时钟停住，只按 runFor 前进，避免机器慢时多走一秒。
  await page.clock.pauseAt(new Date(Date.now() + 60_000));
  await view.getByRole("button", { name: "计时阅读" }).click();
  await expect(view.locator(".rd-timer")).toBeVisible();
  await page.clock.runFor(125_000);
  await expect(view.locator(".rd-timer-clock")).toHaveText("02:05");
  await page.clock.resume();
  await view.getByRole("button", { name: "读完了" }).click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "记录阅读" }) });
  await expect(modal.getByLabel("阅读分钟数")).toHaveValue("3");
  await modal.getByRole("button", { name: "取消" }).click();

  for (const width of [1200, 900]) {
    await page.setViewportSize({ width, height: 760 });
    await page.getByTitle("切换主题").click();
    await expect(view.locator(".rd-reader").first()).toBeVisible();
    await expect(view.locator(".rd-tabs")).toBeVisible();
    const overflow = await view.locator(".rd-main").evaluate(el => el.scrollWidth - el.clientWidth);
    expect(overflow).toBeLessThanOrEqual(1);
  }

  await page.evaluate(() => {
    (window as any).__TAURI_MOCK__.reading.db.offline = true;
  });
  await view.getByRole("tab", { name: "概览" }).click();
  await page.evaluate(() => window.dispatchEvent(new Event("focus")));
  await page.evaluate(() => (window as any).__TAURI_MOCK__.reading.emitChange("r-kid"));
  await expect(view.locator(".rd-offline")).toBeVisible();
  await expect(view.getByRole("button", { name: "记录阅读" }).first()).toBeDisabled();
});
