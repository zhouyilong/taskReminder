# Web 管理后台指南（`admin-web/`）

仓库总指南在根目录 `AGENTS.md`；这里是后台专属的结构与约定（文中 `src/api/`、`src/views/` 等目录指 `admin-web/src/` 下；`src/styles.css`、`src/emoji.ts`、`src/qrLogin.ts` 指桌面端文件）。

- pnpm workspace 成员，Vue 3 + Vite + vue-router（hash 路由、`base: "./"`），无第三方 UI 库；由维护者构建后自行用 Nginx 部署到**不对外公开的私密机器**（参考配置见 `admin-web/README.md`）。
- **与客户端、服务端镜像完全解耦**：桌面端不得出现任何指向后台的入口、链接或地址；`server/Dockerfile` 与镜像工作流不构建、不托管后台。
- 结构：`src/api/`（`client.ts` 统一请求、401 自动续期、`authorizedFetch` 读原始流；`endpoints.ts` 全部接口）、`src/composables/`（`useAuth` 令牌只存内存 + 刷新令牌存 `sessionStorage`、`usePagedList`、`useSelection`、`useBatchAction`、`useConfirm`、`useToast`、`useTheme`、`useChatConsole`）、`src/views/`（概览、账号、账号详情、角色、数据维护、更新包、审计、在线聊天（v3.2.5，以当前账号收发 + 事件调试面板）、聊天文件（v3.2.6，权限点 `chat_files.manage`）、工作台应用（v3.2.8，权限点 `workbench.manage`）、个人中心、登录、强制改密）、`src/components/data/`（待办、循环提醒、提醒记录、回收站面板）、`src/utils/`（纯函数 + `*.spec.ts`）。
- 设计令牌维护在 `admin-web/src/styles/tokens.css`，命名与取值同 `src/styles.css`（改桌面端令牌时同步）。
- 与桌面端共用的纯函数（v3.2.7）：`admin-web/src/utils/emoji.ts`、`utils/qrLogin.ts` 只是转出 `src/emoji.ts`、`src/qrLogin.ts`，构建时一起打包；这两个文件不得引用 Tauri 或桌面端其他模块。后台聊天图片 / 文件：`utils/chatFiles.ts`（类型预判、大小校验、`crypto.subtle` 不可用时跳过秒传）、`utils/chatMedia.ts`（图片按 SHA-256 缓存成 `data:` 地址）、`components/ChatAttachment.vue`、`ChatEmojiPicker.vue`、`QrLoginPanel.vue`。
- 登录页（v3.2.15）：服务端声明 `auth.qr` 时默认显示“扫码登录”（每次打开都从扫码开始，不记住上次选择），可切换“账号密码”；健康接口返回前显示加载占位。
- 构建时 `VITE_API_BASE_URL` 指定接口前缀（默认 `/api/v1`，由 Nginx 反向代理）；后台登录的设备 ID 以 `web-console-` 开头（服务端据此审计后台登录）。
- **部署以 `docs/guide/admin-web-deploy.md` 为准**：线上挂在 Nginx 子路径 `/task-admin/`，打包必须用 `VITE_API_BASE_URL=./api/v1 pnpm admin:build`（默认的 `/api/v1` 会把请求发到站点根路径），包内容为 `dist/` 下的文件（`tar -czf … -C admin-web/dist .`）。事件流 `/task-admin/api/v1/sync/events` 须单独关闭 Nginx 缓冲（v3.2.5 在线聊天依赖）。部署的 CSP 为 `img-src 'self' data:`，后台显示接口取回的图片要转成 `data:` 地址（不要用 `blob:`）。改动部署方式时同步更新该指南。
