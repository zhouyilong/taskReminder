import { test as base, expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const MOCK_PATH = fileURLToPath(new URL("./tauri-mock.js", import.meta.url));

export interface InvokeCall {
  cmd: string;
  args: Record<string, unknown>;
}

/** 每个页面在脚本执行前注入 Tauri 运行时模拟。`todoSticky` 打开便签集合窗口（v2.2.4，v3.2.3 改名）。 */
export const test = base.extend<{ app: Page; todoSticky: Page; mockPlatform: string }>({
  /** 固定页面看到的平台，用例文件里 `test.use({ mockPlatform: "Linux x86_64" })`（v3.2.31）。 */
  mockPlatform: ["", { option: true }],
  page: async ({ page, mockPlatform }, use) => {
    if (mockPlatform) {
      await page.addInitScript(value => {
        (window as unknown as { __TAURI_MOCK_PLATFORM__: string }).__TAURI_MOCK_PLATFORM__ = value;
      }, mockPlatform);
    }
    await use(page);
  },
  todoSticky: async ({ page }, use) => {
    await page.addInitScript({ path: MOCK_PATH });
    await page.goto("/sticky-todo-list.html");
    await expect(page.locator(".todo-sticky")).toBeVisible();
    await use(page);
  },
  app: async ({ page }, use) => {
    await page.addInitScript({ path: MOCK_PATH });
    await page.addInitScript(() => {
      try {
        localStorage.setItem("activeTab", "tasks");
      } catch {
        // 忽略
      }
    });
    await page.goto("/");
    await expect(page.locator(".app-shell, #app > *").first()).toBeVisible();
    await use(page);
  }
});

/** 打开单张便签窗口（`sticky-note-item.html?noteId=...`，v2.2.6），等编辑器就绪。 */
export const openStickyNote = async (page: Page, noteId: string, stickyContent?: string) => {
  if (stickyContent === undefined) {
    await page.addInitScript({ path: MOCK_PATH });
  } else {
    const seed = { tasks: [{ id: noteId, description: "测试便签", status: "PENDING", stickyContent }] };
    await page.addInitScript({ content: `window.__TAURI_MOCK_SEED__ = ${JSON.stringify(seed)};\n${readFileSync(MOCK_PATH, "utf8")}` });
  }
  await page.goto(`/sticky-note-item.html?noteId=${encodeURIComponent(noteId)}`);
  await expect(page.locator(".paper-note-window .ProseMirror")).toBeVisible();
};

/** 在循环提醒页点“新建提醒”，返回打开的弹窗。 */
export const openRecurringForm = async (page: Page) => {
  await page.locator(".section-heading").getByRole("button", { name: "新建提醒" }).click();
  const modal = page.locator(".modal", { has: page.locator(".modal-header", { hasText: "新建循环提醒" }) });
  await expect(modal).toBeVisible();
  return modal;
};

/** 读取模拟运行时记录的 invoke 调用（可按命令名过滤）。 */
export const invokeCalls = async (page: Page, cmd?: string): Promise<InvokeCall[]> => {
  const calls = await page.evaluate(() => (window as unknown as { __TAURI_MOCK__: { calls: InvokeCall[] } }).__TAURI_MOCK__.calls);
  return cmd ? calls.filter(call => call.cmd === cmd) : calls;
};

export { expect };
