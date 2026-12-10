import { fileURLToPath } from "node:url";
import { expect, invokeCalls, openStickyNote, test } from "./fixtures";

// 主窗口的关键流程：只断言界面与 invoke 参数（Tauri 运行时由 tauri-mock.js 模拟）。

const pad = (value: number) => String(value).padStart(2, "0");
const dateKey = (date: Date) => `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}`;
const tomorrow = () => {
  const date = new Date();
  date.setDate(date.getDate() + 1);
  return dateKey(date);
};

const taskRow = (app: import("@playwright/test").Page, title: string) =>
  app.locator(".table-row", { has: app.locator(".task-title-text", { hasText: title }) });

test("自然语言新建待办", async ({ app }) => {
  const input = app.locator(".composer-input");
  await input.fill("明天下午3点 交周报 #工作 !高");
  await expect(app.locator(".composer-parse")).toContainText("15:00");
  await input.press("Enter");

  await expect(taskRow(app, "交周报")).toBeVisible();
  const [call] = await invokeCalls(app, "create_task");
  expect(call.args.payload).toMatchObject({
    description: "交周报",
    tags: ["工作"],
    priority: 3,
    reminderTime: `${tomorrow()}T15:00:00`
  });
});

test("自然语言多次提醒与倒数天数（v3.2.0）", async ({ app }) => {
  // 截止时间在 2 天后：列表显示倒数。
  await expect(taskRow(app, "写季度报告")).toContainText("还剩 2 天");

  const input = app.locator(".composer-input");
  await input.fill("后天15点开会 提前1小时和10分钟提醒");
  await expect(app.locator(".composer-parse")).toContainText("提前 1 小时、10 分钟提醒");
  await input.press("Enter");
  await expect(taskRow(app, "开会")).toBeVisible();
  const [call] = await invokeCalls(app, "create_task");
  expect(call.args.payload).toMatchObject({ description: "开会", reminderOffsets: [60, 10] });
});

test("日历月视图显示农历，可以关闭（v3.2.0）", async ({ app }) => {
  await app.locator(".sidebar").getByText("日历").click();
  await expect(app.locator(".calendar-lunar").first()).toBeVisible();
  await app.getByRole("button", { name: "隐藏农历" }).click();
  await expect(app.locator(".calendar-lunar")).toHaveCount(0);
  await app.getByRole("button", { name: "显示农历" }).click();
  await expect(app.locator(".calendar-lunar").first()).toBeVisible();
});

test("多选后批量完成", async ({ app }) => {
  await app.getByRole("button", { name: "多选" }).click();
  await taskRow(app, "买菜").click();
  await taskRow(app, "预约牙医").click();
  await app.locator(".batch-bar, .task-batch-bar").getByRole("button", { name: "完成", exact: true }).click();

  await expect(taskRow(app, "买菜")).toHaveCount(0);
  await expect(taskRow(app, "预约牙医")).toHaveCount(0);
  await expect(taskRow(app, "写季度报告")).toBeVisible();
  const [call] = await invokeCalls(app, "batch_update_tasks");
  expect(call.args).toEqual({ ids: ["t-groceries", "t-dentist"], payload: { action: "complete" } });
});

test("Ctrl+K 搜索便签正文并打开编辑", async ({ app }) => {
  await app.locator(".sidebar").getByText("今天").click();
  await app.keyboard.press("Control+k");
  const palette = app.getByRole("dialog", { name: "全局搜索" });
  await expect(palette).toBeVisible();
  await app.keyboard.type("审阅");

  const option = palette.getByRole("option");
  await expect(option).toHaveCount(1);
  await expect(option).toContainText("写季度报告");
  await expect(option.locator(".search-palette-snippet mark")).toHaveText("审阅");

  await app.keyboard.press("Enter");
  await expect(palette).toBeHidden();
  await expect(app.locator(".modal-header", { hasText: "编辑任务" })).toBeVisible();
  await expect(app.locator(".modal .input").first()).toHaveValue("写季度报告");
  // 跳到了待办页。
  await expect(app.locator(".section-title", { hasText: "待办事项" })).toBeVisible();

  // Esc 关闭编辑弹窗。
  await app.keyboard.press("Escape");
  await expect(app.locator(".modal-header", { hasText: "编辑任务" })).toBeHidden();
});

test("Ctrl+K 中 #标签 只匹配标签，Esc 关闭", async ({ app }) => {
  await app.keyboard.press("Control+k");
  const palette = app.getByRole("dialog", { name: "全局搜索" });
  await app.keyboard.type("#健康");
  await expect(palette.locator(".search-palette-group-title")).toHaveText([/待办/, /循环提醒/]);
  await expect(palette.getByRole("option")).toHaveText([/预约牙医/, /喝水/]);
  await app.keyboard.press("Escape");
  await expect(palette).toBeHidden();
});

test("编辑截止时间的提前量，只改提醒时间", async ({ app }) => {
  await taskRow(app, "写季度报告").dblclick();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "编辑任务" }) });
  await modal.locator("select.select").first().selectOption("1440");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toBeHidden();

  const [call] = await invokeCalls(app, "update_task");
  const task = call.args.task as { dueAt: string; reminderTime: string; tags: string[]; priority: number };
  const state = await app.evaluate(() => (window as unknown as { __TAURI_MOCK__: { state: { tasks: Array<{ id: string; dueAt: string }> } } }).__TAURI_MOCK__.state.tasks.find(item => item.id === "t-report"));
  expect(task.dueAt).toBe(state!.dueAt);
  const due = new Date(task.dueAt);
  const reminder = new Date(task.reminderTime);
  expect(due.getTime() - reminder.getTime()).toBe(24 * 60 * 60 * 1000);
  expect(task.tags).toEqual(["工作"]);
  expect(task.priority).toBe(3);
});

test("待办多次提醒：再提醒多选后提交提醒点，提醒时间只读", async ({ app }) => {
  await taskRow(app, "写季度报告").dblclick();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "编辑任务" }) });
  await modal.locator("select.select").first().selectOption("0");
  const extra = modal.getByRole("group", { name: "再提醒" });
  await extra.getByRole("button", { name: "提前 1 天" }).click();
  await extra.getByRole("button", { name: "提前 1 小时" }).click();
  await expect(extra.getByRole("button", { name: "提前 1 天" })).toHaveAttribute("aria-pressed", "true");
  await expect(modal.getByText("共 3 次提醒，这里显示下一次")).toBeVisible();
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toBeHidden();

  const [call] = await invokeCalls(app, "update_task");
  expect((call.args.task as { reminderOffsets: number[] }).reminderOffsets).toEqual([1440, 60, 0]);
  await expect(taskRow(app, "写季度报告")).toContainText("共 3 次");

  // 再次打开：下拉选离截止时间最近的提醒点，其余在“再提醒”里。
  await taskRow(app, "写季度报告").dblclick();
  await expect(modal.locator("select.select").first()).toHaveValue("0");
  await expect(modal.getByRole("group", { name: "再提醒" }).getByRole("button", { name: "提前 1 小时" })).toHaveAttribute(
    "aria-pressed",
    "true"
  );
  // 改回不提醒：提醒点一并清除。
  await modal.locator("select.select").first().selectOption("-1");
  await modal.getByRole("button", { name: "确认" }).click();
  const calls = await invokeCalls(app, "update_task");
  expect((calls[1].args.task as { reminderOffsets: number[] | null }).reminderOffsets).toBeNull();
});

test("每月提醒设置提前几天", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = app.locator(".form-card");
  await form.locator("input[data-shortcut='new']").fill("信用卡还款");
  await form.locator("select").first().selectOption({ label: "每月固定时间" });
  await form.getByLabel("提前提醒").selectOption({ label: "提前 3 天" });
  await form.getByRole("button", { name: "添加提醒" }).click();
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({ repeatMode: "MONTHLY", repeatOptions: { advanceDays: 3 } });
  await expect(app.locator(".table-row", { hasText: "信用卡还款" })).toContainText("（提前 3 天）");
});

test("v3.2.1：区间间隔的间隔标明单位为分钟", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = app.locator(".form-card");
  await form.locator("select").first().selectOption({ label: "区间间隔" });
  const interval = form.getByLabel("间隔分钟数");
  await expect(interval).toBeVisible();
  await expect(form.locator(".field-unit", { hasText: "分钟" })).toBeVisible();
  await form.locator("input[data-shortcut='new']").fill("活动一下");
  await interval.fill("45");
  await form.getByRole("button", { name: "添加提醒" }).click();
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({ repeatMode: "INTERVAL_RANGE", intervalMinutes: 45 });
  await expect(app.locator(".table-row", { hasText: "活动一下" })).toContainText("每 45 分钟");
});

test("待办点选当前分钟也收起面板并保留新日期与小时", async ({ app }) => {
  await taskRow(app, "写季度报告").dblclick();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "编辑任务" }) });
  const input = modal.getByLabel("截止时间", { exact: true });
  const date = "2099-06-16";
  await input.fill("2099-06-15T08:45");
  const trigger = modal.getByRole("button", { name: "选择截止时间" });
  const picker = app.getByRole("dialog", { name: "选择截止时间" });
  await trigger.click();
  await picker.getByLabel("日期").fill(date);
  await picker.getByRole("group", { name: "小时" }).getByRole("button", { name: "09", exact: true }).click();
  await expect(picker).toBeVisible();
  await picker.getByRole("group", { name: "分钟" }).getByRole("button", { name: "45", pressed: true }).click();
  await expect(picker).toHaveCount(0);
  await expect(input).toHaveValue(`${date}T09:45`);
  await expect(trigger).toBeFocused();
  await trigger.click();
  await app.keyboard.press("Escape");
  await expect(picker).toHaveCount(0);
  await expect(modal).toBeVisible();
  await input.fill(`${date}T09:46`);
  await expect(input).toBeFocused();
  await expect(input).toHaveValue(`${date}T09:46`);
});

test("小尺寸桌面便签点选分钟后收起面板并保存提醒", async ({ page }) => {
  await page.setViewportSize({ width: 420, height: 240 });
  await openStickyNote(page, "picker-note", "测试便签提醒时间");
  await page.locator(".paper-note").hover();
  await page.locator(".paper-note-reminder-trigger").click();
  const picker = page.getByRole("dialog", { name: "选择提醒时间" });
  const date = tomorrow();
  await picker.getByLabel("日期").fill(date);
  await picker.getByRole("group", { name: "小时" }).getByRole("button", { name: "08", exact: true }).click();
  expect(await invokeCalls(page, "update_sticky_note_reminder")).toHaveLength(0);
  await picker.getByRole("group", { name: "分钟" }).getByRole("button", { name: "25", exact: true }).click();
  await expect(picker).toHaveCount(0);
  const [call] = await invokeCalls(page, "update_sticky_note_reminder");
  expect(call.args).toEqual({ payload: { taskId: "picker-note", reminderTime: `${date}T08:25:00` } });
});

test("浅色快速添加窗口点选分钟后可提交自定义提醒", async ({ page }) => {
  await page.setViewportSize({ width: 460, height: 220 });
  await page.addInitScript(() => localStorage.setItem("appTheme", "light"));
  await page.addInitScript({ path: fileURLToPath(new URL("./tauri-mock.js", import.meta.url)) });
  await page.goto("/quick-add.html");
  await expect(page.locator("html")).toHaveClass(/light-theme/);
  await expect(page.locator(".quick-add-input")).toBeFocused();
  await page.locator(".quick-add-input").fill("核对材料");
  await page.getByRole("radio", { name: "自定义" }).click();
  await page.getByRole("button", { name: "选择提醒时间" }).click();
  const picker = page.getByRole("dialog", { name: "选择提醒时间" });
  const date = tomorrow();
  await picker.getByLabel("日期").fill(date);
  await picker.getByRole("group", { name: "小时" }).getByRole("button", { name: "08", exact: true }).click();
  await picker.getByRole("group", { name: "分钟" }).getByRole("button", { name: "25", exact: true }).click();
  await expect(picker).toHaveCount(0);
  await page.getByRole("textbox", { name: "提醒时间", exact: true }).press("Enter");
  await expect.poll(async () => (await invokeCalls(page, "quick_add_task"))[0]?.args.payload).toMatchObject({
    description: "核对材料", reminderTime: `${date}T08:25:00`
  });
});

test("便签清单进度", async ({ app }) => {
  await expect(taskRow(app, "写季度报告").locator(".checklist-chip")).toHaveText("2/4");
  await expect(taskRow(app, "买菜").locator(".checklist-chip")).toHaveText("0/3");
  await expect(taskRow(app, "预约牙医").locator(".checklist-chip")).toHaveCount(0);

  // 在新建待办的描述中写一个清单：Crepe 保存为 GFM 任务项，列表中显示进度。
  await app.locator(".composer-input").fill("周末大扫除");
  const editor = app.locator(".composer-editor .ProseMirror");
  await editor.click();
  await app.keyboard.type("- [ ] 擦窗户");
  await app.keyboard.press("Enter");
  await app.keyboard.type("拖地");
  // 不等 Milkdown 的 200ms 防抖：提交前会先取编辑器的当前内容（v2.2），最后输入的“拖地”也要在。
  await app.getByRole("button", { name: "添加任务" }).click();

  await expect(taskRow(app, "周末大扫除").locator(".checklist-chip")).toHaveText("0/2");
  const [call] = await invokeCalls(app, "create_task");
  expect((call.args.payload as { stickyContent: string }).stickyContent).toMatch(/[-*] \[ \] 擦窗户/);
  expect((call.args.payload as { stickyContent: string }).stickyContent).toMatch(/[-*] \[ \] 拖地/);
});

test("统计：近 12 周按周显示，并按标签汇总", async ({ app }) => {
  await app.locator(".sidebar").getByText("统计").click();
  await app.getByRole("radio", { name: "近 12 周" }).click();
  await expect(app.locator(".stats-card-title", { hasText: "每周提醒" })).toBeVisible();
  await expect(app.locator(".stats-card-title", { hasText: "完成趋势" })).toBeVisible();
  await expect(app.locator(".daily-chart").first().locator(".chart-column")).toHaveCount(12);
  // 默认只保留 30 天的已完成待办，提示可调整。
  await expect(app.locator(".stat-tile", { hasText: "完成待办" })).toContainText("已完成只保留 30 天");

  const tagRows = app.locator(".tag-stats-table tbody tr");
  await expect(tagRows.first()).toContainText("#健康");
  await expect(app.locator(".tag-stats-table")).toContainText("#工作");

  // 按项目汇总：循环提醒计入未分组。
  await app.getByRole("radiogroup", { name: "汇总方式" }).getByRole("radio", { name: "项目" }).click();
  await expect(app.locator(".stats-card-title", { hasText: "按项目" })).toBeVisible();
  await expect(app.locator(".tag-stats-table thead")).toContainText("项目");
  await expect(app.locator(".tag-stats-table tbody tr").last()).toContainText("未分组");
});

test("设置已完成待办的保留期", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "数据" }).click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "应用设置" }) });
  const row = modal.locator(".form-row", { hasText: "已完成待办保留" });
  await row.locator("select").selectOption({ label: "1 年" });
  await expect(row).toContainText("完成超过 1 年的待办自动移入回收站");
  await modal.getByRole("button", { name: "确认" }).click();

  const calls = await invokeCalls(app, "save_settings");
  expect((calls.at(-1)!.args.settings as { completedRetentionDays: number }).completedRetentionDays).toBe(365);
});

test("自动备份保留份数与打开备份目录", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "数据" }).click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "应用设置" }) });
  const row = modal.locator(".form-row", { hasText: "自动备份保留" });
  await expect(row.locator("select")).toHaveValue("7");
  await row.locator("select").selectOption({ label: "14 份" });
  await modal.getByRole("button", { name: "确认" }).click();
  const calls = await invokeCalls(app, "save_settings");
  expect((calls.at(-1)!.args.settings as { autoBackupKeep: number }).autoBackupKeep).toBe(14);

  await app.getByRole("button", { name: "设置", exact: true }).click();
  await modal.getByRole("button", { name: "导入导出与备份…" }).click();
  const data = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "导入导出与备份" }) });
  await expect(data).toContainText("保留最近 14 份");
  await data.getByRole("button", { name: "打开备份目录" }).click();
  await expect.poll(async () => (await invokeCalls(app, "open_backup_dir")).length).toBe(1);
});

test("全屏提醒效果设置与预览", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "提醒" }).click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "应用设置" }) });
  const effectRow = modal.locator(".form-row", { hasText: "全屏提醒效果" });
  await expect(effectRow.locator("select")).toHaveValue("banner");
  await effectRow.locator("select").selectOption({ label: "边缘光晕" });
  await effectRow.getByLabel("持续到处理").check();
  await expect(modal).toContainText("每块屏幕边缘亮起柔光，弹窗与柔光持续停留直到处理完提醒");
  const intensityRow = modal.locator(".form-row", { hasText: "光晕强度" });
  await expect(intensityRow).toContainText("标准");
  await intensityRow.getByLabel("光晕强度").fill("5");
  await expect(intensityRow).toContainText("最强");
  const colorRow = modal.locator(".form-row", { hasText: "光晕颜色" });
  await expect(colorRow).toContainText("默认蓝");
  await colorRow.getByRole("radio", { name: "红色" }).click();
  await expect(colorRow.getByRole("radio", { name: "红色" })).toHaveAttribute("aria-checked", "true");
  await colorRow.getByLabel("自选光晕颜色").fill("#12ab34");
  await expect(colorRow).toContainText("自定义 #12AB34");
  await expect(colorRow.getByRole("radio", { name: "红色" })).toHaveAttribute("aria-checked", "false");
  await effectRow.getByRole("button", { name: "预览" }).click();
  const previews = await invokeCalls(app, "preview_attention");
  expect(previews.at(-1)!.args.payload).toEqual({
    effect: "edge",
    untilHandled: true,
    intensity: 5,
    color: "#12ab34",
    screen: "cursor",
    theme: "app"
  });

  await modal.getByLabel("未处理时再次提醒").selectOption({ label: "每 5 分钟" });
  await expect(modal).toContainText("每 5 分钟把弹窗移到鼠标所在屏幕");
  await modal.getByLabel("最多再提醒").selectOption({ label: "最多 3 次" });
  await expect(modal).toContainText("最多再提醒 3 次，之后弹窗留在原处");
  await modal.locator(".form-row", { hasText: "提醒弹窗位置" }).locator("select").selectOption({ label: "主屏幕" });
  // 关闭效果时预览与光晕设置不可用，“持续到处理”仍可单独控制提醒弹窗。
  await effectRow.locator("select").selectOption({ label: "关闭" });
  await expect(effectRow.getByLabel("持续到处理")).toBeEnabled();
  await expect(modal).toContainText("到点时只弹出提醒窗口，持续停留直到处理完提醒");
  await expect(intensityRow.getByLabel("光晕强度")).toBeDisabled();
  await expect(colorRow.getByRole("radio", { name: "红色" })).toBeDisabled();
  await expect(effectRow.getByRole("button", { name: "预览" })).toBeDisabled();
  await effectRow.locator("select").selectOption({ label: "光晕 + 顶部横幅" });
  await modal.getByRole("button", { name: "确认" }).click();

  const calls = await invokeCalls(app, "save_settings");
  const saved = calls.at(-1)!.args.settings as Record<string, unknown>;
  expect(saved.attentionEffect).toBe("banner");
  expect(saved.attentionUntilHandled).toBe(true);
  expect(saved.attentionIntensity).toBe(5);
  expect(saved.attentionColor).toBe("#12ab34");
  expect(saved.attentionRepeatMinutes).toBe(5);
  expect(saved.attentionRepeatLimit).toBe(3);
  expect(saved.notificationScreen).toBe("primary");
});

test("按项目筛选，点击徽标切换，批量移到项目", async ({ app }) => {
  await expect(taskRow(app, "买菜").locator(".task-project")).toHaveText("家务");
  const projectFilter = app.locator(".task-toolbar select[title='按项目筛选']");
  await projectFilter.selectOption({ label: "家务（1）" });
  await expect(app.locator(".tasks-table .table-row")).toHaveCount(1);
  // 再点一次项目徽标取消筛选。
  await taskRow(app, "买菜").locator(".task-project").click();
  await expect(projectFilter.locator("option:checked")).toHaveText("全部项目");
  await expect(taskRow(app, "预约牙医")).toBeVisible();

  // 未分组（选项依次为：全部项目、家务、季度总结、未分组）。
  await projectFilter.selectOption({ index: 3 });
  await expect(taskRow(app, "预约牙医")).toBeVisible();
  await expect(taskRow(app, "买菜")).toHaveCount(0);
  await projectFilter.selectOption({ label: "全部项目" });

  await app.getByRole("button", { name: "多选" }).click();
  await taskRow(app, "预约牙医").click();
  await taskRow(app, "读书笔记").click();
  const bar = app.locator(".batch-bar");
  await bar.getByRole("button", { name: "移到项目" }).click();
  await bar.locator("input").fill("@装修");
  await bar.getByRole("button", { name: "移到项目" }).click();

  await expect(taskRow(app, "预约牙医").locator(".task-project")).toHaveText("装修");
  const [call] = await invokeCalls(app, "batch_update_tasks");
  expect(call.args).toEqual({ ids: ["t-dentist", "t-ideas"], payload: { action: "setProject", project: "装修" } });
});

test("编辑待办的项目，自然语言 @项目", async ({ app }) => {
  await taskRow(app, "预约牙医").dblclick();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "编辑任务" }) });
  await modal.locator(".form-row", { hasText: "项目" }).locator("input").fill("健康管理");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toBeHidden();
  const [update] = await invokeCalls(app, "update_task");
  expect(update.args.task).toMatchObject({ id: "t-dentist", project: "健康管理" });

  await app.locator(".composer-input").fill("买瓷砖 @装修 #采购");
  await expect(app.locator(".composer-parse .task-project")).toHaveText("装修");
  await app.locator(".composer-input").press("Enter");
  await expect(taskRow(app, "买瓷砖").locator(".task-project")).toHaveText("装修");
  const [create] = await invokeCalls(app, "create_task");
  expect(create.args.payload).toMatchObject({ description: "买瓷砖", project: "装修", tags: ["采购"] });

  // 列表搜索与全局搜索都支持 @项目。
  await app.locator(".task-toolbar .search-field input").fill("@装");
  await expect(app.locator(".tasks-table .table-row")).toHaveCount(1);
});

test("循环提醒的结束条件", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const ended = app.locator(".table-row", { hasText: "训练营打卡" });
  await expect(ended.locator(".status-pill")).toHaveText("已结束");
  await expect(ended).toContainText("剩 0 次");
  await expect(app.locator(".table-row", { hasText: "交房租" })).toContainText("到 ");

  // 已结束的提醒右键菜单是“修改结束条件”，改为还剩 3 次后自动恢复。
  await ended.click({ button: "right" });
  await app.getByText("修改结束条件").click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "编辑循环提醒" }) });
  await modal.locator("input[placeholder='不限']").fill("3");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(ended.locator(".status-pill")).toHaveText("运行中");
  const [update] = await invokeCalls(app, "update_recurring_task");
  expect(update.args.task).toMatchObject({ id: "r-camp", remainingCount: 3, endsOn: null });

  // 新建：每天提醒，共 7 次、到某天为止。
  const form = app.locator(".form-card");
  await form.locator("input[data-shortcut='new']").fill("吃药");
  await form.locator("select").first().selectOption({ label: "每天固定时间" });
  await form.locator("input[type='date']").fill("2099-12-31");
  await form.locator("input[placeholder='不限']").fill("7");
  await form.getByRole("button", { name: "添加提醒" }).click();
  await expect(app.locator(".table-row", { hasText: "吃药" })).toContainText("剩 7 次");
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({ description: "吃药", repeatMode: "DAILY", endsOn: "2099-12-31", remainingCount: 7 });
});

test("新建每年农历提醒：预览下次日期并提交附加参数", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = app.locator(".form-card");
  await form.locator("input[data-shortcut='new']").fill("妈妈生日");
  await form.locator("select").first().selectOption({ label: "每年（农历）" });
  await form.getByLabel("农历月份").selectOption({ label: "八月" });
  await form.getByLabel("农历日期").selectOption({ label: "十五" });
  await expect(form.locator(".recurring-preview")).toContainText("接下来：2027-09-15 周三 20:00");
  const [preview] = (await invokeCalls(app, "preview_recurring_rule")).slice(-1);
  expect(preview.args.payload).toMatchObject({ repeatMode: "LUNAR_YEARLY", scheduleDay: 15, repeatOptions: { month: 8 } });

  await form.getByRole("button", { name: "添加提醒" }).click();
  await expect(app.locator(".table-row", { hasText: "妈妈生日" })).toContainText("每年农历八月十五");
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({
    description: "妈妈生日",
    repeatMode: "LUNAR_YEARLY",
    scheduleDay: 15,
    repeatOptions: { month: 8 }
  });
});

test("每年提醒填写起始年份，列表显示第几周年", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = app.locator(".form-card");
  await form.locator("input[data-shortcut='new']").fill("结婚纪念日");
  await form.locator("select").first().selectOption({ label: "每年（公历）" });
  await form.getByLabel("起始年份").fill("2016");
  await form.getByRole("button", { name: "添加提醒" }).click();
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({ repeatMode: "YEARLY", repeatOptions: { sinceYear: 2016 } });
  // 模拟后端把下次触发放在明天，周年按明天的年份计算。
  const year = new Date(Date.now() + 86_400_000).getFullYear();
  await expect(app.locator(".table-row", { hasText: "结婚纪念日" })).toContainText(`第 ${year - 2016} 周年`);
});

test("新建每隔几周提醒：选择间隔、周几与起始周", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = app.locator(".form-card");
  await form.locator("input[data-shortcut='new']").fill("双周例会");
  await form.locator("select").first().selectOption({ label: "每隔几周" });
  await form.getByLabel("间隔周数").fill("2");
  await form.getByLabel("起始周").selectOption({ label: "下周" });
  await form.getByRole("button", { name: "添加提醒" }).click();
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({
    description: "双周例会",
    repeatMode: "EVERY_N_WEEKS",
    repeatOptions: { interval: 2 }
  });
  const anchor = (create.args.payload as { repeatOptions: { anchor: string } }).repeatOptions.anchor;
  expect(new Date(`${anchor}T00:00:00`).getDay()).toBe(1);
  await expect(app.locator(".table-row", { hasText: "双周例会" })).toContainText("每 2 周的周一至周五");
});

test("自然语言识别循环提醒的次数", async ({ app }) => {
  const input = app.locator(".composer-input");
  await input.fill("每天8点 吃药 共7次");
  await expect(app.locator(".composer-parse")).toContainText("每天 08:00 · 共 7 次");
  await input.press("Enter");
  const [call] = await invokeCalls(app, "create_recurring_task");
  expect(call.args.payload).toMatchObject({ description: "吃药", repeatMode: "DAILY", scheduleTime: "08:00", remainingCount: 7, endsOn: null });
});

test("管理标签与项目：重命名、合并与移除，筛选跟随", async ({ app }) => {
  const projectFilter = app.locator(".task-toolbar select[title='按项目筛选']");
  await projectFilter.selectOption({ label: "家务（1）" });
  await app.getByRole("button", { name: "管理标签" }).click();
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "管理标签与项目" }) });
  const confirm = app.locator(".modal", { has: app.locator(".modal-text") });
  const item = (name: string) => modal.locator(".label-item", { hasText: name });

  // 标签改名：已完成的待办与循环提醒也计入。
  await expect(item("#工作")).toContainText("3 条");
  await item("#工作").getByRole("button", { name: "重命名" }).click();
  await modal.getByLabel("标签的新名称").fill("#职场");
  await modal.getByRole("button", { name: "确定" }).click();
  await expect(confirm).toContainText("把 #工作 改名为 #职场？将修改 3 条待办与循环提醒。");
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(modal).toContainText("已修改 3 条");
  await expect(item("#职场")).toBeVisible();
  expect((await invokeCalls(app, "rename_tag"))[0].args).toEqual({ oldName: "工作", newName: "职场" });

  // 项目合并到已有项目，当前的项目筛选跟随。
  await item("@家务").getByRole("button", { name: "重命名" }).click();
  await modal.getByLabel("项目的新名称").fill("季度总结");
  await expect(modal.locator(".label-hint")).toHaveText("将合并到已有的 @季度总结");
  await modal.getByRole("button", { name: "合并" }).click();
  await expect(confirm).toContainText("把项目「家务」合并到已有的项目「季度总结」？将修改 2 条待办。");
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(item("@季度总结")).toContainText("3 条");
  expect((await invokeCalls(app, "rename_project"))[0].args).toEqual({ oldName: "家务", newName: "季度总结" });

  // 移除标签。
  await item("#生活").getByRole("button", { name: "移除" }).click();
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(item("#生活")).toHaveCount(0);
  expect((await invokeCalls(app, "remove_tag"))[0].args).toEqual({ name: "生活" });

  await modal.getByRole("button", { name: "确认" }).click();
  await expect(projectFilter.locator("option:checked")).toHaveText(/^季度总结/);
  await expect(taskRow(app, "买菜").locator(".task-project")).toHaveText("季度总结");
});

test("循环提醒右键设置与取消临时提醒", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const row = app.locator(".table-row", { hasText: "站会" });
  await row.click({ button: "right" });
  await app.locator(".context-menu-item", { hasText: "临时提醒…" }).click();

  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "临时提醒" }) });
  await expect(modal).toContainText("站会");
  await modal.locator("input[type='datetime-local']").fill(`${tomorrow()}T08:45`);
  // 默认替代离它最近的那一次常规提醒。
  const replace = modal.getByRole("checkbox");
  await expect(replace).toBeChecked();
  await expect(modal).toContainText("明天 09:00 的那一次不再提醒");
  await modal.getByRole("button", { name: "确认" }).click();
  await expect(modal).toBeHidden();

  const [call] = await invokeCalls(app, "set_recurring_temp_reminder");
  expect(call.args).toEqual({ id: "r-standup", at: `${tomorrow()}T08:45:00`, replaceNext: true });
  await expect(row.locator(".temp-reminder-chip")).toHaveText("临时 明天 08:45 · 替代 09:00");
  await expect(row.locator(".col-next-trigger .is-replaced")).toBeVisible();

  // 右键取消。
  await row.click({ button: "right" });
  await expect(app.locator(".context-menu-item", { hasText: "修改临时提醒（明天 08:45）" })).toBeVisible();
  await app.locator(".context-menu-item", { hasText: "取消临时提醒" }).click();
  await expect(row.locator(".temp-reminder-chip")).toHaveCount(0);
  const calls = await invokeCalls(app, "set_recurring_temp_reminder");
  expect(calls[1].args).toEqual({ id: "r-standup", at: null, replaceNext: false });
});

test("待办右键加急与取消加急", async ({ app }) => {
  const row = app.locator(".tasks-table .table-row", { hasText: "写季度报告" });
  await row.click({ button: "right" });
  await app.locator(".context-menu-item", { hasText: "加急" }).click();
  await expect(row.locator(".urgent-badge")).toHaveText("加急");
  await row.click({ button: "right" });
  await app.locator(".context-menu-item", { hasText: "取消加急" }).click();
  await expect(row.locator(".urgent-badge")).toHaveCount(0);
  const calls = await invokeCalls(app, "set_task_urgent");
  expect(calls.map(call => call.args)).toEqual([
    { id: "t-report", urgent: true },
    { id: "t-report", urgent: false },
  ]);
});

test("待办页打开便签集合", async ({ app }) => {
  await app.locator(".task-toolbar").getByRole("button", { name: "便签集合" }).click();
  expect(await invokeCalls(app, "open_todo_sticky")).toHaveLength(1);
});

test("便签集合：列表、添加、完成、打开便签与锚定", async ({ todoSticky: page }) => {
  // 有时间的按先后（过期的在前），没有时间的在后。
  await expect(page.locator(".todo-sticky-text")).toHaveText(["预约牙医", "买菜", "写季度报告", "读书笔记"]);
  await expect(page.locator(".todo-sticky-row").first()).toHaveClass(/is-overdue/);
  await expect(page.locator(".todo-sticky-count")).toContainText("4 项");

  // 单击不打开，双击打开待办的便签。
  const groceries = page.locator(".todo-sticky-row", { hasText: "买菜" });
  await groceries.click();
  expect(await invokeCalls(page, "open_sticky_note")).toHaveLength(0);
  await groceries.dblclick();
  const [open] = await invokeCalls(page, "open_sticky_note");
  // 便签放在清单旁边（v2.2.7，位置由后端计算），不再由前端传坐标。
  expect(open.args.payload).toMatchObject({ taskId: "t-groceries", besideWindow: "sticky-todo-list" });
  // 标题以库里为准（v3.2.1），不再把清单里可能过期的标题传给后端。
  expect(open.args.payload.title).toBeUndefined();
  expect(open.args.payload.focus).toBeUndefined();
  expect(open.args.payload.defaultX).toBeUndefined();

  // 输入框按自然语言新建待办，添加后打开它的便签并聚焦正文。
  const input = page.locator(".todo-sticky-input");
  await input.fill("明天下午3点 交周报 #工作");
  await input.press("Enter");
  await expect(page.locator(".todo-sticky-toast")).toContainText("已添加，明天 15:00 提醒");
  await expect(page.locator(".todo-sticky-text", { hasText: "交周报" })).toBeVisible();
  await expect(input).toHaveValue("");
  const [add] = await invokeCalls(page, "quick_add_task");
  expect(add.args.payload).toMatchObject({ description: "交周报", tags: ["工作"], reminderTime: `${tomorrow()}T15:00:00` });
  await expect.poll(async () => (await invokeCalls(page, "open_sticky_note")).length).toBe(2);
  const opened = (await invokeCalls(page, "open_sticky_note"))[1];
  expect(opened.args.payload).toMatchObject({ focus: true, besideWindow: "sticky-todo-list" });

  // 勾选后先显示勾与划线，可以撤销；再勾选则延迟后完成并从清单中移除。
  const ideas = page.locator(".todo-sticky-row", { hasText: "读书笔记" });
  const check = ideas.locator(".todo-sticky-check");
  await check.click();
  await expect(ideas).toHaveClass(/is-checked/);
  await expect(check).toHaveAttribute("aria-checked", "true");
  await check.click();
  await expect(ideas).not.toHaveClass(/is-checked/);
  await page.waitForTimeout(1100);
  expect(await invokeCalls(page, "complete_task")).toHaveLength(0);
  await check.click();
  await expect(page.locator(".todo-sticky-text", { hasText: "读书笔记" })).toHaveCount(0);
  const [complete] = await invokeCalls(page, "complete_task");
  expect(complete.args).toEqual({ id: "t-ideas" });
  // 完成不会误打开便签。
  expect(await invokeCalls(page, "open_sticky_note")).toHaveLength(2);

  // 加急：醒目标识，并写入后端。
  const report = page.locator(".todo-sticky-row", { hasText: "写季度报告" });
  await report.hover();
  await report.getByRole("button", { name: "加急：写季度报告" }).click();
  await expect(report).toHaveClass(/is-urgent/);
  await expect(report.locator(".todo-sticky-urgent-badge")).toHaveText("急");
  await expect(page.locator(".todo-sticky-count")).toContainText("1 项加急");
  const [urgent] = await invokeCalls(page, "set_task_urgent");
  expect(urgent.args).toEqual({ id: "t-report", urgent: true });

  // 拖动调整顺序：把“写季度报告”拖到最前。
  const first = page.locator(".todo-sticky-row").first();
  const reportBox = await report.boundingBox();
  const firstBox = await first.boundingBox();
  if (!reportBox || !firstBox) throw new Error("行不可见");
  await page.mouse.move(reportBox.x + 60, reportBox.y + reportBox.height / 2);
  await page.mouse.down();
  await page.mouse.move(firstBox.x + 60, firstBox.y + firstBox.height / 2, { steps: 4 });
  await page.mouse.move(firstBox.x + 60, firstBox.y + 3, { steps: 2 });
  await expect(first).toHaveClass(/is-drop-before/);
  await page.mouse.up();
  await expect(page.locator(".todo-sticky-text").first()).toHaveText("写季度报告");
  const [order] = await invokeCalls(page, "set_task_order");
  const orders = order.args.orders as Array<{ id: string; sortOrder: number }>;
  const sorted = [...orders].sort((a, b) => a.sortOrder - b.sortOrder).map(entry => entry.id);
  expect(sorted[0]).toBe("t-report");
  // 拖动不会打开便签。
  expect(await invokeCalls(page, "open_sticky_note")).toHaveLength(2);

  // 便签集合颜色：默认即绿色（v2.2.7），选绿色不写库；换成其他颜色。
  await expect(page.locator("html")).toHaveClass(/sticky-color-green/);
  await page.getByTitle("便签集合颜色").click();
  const greenOption = page.locator(".todo-sticky-color-menu").getByTitle("绿色");
  await expect(greenOption).toHaveAttribute("aria-checked", "true");
  await greenOption.click();
  expect(await invokeCalls(page, "set_todo_sticky_color")).toHaveLength(0);
  await page.getByTitle("便签集合颜色").click();
  await page.locator(".todo-sticky-color-menu").getByTitle("蓝色").click();
  await expect(page.locator("html")).toHaveClass(/sticky-color-blue/);
  await expect(page.locator("html")).not.toHaveClass(/sticky-color-green/);
  const [color] = await invokeCalls(page, "set_todo_sticky_color");
  expect(color.args).toEqual({ color: "blue" });

  // 锚定：只置顶，不锁定位置（v2.2.6 起标题栏仍可拖动）。
  await page.getByTitle("锚定便签集合（置顶，仍可拖动）").click();
  await expect(page.locator(".todo-sticky-header")).toHaveClass(/paper-note-header-pinned/);
  await expect(page.locator(".todo-sticky-header")).toHaveAttribute("data-tauri-drag-region", "");
  const [pin] = await invokeCalls(page, "set_todo_sticky_pinned");
  expect(pin.args).toEqual({ pinned: true });

  await page.getByTitle("关闭便签集合").click();
  expect(await invokeCalls(page, "close_todo_sticky")).toHaveLength(1);
});

// 单张便签窗口（v2.2.6）：输入后立刻关闭或完成，不等 5 秒自动保存。
test("便签输入后立刻关闭也会保存", async ({ page }) => {
  await openStickyNote(page, "t-ideas");
  await page.locator(".paper-note-window .ProseMirror").click();
  await page.keyboard.press("End");
  await page.keyboard.type("补充一句");
  // 不等编辑器 200ms 防抖与 5 秒自动保存，直接关闭。
  await page.getByTitle("关闭", { exact: true }).click();
  await expect.poll(async () => (await invokeCalls(page, "close_sticky_note_by_window_label")).length).toBe(1);
  const calls = await invokeCalls(page);
  const saveIndex = calls.findIndex(call => call.cmd === "save_sticky_note_content");
  const closeIndex = calls.findIndex(call => call.cmd === "close_sticky_note_by_window_label");
  expect(saveIndex).toBeGreaterThanOrEqual(0);
  expect(saveIndex).toBeLessThan(closeIndex);
  const payload = calls[saveIndex].args.payload as { taskId: string; content: string };
  expect(payload.taskId).toBe("t-ideas");
  expect(payload.content).toContain("补充一句");
});

test("便签输入后立刻标记完成也会先保存", async ({ page }) => {
  await openStickyNote(page, "t-ideas");
  await page.locator(".paper-note-window .paper-note-title-input").fill("读书笔记（已读完）");
  await page.locator(".paper-note-window .ProseMirror").click();
  await page.keyboard.press("End");
  await page.keyboard.type("结论");
  await page.getByTitle("标记完成并关闭").click();
  await expect.poll(async () => (await invokeCalls(page, "complete_task")).length).toBe(1);
  const calls = await invokeCalls(page);
  const cmds = calls.map(call => call.cmd);
  expect(cmds.indexOf("update_sticky_note_title")).toBeLessThan(cmds.indexOf("complete_task"));
  expect(cmds.indexOf("save_sticky_note_content")).toBeLessThan(cmds.indexOf("complete_task"));
  const content = calls.find(call => call.cmd === "save_sticky_note_content")!.args.payload as { content: string };
  expect(content.content).toContain("结论");
});

test("便签锚定后仍可拖动", async ({ page }) => {
  await openStickyNote(page, "t-ideas");
  await page.getByTitle("锚定便签（置顶，仍可拖动）").click();
  await expect.poll(async () => (await invokeCalls(page, "set_sticky_note_pinned_by_window_label")).length).toBe(1);
  await expect(page.locator(".paper-note-window .paper-note-header")).toHaveAttribute("data-tauri-drag-region", "");
});

// v2.2.7：“+”新建的便签由后端放在当前便签旁边，来源便签锚定时新便签也锚定（都按 besideWindow 判断）。
test("便签新增便签时带上当前窗口", async ({ page }) => {
  await openStickyNote(page, "t-ideas");
  await page.getByTitle("新增便签").click();
  await expect.poll(async () => (await invokeCalls(page, "create_sticky_note")).length).toBe(1);
  const [create] = await invokeCalls(page, "create_sticky_note");
  const payload = create.args.payload as Record<string, unknown>;
  // 模拟运行时的当前窗口标签为 main。
  expect(payload.besideWindow).toBe("main");
  expect(payload.defaultX).toBeUndefined();
  expect(payload.defaultY).toBeUndefined();
  expect(payload.title).toBe("读书笔记【拷贝】");
});

/** 切换到侧边栏中的页面，等新视图载入（视图按需加载，切换是异步的）。 */
const openTab = async (app: import("@playwright/test").Page, label: string) => {
  await app.locator(".sidebar").getByText(label, { exact: true }).click();
  await expect(app.locator(".section-title")).toHaveText(label);
};

test("分页：首页、末页与跳转到指定页", async ({ app }) => {
  await openTab(app, "提醒记录");
  const pagination = app.locator(".pagination");
  const pageLabel = pagination.locator(".pagination-page");
  await expect(pageLabel).toHaveText(/第 1 \/ \d+ 页/);
  const last = Number((await pageLabel.textContent())!.match(/\/ (\d+)/)![1]);
  expect(last).toBeGreaterThan(3);

  const jump = pagination.getByRole("textbox", { name: "跳转到第几页" });
  await jump.fill("3");
  await jump.press("Enter");
  await expect(pageLabel).toHaveText(`第 3 / ${last} 页`);
  // 超出范围跳到末页；点“跳转”按钮同样生效。
  await jump.fill("999");
  await pagination.getByRole("button", { name: "跳转" }).click();
  await expect(pageLabel).toHaveText(`第 ${last} / ${last} 页`);
  await pagination.getByRole("button", { name: "首页" }).click();
  await expect(pageLabel).toHaveText(`第 1 / ${last} 页`);
  await pagination.getByRole("button", { name: "末页" }).click();
  await expect(pageLabel).toHaveText(`第 ${last} / ${last} 页`);
});

test("提醒记录：全选本页、Shift 连选与全选筛选结果后批量删除", async ({ app }) => {
  await openTab(app, "提醒记录");
  const rows = app.locator(".records-table tbody .table-row");
  await expect(rows).toHaveCount(20);

  await app.locator(".records-table thead input[type=checkbox]").check();
  const bar = app.locator(".batch-bar");
  await expect(bar.locator(".batch-count")).toHaveText("已选 20 条");
  await app.locator(".records-table thead input[type=checkbox]").uncheck();
  await expect(bar).toHaveCount(0);

  // 勾选第 2 行后 Shift 点击第 6 行：选中 2 … 6 共 5 行；已有选中时点击行也会切换。
  await rows.nth(1).locator("input[type=checkbox]").click();
  await rows.nth(5).locator("input[type=checkbox]").click({ modifiers: ["Shift"] });
  await expect(bar.locator(".batch-count")).toHaveText("已选 5 条");
  await rows.nth(8).locator(".col-desc").click();
  await expect(bar.locator(".batch-count")).toHaveText("已选 6 条");

  // 按关键词筛选后全选筛选结果并删除。
  await bar.getByRole("button", { name: "取消选择" }).click();
  await app.getByPlaceholder("搜索提醒描述").fill("站会");
  const total = await app.evaluate(() =>
    (window as unknown as { __TAURI_MOCK__: { state: { reminderRecords: Array<{ description: string; deletedAt?: string | null }> } } })
      .__TAURI_MOCK__.state.reminderRecords.filter(item => item.description === "站会" && !item.deletedAt).length
  );
  await rows.first().locator("input[type=checkbox]").click();
  await bar.getByRole("button", { name: `全选筛选结果（${total} 条）` }).click();
  await expect(bar.locator(".batch-count")).toHaveText(`已选 ${total} 条`);
  await bar.getByRole("button", { name: "删除所选" }).click();
  await app.locator(".modal", { has: app.locator(".modal-text") }).getByRole("button", { name: "确认" }).click();

  await expect(app.locator(".records-table .table-empty-title")).toHaveText("暂无提醒记录");
  const [call] = await invokeCalls(app, "delete_reminder_records");
  expect((call.args.ids as string[]).length).toBe(total);
});

test("提醒记录：一键清理半年前的记录", async ({ app }) => {
  await openTab(app, "提醒记录");
  await app.getByRole("button", { name: "清理半年前" }).click();
  const confirm = app.locator(".modal", { has: app.locator(".modal-text") });
  await expect(confirm).toContainText("之前的 2 条提醒记录吗？");
  await confirm.getByRole("button", { name: "确认" }).click();

  const [call] = await invokeCalls(app, "delete_reminder_records_before");
  expect(call.args.before).toMatch(/^\d{4}-\d{2}-\d{2}T00:00:00$/);
  await expect(app.getByRole("button", { name: "清理半年前" })).toBeDisabled();
  await app.getByPlaceholder("搜索提醒描述").fill("去年体检");
  await expect(app.locator(".records-table .table-empty-title")).toBeVisible();
});

test("已办事项多选后批量删除", async ({ app }) => {
  await openTab(app, "已办事项");
  await app.locator(".task-toolbar").getByRole("button", { name: "多选" }).click();
  await taskRow(app, "交电费").click();
  await taskRow(app, "修自行车").click();
  const bar = app.locator(".batch-bar");
  await expect(bar.locator(".batch-count")).toHaveText("已选 2 项");
  await bar.getByRole("button", { name: "删除", exact: true }).click();
  await app.locator(".modal", { has: app.locator(".modal-text") }).getByRole("button", { name: "确认" }).click();

  await expect(taskRow(app, "交电费")).toHaveCount(0);
  await expect(taskRow(app, "修自行车")).toHaveCount(0);
  await expect(taskRow(app, "提交报销单")).toBeVisible();
  await expect(bar).toHaveCount(0);
  const [call] = await invokeCalls(app, "batch_update_tasks");
  expect(call.args).toEqual({ ids: ["t-done-1", "t-done-3"], payload: { action: "delete" } });
});

test("待办右键复制标题", async ({ app, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  await app.locator(".tasks-table .table-row", { hasText: "写季度报告" }).click({ button: "right" });
  await app.locator(".context-menu-item", { hasText: "复制标题" }).click();
  await expect.poll(() => app.evaluate(() => navigator.clipboard.readText())).toBe("写季度报告");
});

test("便签集合右键复制标题与打开便签", async ({ todoSticky: page, context }) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"]);
  const row = page.locator(".todo-sticky-row", { hasText: "买菜" });
  await row.click({ button: "right" });
  const menu = page.locator(".todo-sticky-menu");
  await menu.getByRole("menuitem", { name: "复制标题" }).click();
  await expect(page.locator(".todo-sticky-toast")).toHaveText("已复制标题");
  await expect(menu).toHaveCount(0);
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("买菜");

  await row.click({ button: "right" });
  await page.keyboard.press("Escape");
  await expect(menu).toHaveCount(0);
  await row.click({ button: "right" });
  await menu.getByRole("menuitem", { name: "打开便签" }).click();
  const [call] = await invokeCalls(page, "open_sticky_note");
  expect(call.args.payload).toMatchObject({ taskId: "t-groceries", besideWindow: "sticky-todo-list" });
});

test("v3.2.1：便签改标题、标记完成后便签集合随之刷新", async ({ todoSticky: page }) => {
  const invoke = (cmd: string, args: Record<string, unknown>) =>
    page.evaluate(
      ([name, payload]) =>
        (window as unknown as { __TAURI_INTERNALS__: { invoke: (c: string, a: unknown) => Promise<unknown> } })
          .__TAURI_INTERNALS__.invoke(name as string, payload),
      [cmd, args] as const
    );
  await expect(page.locator(".todo-sticky-row", { hasText: "买菜" })).toBeVisible();

  // 另一个便签窗口改了标题：清单显示新标题，双击打开时不带旧标题。
  await invoke("update_sticky_note_title", { payload: { taskId: "t-groceries", title: "买菜和水果" } });
  const renamed = page.locator(".todo-sticky-row", { hasText: "买菜和水果" });
  await expect(renamed).toBeVisible();
  await renamed.dblclick();
  const [open] = await invokeCalls(page, "open_sticky_note");
  expect(open.args.payload.title).toBeUndefined();

  // 便签里“标记完成并关闭”后，清单中不再显示这条待办。
  await invoke("complete_task", { id: "t-groceries" });
  await expect(page.locator(".todo-sticky-row", { hasText: "买菜和水果" })).toHaveCount(0);
});

test("v3.0.0：本地模式切换云端模式（登录 + 合并确认）与管理员账号管理", async ({ app }) => {
  // 默认标题栏显示“本地”徽标
  await expect(app.locator(".mode-badge")).toHaveText("本地");

  // 打开设置并选择“云端模式”，未登录时弹出登录框
  await app.locator('.titlebar button[title="设置"]').click();
  await app.locator(".mode-card", { hasText: "云端模式" }).click();
  await expect(app.locator(".cloud-auth-card")).toBeVisible();

  // 以管理员身份登录，自动进入“切换至云端模式”合并确认弹窗
  await app.locator('.cloud-auth-card input[placeholder="请输入用户名"]').fill("admin");
  await app.locator('.cloud-auth-card input[placeholder="请输入密码"]').fill("AdminPass123!");
  await app.locator('.cloud-auth-card button[type="submit"]').click();

  await expect(app.locator(".modal-header", { hasText: "切换至云端模式" })).toBeVisible();
  await app.locator("button", { hasText: "开始后台合并并切换" }).click();

  // 合并在后台进行：弹窗立即关闭，左上角显示合并进度与加载动效
  await expect(app.locator(".modal-header", { hasText: "切换至云端模式" })).toHaveCount(0);
  await expect(app.locator(".mode-badge")).toHaveText("正在合并 25%");
  await expect(app.locator(".mode-badge .sync-spinner")).toBeVisible();

  // 合并完成后标题栏切换为“云端 · 管理员”
  await expect(app.locator(".mode-badge")).toHaveText("云端 · 管理员");
  await expect(app.locator(".mode-badge .sync-spinner")).toHaveCount(0);

  // 点击“立即同步”：左上角切换为“同步中…”并带动效，结束后恢复
  await app.locator('.titlebar button[title="立即与云端同步"]').click();
  await expect(app.locator(".mode-badge")).toHaveText("同步中…");
  await expect(app.locator(".mode-badge")).toHaveText("云端 · 管理员");

  // v3.2.1：点击左上角“云端 · 用户名”徽标同样触发一次同步，而不是打开设置
  const syncCallsBefore = (await invokeCalls(app, "cloud_sync_now")).length;
  await app.locator(".mode-badge").click();
  await expect(app.locator(".mode-badge")).toHaveText("同步中…");
  await expect(app.locator(".mode-badge")).toHaveText("云端 · 管理员");
  expect((await invokeCalls(app, "cloud_sync_now")).length).toBe(syncCallsBefore + 1);
  await expect(app.locator(".modal-header", { hasText: "应用设置" })).toHaveCount(0);

  // 管理员可在设置中打开“账号管理”并新建用户
  await app.locator('.titlebar button[title="设置"]').click();
  await app.locator("button", { hasText: "账号管理" }).click();
  await expect(app.locator(".modal-header", { hasText: "账号管理（管理员）" })).toBeVisible();
  await app.locator("button", { hasText: "+ 新建账号" }).click();
  await app.locator('.admin-subcard input[placeholder*="2-64"]').fill("charlie");
  await app.locator('.admin-subcard input[placeholder*="可选"]').fill("查理");
  await app.locator('.admin-subcard button[type="submit"]').click();
  await expect(app.locator(".admin-user-list")).toContainText("charlie");
});
