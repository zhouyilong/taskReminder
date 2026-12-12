import { type Page } from "@playwright/test";
import { expect, invokeCalls, openStickyNote, test } from "./fixtures";
import type { ReleaseInfo, UpdaterSnapshot } from "../src/types";

type UpdaterMock = {
  state: {
    latestRelease: ReleaseInfo;
    cloud: Record<string, unknown>;
    settings: { autoUpdateEnabled: boolean };
  };
  emit(event: string, payload: unknown): void;
  setUpdaterStatus(patch: Partial<UpdaterSnapshot>): void;
};

const release: ReleaseInfo = {
  id: "41672844-514c-4458-bb72-710eb1e13e1e", version: "3.2.13", platform: "windows-x86_64",
  fileName: "TaskReminderApp_3.2.13_x64_zh-CN.msi", fileSize: 2048, sha256: "ab".repeat(32),
  notes: "## 改进便签保存\n\n- 关闭时立即写入", publishedAt: "2026-11-28T06:00:00Z", downloadUrl: "/api/v1/updates/download/package"
};

const checkSection = (page: Page) => page.locator("#software-update-settings");

test("manual download can be cancelled and can become ready without installing", async ({ app }) => {
  await app.evaluate(candidate => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    mock.state.latestRelease = candidate;
  }, release);
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "软件更新" }).click();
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
  await expect(app.locator(".titlebar .app-version")).not.toHaveClass(/has-update/);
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

test("ready update is a quiet titlebar badge that installs on click", async ({ app }) => {
  await expect.poll(async () => (await invokeCalls(app, "get_updater_status")).length).toBeGreaterThan(0);
  const version = app.locator(".titlebar .app-version");
  await expect(version).toHaveText("v3.2.12");
  await expect(version).not.toHaveClass(/has-update/);
  await app.evaluate(candidate => {
    (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__
      .setUpdaterStatus({ phase: "ready", release: candidate });
  }, release);

  // 不再插入全局横幅：只在版本号处高亮 + 红点，并提示可安装的新版本
  await expect(app.locator(".release-banner")).toHaveCount(0);
  await expect(version).toHaveClass(/has-update/);
  await expect(version.locator(".app-version-dot")).toBeVisible();
  await expect(version).toContainText("新版本 v3.2.13，点击安装");
  await app.getByTitle("收起菜单").click();
  await expect(app.locator(".sidebar")).toHaveClass(/collapsed/);
  await expect(version).toBeVisible();
  await app.setViewportSize({ width: 880, height: 760 });
  await app.getByRole("button", { name: "切换主题" }).click();
  await expect(app.locator(".app")).toHaveClass(/light-theme/);
  await app.getByRole("button", { name: "日历", exact: true }).click();
  await expect(version).toHaveClass(/has-update/);

  await version.click();
  const dialog = app.locator(".modal").filter({ hasText: "确认软件更新" });
  await expect(dialog.locator(".release-notes h2")).toHaveText("改进便签保存");
  await expect(dialog.locator(".release-notes li")).toHaveText("关闭时立即写入");
  await expect(dialog.getByText(/应用将退出并开始安装/)).toBeVisible();
  expect(await invokeCalls(app, "install_ready_update")).toHaveLength(0);
  await dialog.getByRole("button", { name: "确认安装并重启" }).click();
  await expect.poll(async () => (await invokeCalls(app, "install_ready_update")).at(-1)?.args)
    .toEqual({ releaseId: release.id });
  await expect(version).toContainText("正在安装");
});

test("titlebar version click checks for updates and shows download progress", async ({ app }) => {
  await expect.poll(async () => (await invokeCalls(app, "get_updater_status")).length).toBeGreaterThan(0);
  await app.evaluate(candidate => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    mock.state.latestRelease = candidate;
    mock.state.settings.autoUpdateEnabled = false;
  }, release);
  const version = app.locator(".titlebar .app-version");
  await expect(version).toHaveText("v3.2.12");
  await version.click();
  const progress = version.getByRole("progressbar", { name: "更新包下载进度" });
  await expect(progress).toBeVisible();
  await app.evaluate(() => {
    (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__.setUpdaterStatus({ downloadedBytes: 1024 });
  });
  await expect(progress).toHaveAttribute("aria-valuenow", "50");
  await expect(version).toContainText("下载中 50%");
  expect((await invokeCalls(app, "check_for_updates")).map(call => call.args)).toEqual([{ downloadIfAvailable: true }]);
  expect(await invokeCalls(app, "download_update")).toHaveLength(0);
  await expect(app.locator(".modal").filter({ hasText: "应用设置" })).toHaveCount(0);
  await app.evaluate(() => {
    (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__.setUpdaterStatus({ phase: "ready", downloadedBytes: 2048 });
  });
  await expect(version).toContainText("新版本 v3.2.13，点击安装");
  await expect(progress).toHaveCount(0);
});

test("version information renders Markdown on a platform without an installer", async ({ app }) => {
  await expect.poll(async () => (await invokeCalls(app, "get_updater_status")).length).toBeGreaterThan(0);
  await app.evaluate(candidate => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    mock.state.latestRelease = candidate;
    mock.setUpdaterStatus({ platformSupported: false });
  }, { ...release, notes: [
    "版本说明", "========", "", "- **便签**", "  - 已修复", "",
    "| 平台 | 状态 |", "| --- | --- |", "| Windows | 就绪 |", "",
    "[发布文档][docs] [无效链接](javascript:alert%281%29)", "", "[docs]: https://example.com/releases", "",
    "<img src=x onerror=alert(1)>"
  ].join("\r\n") });
  await app.locator(".titlebar .app-version").click();
  const notes = app.locator(".modal .release-notes");
  await expect(notes.getByRole("heading", { name: "版本说明" })).toBeVisible();
  await expect(notes.locator("li ul li")).toHaveText("已修复");
  await expect(notes.getByRole("table").getByRole("cell", { name: "Windows" })).toBeVisible();
  await expect(notes.getByRole("link")).toHaveCount(1);
  await expect(notes.locator("img")).toHaveCount(0);
  await notes.getByRole("link", { name: "发布文档" }).click();
  expect((await invokeCalls(app, "chat_open_link"))[0].args).toEqual({ url: "https://example.com/releases" });
});

test("administrator can upload, edit, take down and delete an MSI", async ({ app }) => {
  await app.getByRole("button", { name: "设置", exact: true }).click();
  await expect(app.getByRole("button", { name: "更新包管理" })).toHaveCount(0);
  await app.evaluate(() => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    Object.assign(mock.state.cloud, { loggedIn: true, role: "admin", username: "admin", userId: "u-admin" });
    mock.emit("cloud-status", mock.state.cloud);
  });
  await app.getByRole("tab", { name: "云端同步" }).click();
  await app.getByRole("button", { name: "更新包管理" }).click();
  const manager = app.locator(".modal").filter({ hasText: "更新包管理" });
  await manager.getByRole("button", { name: "选择 MSI 安装包" }).click();
  await expect(manager.getByLabel("版本号")).toHaveValue("3.2.12");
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
  await expect(confirmation.getByText(/确定删除 v3.2.12/)).toBeVisible();
  await confirmation.getByRole("button", { name: "确认删除" }).click();
  await expect(manager.getByText("暂无更新包")).toBeVisible();
});

test("light theme keeps updater settings, release manager and dialogs readable", async ({ app }) => {
  await app.getByRole("button", { name: "切换主题" }).click();
  await expect(app.locator("html")).toHaveClass(/light-theme/);
  await app.evaluate(candidate => {
    const mock = (window as unknown as { __TAURI_MOCK__: UpdaterMock }).__TAURI_MOCK__;
    mock.state.latestRelease = candidate;
    mock.setUpdaterStatus({ phase: "ready", release: candidate, secureTransport: false });
    Object.assign(mock.state.cloud, { loggedIn: true, role: "admin", username: "admin", userId: "u-admin" });
    mock.emit("cloud-status", mock.state.cloud);
  }, release);

  const contrastOf = (selector: string) =>
    app.locator(selector).first().evaluate(el => {
      const parse = (s: string) => {
        const m = s.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)/);
        return m ? { r: +m[1], g: +m[2], b: +m[3], a: m[4] === undefined ? 1 : +m[4] } : { r: 0, g: 0, b: 0, a: 1 };
      };
      const blend = (fg: ReturnType<typeof parse>, bg: ReturnType<typeof parse>) => ({
        r: Math.round(fg.r * fg.a + bg.r * (1 - fg.a)),
        g: Math.round(fg.g * fg.a + bg.g * (1 - fg.a)),
        b: Math.round(fg.b * fg.a + bg.b * (1 - fg.a)),
        a: 1
      });
      const lum = (c: ReturnType<typeof parse>) => {
        const [r, g, b] = [c.r, c.g, c.b].map(v => {
          const s = v / 255;
          return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
        });
        return 0.2126 * r + 0.7152 * g + 0.0722 * b;
      };
      const layers: ReturnType<typeof parse>[] = [];
      for (let cur: Element | null = el; cur; cur = cur.parentElement) {
        const bg = parse(getComputedStyle(cur).backgroundColor);
        if (bg.a > 0) layers.push(bg);
      }
      let bg = { r: 255, g: 255, b: 255, a: 1 };
      for (let i = layers.length - 1; i >= 0; i -= 1) bg = blend(layers[i], bg);
      const fg = blend(parse(getComputedStyle(el).color), bg);
      const l1 = lum(fg);
      const l2 = lum(bg);
      return (Math.max(l1, l2) + 0.05) / (Math.min(l1, l2) + 0.05);
    });

  await app.getByRole("button", { name: "设置", exact: true }).click();
  await app.getByRole("tab", { name: "软件更新" }).click();
  await expect(checkSection(app).getByText("改进便签保存")).toBeVisible();
  expect(await contrastOf("#software-update-settings dd")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf("#software-update-settings .software-release strong")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf("#software-update-settings .software-release-notes")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf("#software-update-settings .field-hint")).toBeGreaterThanOrEqual(4.5);

  await app.getByRole("tab", { name: "云端同步" }).click();
  await app.getByRole("button", { name: "更新包管理" }).click();
  const manager = app.locator(".modal").filter({ hasText: "更新包管理" });
  await manager.getByRole("button", { name: "选择 MSI 安装包" }).click();
  await manager.getByLabel("更新说明", { exact: true }).fill("浅色模式对比度验证");
  await manager.getByRole("button", { name: "上传更新包" }).click();
  await expect(manager.getByText("浅色模式对比度验证")).toBeVisible();
  expect(await contrastOf(".release-form label")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf(".release-form .release-check")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf(".release-entry strong")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf(".release-entry code")).toBeGreaterThanOrEqual(4.5);
  expect(await contrastOf(".admin-release-notes")).toBeGreaterThanOrEqual(4.5);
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
