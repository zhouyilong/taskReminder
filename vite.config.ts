/// <reference types="vitest/config" />
import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";
import { resolve } from "path";

// 使用多入口以支持通知、全屏提醒效果、快速添加、便签与待办清单便签窗口
export default defineConfig({
  // Use relative asset paths so packaged desktop builds can always resolve JS/CSS.
  base: "./",
  plugins: [vue()],
  server: {
    host: "127.0.0.1",
    port: 5173,
    strictPort: true,
    // Avoid exhausting inotify watches when Rust toolchain lives under the repo
    watch: {
      ignored: ["**/.dev/**", "**/src-tauri/target/**"]
    }
  },
  // 单元测试只跑 src 与 scripts 下的用例；e2e/ 由 Playwright 运行（pnpm e2e）。
  test: {
    include: ["src/**/*.spec.ts", "scripts/**/*.spec.mjs"],
    // 样式默认被替换成空内容；skin.spec.ts 要读这两个文件里的令牌。
    css: { include: [/src\/(styles|skins)\.css/] }
  },
  build: {
    target: process.env.TAURI_ENV_PLATFORM === "windows" ? "chrome105" : "safari13",
    rollupOptions: {
      input: {
        standalone: resolve(__dirname, "standalone.html"),
        main: resolve(__dirname, "index.html"),
        notification: resolve(__dirname, "notification.html"),
        attention: resolve(__dirname, "attention.html"),
        call: resolve(__dirname, "call.html"),
        screenshot: resolve(__dirname, "screenshot.html"),
        quickAdd: resolve(__dirname, "quick-add.html"),
        stickyNoteItem: resolve(__dirname, "sticky-note-item.html"),
        stickyTodoList: resolve(__dirname, "sticky-todo-list.html"),
        stickyFamily: resolve(__dirname, "sticky-family.html")
      }
    }
  }
});
