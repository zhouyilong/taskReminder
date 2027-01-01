import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import type { Page } from "@playwright/test";
import { expect, invokeCalls, openRecurringForm, test } from "./fixtures";

// 断言的是非 Mac 的快捷键文案。
test.use({ mockPlatform: "Linux x86_64" });

// v3.2.8：循环提醒到点生成便签待办、工作台与子应用。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

const openTab = async (app: Page, label: string) => {
  await app.locator(".sidebar").getByText(label, { exact: true }).click();
  await expect(app.locator(".section-title").first()).toHaveText(label);
};

test("循环提醒：区间间隔不能生成待办，换成每天后勾选并保存到附加参数", async ({ app }) => {
  await openTab(app, "循环提醒");
  const form = await openRecurringForm(app);
  await form.getByPlaceholder("输入提醒描述").fill("提交日报");
  const todo = form.getByRole("checkbox", { name: "生成便签待办" });
  await form.getByRole("button", { name: "更多选项" }).click();
  await expect(form.getByText("结束条件")).toBeVisible();
  await expect(todo).toHaveCount(0);

  await form.locator("select").first().selectOption("DAILY");
  await todo.check();
  await expect(form).toContainText("当天 17:30 截止");
  await form.getByRole("button", { name: "添加提醒" }).click();

  const calls = await invokeCalls(app, "create_recurring_task");
  expect(calls.at(-1)!.args).toMatchObject({
    payload: { description: "提交日报", repeatMode: "DAILY", repeatOptions: { todoOnTrigger: true } }
  });
  const row = app.locator(".recurring-table tbody .table-row", { hasText: "提交日报" });
  await expect(row.locator(".chip", { hasText: "待办" })).toBeVisible();
  await expect(row.locator(".col-rule")).toContainText("· 生成待办");
});

test("提醒弹窗：生成了便签待办时显示入口，点击打开那张便签", async ({ page }) => {
  const reminder = {
    recordId: "rec-todo",
    reminderId: "r-daily",
    reminderType: "RECURRING",
    description: "提交日报",
    snoozeMinutes: 10,
    scheduledTime: null,
    sound: false,
    generatedTodo: { taskId: "todo-generated", dueAt: "2026-12-11 17:30:00" }
  };
  await page.addInitScript({
    content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify({ notificationQueue: [reminder] })};\n${MOCK_SOURCE}`
  });
  await page.goto("/notification.html");
  await expect(page.locator(".notification-body")).toHaveText("提交日报");
  const chip = page.getByRole("button", { name: "已生成待办" });
  await expect(chip).toHaveAttribute("title", /17:30 截止/);
  await chip.click();
  const calls = await invokeCalls(page, "open_sticky_note");
  expect(calls.at(-1)!.args).toMatchObject({ payload: { taskId: "todo-generated", focus: true } });
});

test("工作台：常用、分类、搜索，打开子应用后在应用栏切换并保留状态", async ({ app }) => {
  await openTab(app, "工作台");
  const view = app.locator(".workbench");
  // 本地模式：内置清单，推荐应用作为初始常用。
  // v3.2.9 起内置清单多了推荐应用“物品管理”，v3.2.14 起多了“阅读成长”，v3.2.18 起多了“微盘”，v3.2.27 起多了“家庭日历”。
  await expect(view.locator(".wb-fav-tile:not(.is-add)")).toHaveText(["家庭日历", "微盘", "物品管理", "阅读成长", "工作日计算", "时间戳转换", "JSON 格式化", "二维码生成"]);
  await expect(view.locator(".wb-card")).toHaveCount(10);

  await view.getByRole("tab", { name: /开发工具/ }).click();
  await expect(view.locator(".wb-card-name")).toHaveText(["时间戳转换", "JSON 格式化", "密码生成"]);
  await view.getByRole("tab", { name: /全部/ }).click();

  await view.getByLabel("搜索应用").fill("gsh");
  await expect(view.locator(".wb-card-name")).toHaveText(["JSON 格式化"]);
  await expect(view.locator(".wb-fav-tile")).toHaveCount(0);
  await view.getByLabel("搜索应用").fill("");

  // 打开 JSON 格式化，格式化一段内容。
  await view.locator(".wb-card", { hasText: "JSON 格式化" }).locator(".wb-card-main").click();
  const bar = view.locator(".wb-appbar");
  await expect(bar.getByRole("tab")).toHaveCount(1);
  const input = view.getByPlaceholder("粘贴 JSON，按 Ctrl+Enter 格式化");
  await input.fill('{"b":1,"a":[1,2]}');
  await view.getByRole("button", { name: "格式化", exact: true }).click();
  await expect(view.locator(".wba-status")).toContainText("合法 JSON · 7 行");
  await input.fill('{"a":1,}');
  await view.getByRole("button", { name: "校验" }).click();
  await expect(view.locator(".wba-status.is-error")).toContainText("第 1 行第 8 列：最后一项后面多了逗号");

  // 回首页再打开时间戳转换：两个标签，切回 JSON 时内容还在。
  await bar.getByRole("button", { name: "工作台" }).click();
  await expect(view.locator(".wb-recent-chip")).toHaveText(["JSON 格式化"]);
  await view.locator(".wb-fav-tile", { hasText: "时间戳转换" }).click();
  await expect(bar.getByRole("tab")).toHaveCount(2);
  await expect(view.getByText("时间戳 → 时间")).toBeVisible();
  await bar.getByRole("tab").filter({ hasText: "JSON 格式化" }).locator(".wb-tab-main").click();
  await expect(input).toHaveValue('{"a":1,}');

  // 切到其他页签再回来，已打开的应用仍在。
  await openTab(app, "待办事项");
  await app.locator(".sidebar").getByText("工作台", { exact: true }).click();
  await expect(bar.getByRole("tab")).toHaveCount(2);
  await expect(input).toHaveValue('{"a":1,}');

  // 关闭当前标签切到另一个。
  await bar.getByRole("button", { name: "关闭 JSON 格式化" }).click();
  await expect(bar.getByRole("tab")).toHaveCount(1);
  await expect(view.getByText("时间戳 → 时间")).toBeVisible();
});

test("工作台：星标加入常用、管理常用；后台下架后刷新目录", async ({ app }) => {
  await openTab(app, "工作台");
  const view = app.locator(".workbench");
  await view.getByRole("button", { name: "把 随机抽签 加入常用" }).click();
  await expect(view.locator(".wb-fav-tile:not(.is-add)")).toHaveCount(9);
  // 本地模式只存本机，不调服务端。
  expect(await invokeCalls(app, "workbench_save_prefs")).toHaveLength(0);

  await view.getByRole("button", { name: "管理常用" }).click();
  const modal = app.locator(".modal", { hasText: "管理常用" });
  await expect(modal).toContainText("已添加 9 / 16");
  await modal.getByRole("button", { name: "移出常用" }).first().click();
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(view.locator(".wb-fav-tile:not(.is-add)")).toHaveText(["微盘", "物品管理", "阅读成长", "工作日计算", "时间戳转换", "JSON 格式化", "二维码生成", "随机抽签"]);

  // 后台下架随机抽签：收到 workbench-changed 后重新拉取目录。
  await app.evaluate(() => {
    const mock = (window as unknown as { __TAURI_MOCK__: { workbench: { catalog: { apps: { key: string }[] } }; emit: Function } })
      .__TAURI_MOCK__;
    mock.workbench.catalog.apps = mock.workbench.catalog.apps.filter(item => item.key !== "random-pick");
    mock.emit("workbench-changed", { catalogVersion: 2 });
  });
  await expect(view.locator(".wb-card")).toHaveCount(9);
  await expect(view.locator(".wb-fav-tile:not(.is-add)")).toHaveCount(7);
});

test("工作台子应用：工作日计算与密码生成", async ({ app }) => {
  await openTab(app, "工作台");
  const view = app.locator(".workbench");
  await view.locator(".wb-card", { hasText: "工作日计算" }).locator(".wb-card-main").click();
  const inputs = view.locator(".wba input[type=date]");
  await inputs.nth(0).fill("2026-12-07");
  await inputs.nth(1).fill("2026-12-20");
  await expect(view.locator(".wba-card", { hasText: "工作日" }).locator(".wba-big")).toHaveText("10 天");
  const flags = await invokeCalls(app, "get_workday_flags");
  expect(flags.at(-1)!.args).toMatchObject({ start: "2026-12-07", days: 14 });

  await view.getByRole("button", { name: "工作台", exact: true }).click();
  await view.locator(".wb-card", { hasText: "密码生成" }).locator(".wb-card-main").click();
  const passwords = view.locator(".wba-password");
  await expect(passwords).toHaveCount(5);
  await expect(passwords.first()).toHaveText(/^\S{16}$/);
});
