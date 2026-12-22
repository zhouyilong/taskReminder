import { expect, invokeCalls, test } from "./fixtures";

// 配色风格：设置里点选立即生效、保存在本机，并通知其他窗口；与深浅模式互不影响。
test("切换配色风格：立即生效、重新打开后保持、可与浅色组合", async ({ app }) => {
  const html = app.locator("html");
  await expect(html).not.toHaveAttribute("data-skin", /.+/);
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "外观" }).click();
  const picker = app.getByRole("radiogroup", { name: "配色风格" });
  await expect(picker.getByRole("radio")).toHaveCount(3);
  await expect(picker.getByRole("radio", { name: /晴空/ })).toBeChecked();

  await picker.locator(".skin-option", { hasText: "松石" }).click();
  await expect(html).toHaveAttribute("data-skin", "teal");
  expect(await app.evaluate(() => localStorage.getItem("appSkin"))).toBe("teal");
  const emitted = await invokeCalls(app, "plugin:event|emit");
  expect(emitted.some(call => call.args.event === "app-skin-changed" && call.args.payload === "teal")).toBe(true);

  await app.evaluate(() => localStorage.setItem("appTheme", "light"));
  await app.reload();
  await expect(html).toHaveAttribute("data-skin", "teal");
  await expect(html).toHaveClass(/light-theme/);
  expect(await html.evaluate(element => getComputedStyle(element).getPropertyValue("--primary").trim())).toBe("#0c7565");
});

test("其他窗口切换风格后，已打开的便签集合跟着变", async ({ todoSticky }) => {
  const html = todoSticky.locator("html");
  await todoSticky.evaluate(() => (window as any).__TAURI_MOCK__.emit("app-skin-changed", "graphite"));
  await expect(html).toHaveAttribute("data-skin", "graphite");
  await todoSticky.evaluate(() => (window as any).__TAURI_MOCK__.emit("app-skin-changed", "sky"));
  await expect(html).not.toHaveAttribute("data-skin", /.+/);
});
