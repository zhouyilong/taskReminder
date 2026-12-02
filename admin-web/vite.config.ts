import { defineConfig } from "vitest/config";
import vue from "@vitejs/plugin-vue";

// Web 管理后台为独立静态站点：使用相对路径，可部署在 Nginx 任意子路径下。
// 开发时把 /api 代理到本地云端服务（可用 TASKREMINDER_DEV_SERVER 覆盖）。
const devServer = process.env.TASKREMINDER_DEV_SERVER || "http://127.0.0.1:8080";

export default defineConfig({
  base: "./",
  plugins: [vue()],
  server: {
    port: 5180,
    proxy: {
      "/api": { target: devServer, changeOrigin: true }
    }
  },
  build: {
    target: "es2020",
    outDir: "dist",
    emptyOutDir: true
  },
  test: {
    include: ["src/**/*.spec.ts"]
  }
});
