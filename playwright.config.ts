import { defineConfig, devices } from "@playwright/test";

// 端到端测试：在浏览器中运行主窗口，Tauri 运行时由 e2e/tauri-mock.js 模拟（见 e2e/fixtures.ts）。
const PORT = 5199;

// 测试代码（Node）与浏览器必须在同一时区，否则用例里算出的“明天”与页面上的“明天”可能差一天
// （例如本机在太平洋时区的晚上，上海已是第二天）。工作进程继承这里设置的 TZ。
const TIME_ZONE = "Asia/Shanghai";
process.env.TZ = TIME_ZONE;

export default defineConfig({
  testDir: "e2e",
  fullyParallel: true,
  forbidOnly: !!process.env.CI,
  retries: 0,
  reporter: process.env.CI ? [["list"], ["html", { open: "never" }]] : "list",
  use: {
    baseURL: `http://127.0.0.1:${PORT}`,
    locale: "zh-CN",
    timezoneId: TIME_ZONE,
    viewport: { width: 1200, height: 800 },
    trace: "retain-on-failure"
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1200, height: 800 } } }],
  webServer: {
    command: `pnpm exec vite --port ${PORT} --strictPort --host 127.0.0.1`,
    url: `http://127.0.0.1:${PORT}`,
    reuseExistingServer: !process.env.CI,
    timeout: 60_000
  }
});
