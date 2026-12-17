import { expect, invokeCalls, openRecurringForm, test } from "./fixtures";

// 循环提醒的新建与编辑共用弹窗。

test.beforeEach(async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  await expect(app.locator(".section-title").first()).toHaveText("循环提醒");
});

test("Ctrl+N 打开新建弹窗并聚焦描述，缺少描述时在弹窗内提示", async ({ app }) => {
  await app.keyboard.press("Control+n");
  const modal = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "新建循环提醒" }) });
  const description = modal.getByPlaceholder("输入提醒描述");
  await expect(description).toBeFocused();
  await expect(modal.locator(".recurring-preview")).toContainText("接下来");
  await expect(modal.getByRole("button", { name: "删除" })).toHaveCount(0);

  await modal.getByRole("button", { name: "添加提醒" }).click();
  await expect(modal.getByRole("alert")).toHaveText("请填写提醒描述");
  expect(await invokeCalls(app, "create_recurring_task")).toHaveLength(0);
  await description.fill("喝水");
  await expect(modal.getByRole("alert")).toHaveCount(0);

  await app.keyboard.press("Escape");
  await expect(modal).toHaveCount(0);
});

test("各模式下标签列与控件列都对齐，内容不横向溢出", async ({ app }) => {
  await app.setViewportSize({ width: 1000, height: 650 });
  const modal = await openRecurringForm(app);
  await modal.getByRole("button", { name: "更多选项" }).click();
  const modes = await modal.locator("#recurring-mode option").evaluateAll(list => list.map(item => (item as HTMLOptionElement).value));
  expect(modes.length).toBeGreaterThan(10);
  for (const mode of modes) {
    await modal.locator("#recurring-mode").selectOption(mode);
    const layout = await modal.evaluate(root => {
      const lefts = (selector: string) => [
        ...new Set([...root.querySelectorAll(selector)].map(item => Math.round(item.getBoundingClientRect().left)))
      ];
      const body = root.querySelector(".modal-body")!;
      return {
        labels: lefts(".form-grid-label").length,
        controls: lefts(".form-grid-control > :first-child").length,
        overflow: body.scrollWidth - body.clientWidth
      };
    });
    expect(layout, mode).toEqual({ labels: 1, controls: 1, overflow: 0 });
  }
});

test("窗口较矮时展开更多选项，内容直接滚到可见处", async ({ app }) => {
  await app.setViewportSize({ width: 1000, height: 560 });
  const modal = await openRecurringForm(app);
  await modal.locator("#recurring-mode").selectOption("YEARLY");
  await modal.getByRole("button", { name: "更多选项" }).click();
  await expect(modal.getByRole("checkbox", { name: "生成便签待办" })).toBeInViewport({ ratio: 1 });
});

test("编辑时设置过更多选项就自动展开，收起后写明已设置的项", async ({ app }) => {
  const modal = await openRecurringForm(app);
  const more = modal.getByRole("button", { name: "更多选项" });
  await expect(more).toHaveAttribute("aria-expanded", "false");
  await expect(more).toContainText("休息时段、仅法定工作日、结束条件");
  await modal.getByPlaceholder("输入提醒描述").fill("吃药");
  await modal.locator("#recurring-mode").selectOption("DAILY");
  await more.click();
  await modal.getByLabel("提醒次数").fill("7");
  await more.click();
  await expect(more).toContainText("已设置：结束条件");
  await modal.getByRole("button", { name: "添加提醒" }).click();
  await expect(modal).toHaveCount(0);

  await app.locator(".table-row", { hasText: "吃药" }).dblclick();
  const editor = app.locator(".modal", { has: app.locator(".modal-header", { hasText: "编辑循环提醒" }) });
  await expect(editor.getByRole("button", { name: "更多选项" })).toHaveAttribute("aria-expanded", "true");
  await expect(editor.getByLabel("提醒次数")).toHaveValue("7");
  await expect(editor.getByRole("button", { name: "删除" })).toBeVisible();
});
