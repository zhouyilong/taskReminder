import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { expect, invokeCalls, openRecurringForm, test } from "./fixtures";

// v3.2.3：本地接口设置、循环提醒“仅法定工作日生效”、登录失效原因。只断言界面与 invoke 参数。

const MOCK_SOURCE = readFileSync(fileURLToPath(new URL("./tauri-mock.js", import.meta.url)), "utf8");

test("设置页开启本地接口、复制 Claude Code 命令与调整权限", async ({ app }) => {
  await app.context().grantPermissions(["clipboard-read", "clipboard-write"]);
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "AI 与本地接口" }).click();
  const section = app.locator("#local-api-settings");
  await expect(section).toContainText("已关闭");

  await section.getByText("启用本地接口").click();
  await expect(section).toContainText("运行中 · http://127.0.0.1:18630");
  const [enable] = await invokeCalls(app, "save_local_api_config");
  expect(enable.args.config).toEqual({ enabled: true, port: 18630, allowWrite: true, allowDelete: true, inventoryScope: "none", readingScope: "none", familyScope: "none" });

  await section.getByRole("button", { name: "复制 Claude Code 命令" }).click();
  await expect(section).toContainText("已复制");
  const copied = await app.evaluate(() => navigator.clipboard.readText());
  expect(copied).toBe(
    'claude mcp add --transport http task-reminder http://127.0.0.1:18630/mcp --header "Authorization: Bearer trk_mocktoken0123456789abcdef"'
  );

  // 令牌默认遮罩，点“显示”后可见。
  await expect(section.locator(".local-api-token")).not.toContainText("mocktoken");
  await section.getByRole("button", { name: "显示" }).click();
  await expect(section.locator(".local-api-token")).toHaveText("trk_mocktoken0123456789abcdef");

  // 关闭“允许修改”后，“允许删除”不可用。
  await section.getByText("允许修改").click();
  const calls = await invokeCalls(app, "save_local_api_config");
  expect(calls[calls.length - 1].args.config).toMatchObject({ allowWrite: false });
  await expect(section.getByRole("checkbox", { name: "允许删除" })).toBeDisabled();
  await expect(section).toContainText("只读：AI 只能查询");

  // 端口：无效时不能应用，有效时保存。
  const port = section.getByLabel("本地接口端口");
  await port.fill("80");
  await expect(section.getByRole("button", { name: "应用" })).toBeDisabled();
  await port.fill("19000");
  await section.getByRole("button", { name: "应用" }).click();
  await expect(section).toContainText("运行中 · http://127.0.0.1:19000");
});

test("循环提醒勾选仅法定工作日生效", async ({ app }) => {
  await app.locator(".sidebar").getByText("循环提醒").click();
  const form = await openRecurringForm(app);
  await form.getByPlaceholder("输入提醒描述").fill("周例会");
  await form.locator("select").first().selectOption({ label: "每周固定时间" });
  await form.getByRole("button", { name: "更多选项" }).click();
  await form.getByText("仅法定工作日生效").click();
  await expect(form).toContainText("遇法定节假日和周末跳过");
  await form.getByRole("button", { name: "添加提醒" }).click();
  const [create] = await invokeCalls(app, "create_recurring_task");
  expect(create.args.payload).toMatchObject({ repeatMode: "WEEKLY", repeatOptions: { workdayOnly: true } });
  await expect(app.locator(".table-row", { hasText: "周例会" })).toContainText("· 仅工作日");

  // 法定工作日模式本身已按工作日计算，不显示该选项。
  await openRecurringForm(app);
  await form.locator("select").first().selectOption({ label: "法定工作日" });
  await form.getByRole("button", { name: "更多选项" }).click();
  await expect(form.getByText("结束条件")).toBeVisible();
  await expect(form.getByText("仅法定工作日生效")).toHaveCount(0);
});

test("需要重新登录时说明登录失效的原因", async ({ page }) => {
  const seed = {
    cloud: {
      mode: "cloud",
      state: "auth_required",
      loggedIn: false,
      error: "登录会话已失效，请重新登录",
      authLostReason: "登录会话已失效，请重新登录（2026-12-08T09:30:00）"
    }
  };
  await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${MOCK_SOURCE}` });
  await page.goto("/");
  await expect(page.locator(".cloud-auth-overlay .cloud-banner").first()).toHaveText(
    "登录已失效：登录会话已失效，请重新登录（2026-12-08T09:30:00）"
  );
});
