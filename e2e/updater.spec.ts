import { type Page } from "@playwright/test";
import { expect, invokeCalls, openStickyNote, test } from "./fixtures";
import type { ReleaseInfo, UpdaterSnapshot } from "../src/types";

type UpdaterMock = {
  state: { updater: UpdaterSnapshot; latestRelease: ReleaseInfo; cloud: Record<string, unknown> };
  emit(event: string, payload: unknown): void;
  setUpdaterStatus(patch: Partial<UpdaterSnapshot>): void;
};

const release: ReleaseInfo = {
  id: "41672844-514c-4458-bb72-710eb1e13e1e", version: "3.0.3", platform: "windows-x86_64",
  fileName: "TaskReminderApp_3.0.3_x64_zh-CN.msi", fileSize: 2048, sha256: "ab".repeat(32),
  notes: "改进便签保存", publishedAt: "2026-11-28T06:00:00Z", downloadUrl: "/api/v1/updates/download/package"
};

const checkSection = (page: Page) => page.locator("#software-update-settings");

test("manual download can be cancelled and can become ready without installing", async ({ app }) => {
  await app.evaluate(candidate => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    mock.state.latestRelease = candidate;
  }, release);
  await app.getByRole("button", { name: "设置", exact: true }).click();
  const settings = checkSection(app);
  const automatic = settings.getByRole("checkbox", { name: /自动更新/ });
  await expect(automatic).toBeChecked();
  await automatic.uncheck();
  await app.locator(".modal").filter({ hasText: "应用设置" }).getByRole("button", { name: "确认", exact: true }).click();
  await expect.poll(async () => (await invokeCalls(app, "save_settings")).at(-1)?.args).toMatchObject({
    settings: { autoUpdateEnabled: false }
  });
  await app.getByRole("button", { name: "设置", exact: true }).click();

  await settings.getByRole("button", { name: "检查更新", exact: true }).click();
  await expect(settings.getByText("改进便签保存")).toBeVisible();
  await settings.getByRole("button", { name: "下载更新", exact: true }).click();
  await expect(settings.getByRole("progressbar")).toBeVisible();
  await expect(app.locator(".release-banner")).toHaveCount(0);
  await settings.getByRole("button", { name: "取消下载" }).click();
  await expect(settings.getByRole("button", { name: "下载更新", exact: true })).toBeVisible();
  await settings.getByRole("button", { name: "下载更新", exact: true }).click();
  await app.evaluate(() => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    mock.setUpdaterStatus({ phase: "ready", downloadedBytes: mock.state.latestRelease.fileSize });
  });
  await expect(settings.getByRole("button", { name: "立即更新并重启" })).toBeVisible();
  expect(await invokeCalls(app, "install_ready_update")).toHaveLength(0);
});

test("ready banner persists across tabs, collapses, and requires confirmation", async ({ app }) => {
  await expect.poll(async () => (await invokeCalls(app, "get_updater_status")).length).toBeGreaterThan(0);
  await app.evaluate(candidate => {
    (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__
      .setUpdaterStatus({ phase: "ready", release: candidate });
  }, release);
  const banner = app.locator(".release-banner");
  await expect(banner.getByText(/v3.0.3 已下载完成/)).toBeVisible();
  await app.setViewportSize({ width: 880, height: 760 });
  await app.getByRole("button", { name: "切换主题" }).click();
  await expect(app.locator(".app")).toHaveClass(/light-theme/);
  await expect(banner.getByRole("button", { name: "立即更新", exact: true })).toBeVisible();
  await app.getByRole("button", { name: "日历", exact: true }).click();
  await expect(banner).toBeVisible();
  await banner.getByRole("button", { name: "稍后" }).click();
  const capsule = app.getByRole("button", { name: "更新就绪 v3.0.3" });
  await expect(banner).toHaveCount(0);
  await capsule.click();
  await banner.getByRole("button", { name: "更新内容" }).click();
  await expect(app.locator(".modal").getByText(release.notes)).toBeVisible();
  await app.locator(".modal").getByRole("button", { name: "关闭", exact: true }).click();
  await banner.getByRole("button", { name: "立即更新", exact: true }).click();
  const dialog = app.locator(".modal").filter({ hasText: "确认软件更新" });
  await expect(dialog.getByText(/应用将退出并开始安装/)).toBeVisible();
  expect(await invokeCalls(app, "install_ready_update")).toHaveLength(0);
  await dialog.getByRole("button", { name: "确认安装并重启" }).click();
  await expect.poll(async () => (await invokeCalls(app, "install_ready_update")).at(-1)?.args)
    .toEqual({ releaseId: release.id });
});

test("administrator can upload, edit, take down and delete an MSI", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await expect(app.getByRole("button", { name: "更新包管理" })).toHaveCount(0);
  await app.evaluate(() => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    Object.assign(mock.state.cloud, { loggedIn: true, role: "admin", username: "admin", userId: "u-admin" });
    mock.emit("cloud-status", mock.state.cloud);
  });
  await app.getByRole("button", { name: "更新包管理" }).click();
  const manager = app.locator(".modal").filter({ hasText: "更新包管理" });
  await manager.getByRole("button", { name: "选择 MSI 安装包" }).click();
  await expect(manager.getByLabel("版本号")).toHaveValue("3.0.3");
  await manager.getByLabel("更新说明", { exact: true }).fill("测试版说明");
  await manager.getByRole("button", { name: "上传更新包" }).click();
  await expect(manager.getByText("当前最新")).toBeVisible();
  await manager.getByRole("button", { name: "编辑说明" }).click();
  const editor = app.locator(".modal").filter({ hasText: "编辑更新说明" });
  await editor.getByRole("textbox").fill("已更新的说明");
  await editor.getByRole("button", { name: "保存说明" }).click();
  await expect(manager.getByText("已更新的说明")).toBeVisible();
  await manager.getByRole("button", { name: "下架", exact: true }).click();
  await expect(manager.getByText("已下架")).toBeVisible();
  await manager.getByRole("button", { name: "删除", exact: true }).click();
  const confirmation = app.locator(".modal").filter({ hasText: "删除更新包" });
  await expect(confirmation.getByText(/确定删除 v3.0.3/)).toBeVisible();
  await confirmation.getByRole("button", { name: "确认删除" }).click();
  await expect(manager.getByText("暂无更新包")).toBeVisible();
});

test("open sticky flushes pending edits before acknowledging installer exit", async ({ page }) => {
  await openStickyNote(page, "updater-sticky", "旧内容");
  const editor = page.locator(".paper-note-window .ProseMirror");
  await editor.fill("退出前保存的新内容");
  await page.evaluate(() => {
    (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__.emit("updater-prepare-quit", "quit-1");
  });
  await expect.poll(async () => (await invokeCalls(page, "acknowledge_updater_quit")).at(-1)?.args)
    .toEqual({ id: "quit-1", saved: true });
  const calls = await invokeCalls(page);
  const saved = calls.findIndex(call => call.cmd === "save_sticky_note_content"
    && JSON.stringify(call.args).includes("退出前保存的新内容"));
  expect(saved).toBeGreaterThan(-1);
  expect(saved).toBeLessThan(calls.findIndex(call => call.cmd === "acknowledge_updater_quit"));
});
