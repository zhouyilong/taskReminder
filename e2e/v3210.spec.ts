import { expect, invokeCalls, test } from "./fixtures";

// v3.2.10：本地接口的物品管理访问范围。只断言界面与 invoke 参数。

test("本地接口：物品管理访问范围默认不允许，开放家庭时先确认", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "AI 与本地接口" }).click();
  const section = app.locator("#local-api-settings");
  await section.getByText("启用本地接口").click();
  await expect(section).toContainText("运行中");
  await expect(section.getByRole("radio", { name: "物品管理：不允许" })).toBeChecked();
  await expect(section).toContainText("AI 不能访问物品管理");

  // 仅个人空间：直接保存（本地模式下提示暂不可用）。
  await section.getByRole("radio", { name: "仅个人空间" }).check();
  let calls = await invokeCalls(app, "save_local_api_config");
  expect(calls.at(-1)!.args.config).toMatchObject({ inventoryScope: "personal" });
  await expect(section).toContainText("当前为本地模式");

  // 个人空间和家庭：先确认；取消时保持原来的选择。
  await section.getByRole("radio", { name: "个人空间和家庭" }).click();
  const confirm = app.locator(".modal", { hasText: "允许 AI 访问家庭的物品" });
  await expect(confirm).toContainText("经本地 AI");
  await confirm.getByRole("button", { name: "取消" }).click();
  await expect(section.getByRole("radio", { name: "仅个人空间" })).toBeChecked();
  calls = await invokeCalls(app, "save_local_api_config");
  expect(calls.at(-1)!.args.config).toMatchObject({ inventoryScope: "personal" });

  await section.getByRole("radio", { name: "个人空间和家庭" }).click();
  await confirm.getByRole("button", { name: "确认" }).click();
  await expect(section.getByRole("radio", { name: "个人空间和家庭" })).toBeChecked();
  calls = await invokeCalls(app, "save_local_api_config");
  expect(calls.at(-1)!.args.config).toMatchObject({ inventoryScope: "all" });
});
