# 仓库指南

## 项目结构与模块组织

仓库采用前后端分离 + Rust Monorepo 结构，包含桌面客户端（Vue 3 + Tauri 2）、自托管云端服务（Axum + MySQL）与独立部署的云端 Web 管理后台（`admin-web/`）。

### 1. 前端（`src/`）
- **九个窗口入口**（新增入口需同步更新 `vite.config.ts` 多页面配置，新窗口标签还要登记到 `src-tauri/capabilities/default.json` 的 `windows`）：
  - 主窗口：`index.html` → `src/main.ts` → `src/App.vue`（外壳：标题栏、侧边栏、Tab 视图切换、全局弹窗挂载与事件监听）。
  - 提醒弹窗：`notification.html` → `src/notification.ts` → `src/NotificationApp.vue`（v3.2.4 起没有待处理提醒时也用来显示聊天“新消息”卡片；v3.2.12 起为 340 × 154 的紧凑卡片，v3.2.16 起只有一个会话且最后一条是图片时加高到 244（`CHAT_IMAGE_HEIGHT`），尺寸在 `scheduler.rs` 的 `NOTIFICATION_WIDTH` / `NOTIFICATION_HEIGHT`，改版式时用 `e2e/v3212.spec.ts` 校验内容不溢出）。
  - 全屏提醒效果：`attention.html` → `src/attention.ts` → `src/AttentionApp.vue`（每块屏幕一个透明、鼠标穿透、不可聚焦的置顶窗口，标签 `attention-<批次>-<序号>`，内容注入到 `window.__ATTENTION__`）。
  - 桌面便签：`sticky-note-item.html` → `src/stickyNoteItem.ts` → `src/StickyNoteItemApp.vue`（每张便签独立窗口，标签 `sticky-note-item-<编码后的 id>`）。
  - 快速添加：`quick-add.html` → `src/quickAdd.ts` → `src/QuickAddApp.vue`（标签 `quick-add`，由全局快捷键或托盘打开）。
  - 截图（v3.2.16）：`screenshot.html` → `src/screenshotWindow.ts` → `src/ScreenshotApp.vue`（每块屏幕一个铺满的置顶窗口，标签 `screenshot-<会话>-<序号>`，内容注入到 `window.__SCREENSHOT__`，画面另经 `screenshot_frame` 取）。滚动截图的控制面板（v3.2.17）共用这个入口：`window.__SCREENSHOT_SCROLL__` 为真时挂载 `src/ScreenshotScrollPanel.vue`。
  - 语音通话（v3.2.17）：`call.html` → `src/call.ts` → `src/CallApp.vue`（单例窗口 `call`，来电与去电共用，内容注入到 `window.__CALL__`）。
  - 便签集合（v3.2.3 前叫“待办清单便签”，内部标识沿用 `todo-sticky`）：`sticky-todo-list.html` → `src/stickyTodoList.ts` → `src/StickyTodoListApp.vue`（单例窗口 `sticky-todo-list`，列出未完成待办，双击打开对应便签）。
  - 独立窗口（v3.2.11）：`standalone.html` → `src/standalone.ts`，按窗口标签挂载 `src/StandaloneChat.vue`（标签 `chat`，单例独立聊天，复用 `ChatView`）或 `src/StandaloneTool.vue`（标签 `workbench-<应用 key>`，每个工作台应用一个窗口）；由 `open_standalone` 命令创建。v3.2.21 起右上角有 `WindowPinButton.vue`（锚定）。登录账号、服务器或模式变化时整页重新加载，不保留旧账号的内存数据。
- **`src/views/`**（Tab 定义在 `src/navigation.ts`，上次页签存 `localStorage.activeTab`；v3.2.6 起侧边栏按 `NAV_GROUPS` 分组（计划 / 任务 / 工具 + 底部 `NAV_FOOTER`），组折叠状态存 `localStorage.sidebarCollapsedGroups`，当前页所在组不能折叠；新增页签须登记到某个组或底部，单测会校验）：
  - `TodayView`（今天时间线）、`CalendarView`（月/周视图，支持拖动改期）、`TasksView`（搜索、标签/项目/优先级筛选与排序）、`QuadrantView`（四象限，拖动修改优先级与加急）、`FocusView`（番茄钟、正计时与计时记录）、`CompletedView`、`RecurringView`、`StickiesView`（便签管理）、`RecordsView`、`StatsView`（统计）、`TrashView`（回收站）、`ChatView`（在线聊天，仅云端模式显示入口）、`WorkbenchView`（工作台，v3.2.8，`App.vue` 用 `KeepAlive` 保留）。
- **`src/composables/`**（模块级单例状态）：
  - `useAppData`（核心列表、`refreshAll`、`dataVersion`）、`useCloud`（本地/云端运行模式、登录态、同步状态与模式切换流程）、`useSettings`（本机设置草稿与弹窗开关）、`useUpdater`（应用更新状态）、`useUiPrefs`（主题、缩放、透明度、侧边栏）、`useDialogs`（编辑/详情/确认弹窗）、`useItemActions`、`useSmartAdd`（自然语言新建）、`useContextMenu`、`usePagination`、`useNow`、`useSearchPalette`、`useLabelManager`、`useListSelection`（提醒记录与已办多选）、`useChat`（聊天会话、消息缓存、实时事件与断线补拉）、`useFocus`（计时快照与每秒推算）、`useReview`（回顾弹出判断与卡片数据）、`useNavigation`（跨组件请求切换页签）、`useWorkbench`（工作台目录、常用、最近使用与已打开标签，按账号分开缓存在本地存储，v3.2.8）。
- **`src/components/`**（可复用组件）：
  - 外壳与全局弹窗：`AppTitlebar.vue`、`AppSidebar.vue`、`Modal.vue`、`SharedDialogs.vue`（`ConfirmModal`（全局确认框，`confirmAction` 的 `option` 为可选勾选项，独立聊天窗口也挂一份）、`TaskEditModal`、`RecurringEditModal`（循环提醒新建与编辑共用，`openRecurringCreator` / `openRecurringEditor` 打开）、`RecurringTempModal`、详情、`ContextMenu`）、`SettingsModal.vue`、`DataModal.vue`、`SearchPalette.vue`（`Ctrl+K`）、`TagProjectManager.vue`。
  - 回顾：`ReviewModal.vue`（今日回顾 / 每周回顾卡片，v3.2.2）。
  - 设置分组：`SoftwareUpdateSettings.vue`（软件更新）、`LocalApiSettings.vue`（AI 与本地接口，v3.2.3，改动立即保存）。v3.2.6 起设置弹窗按 `src/settingsTabs.ts` 分页（上次分页存 `localStorage.settingsTab`），外部跳转用 `useSettings().openSettings(分页)`；模板里直接绑定点击事件时要写 `openSettings()`（否则事件对象会被当成分页参数）。
  - 云端与账号：`CloudAuthOverlay.vue`（云端登录拦截层，v3.2.7 起可切换“扫码登录”：`CloudQrLoginPanel.vue` + `QrCode.vue`）、`ModeSwitchModal.vue`（本地/云端切换与合并确认）、`AccountProfileModal.vue`（昵称与改密）、`AdminUsersModal.vue`（管理员账号管理）、`AdminReleasesModal.vue`（更新包管理）。
  - 聊天（v3.1.1）：`ChatThread.vue`、`ChatMessageContent.vue`、`ChatContactPicker.vue`、`ChatCreateGroupModal.vue`、`ChatGroupModal.vue`、`ChatSearchPanel.vue`（历史消息搜索，v3.2.4）、`ChatAttachmentView.vue`（图片 / 文件，v3.2.6）、`ChatEmojiPicker.vue`（表情，数据在 `src/emoji.ts`）；样式在 `src/chat.css`（由 `App.vue` 引入）；图片对象 URL 缓存在 `src/chatFileCache.ts`（按 SHA-256 复用，账号切换时清空）；头像 `ChatAvatar.vue` / `AvatarEditModal.vue`（v3.2.16，缓存在 `src/avatarCache.ts`）；v3.2.17：`ChatPinBar.vue`（置顶条）、`ChatFavoritesModal.vue`（我的收藏）、`ChatForwardModal.vue`（转发，消息与收藏共用）、`ChatSnow.vue`（下雪特效）；`ChatSettingsModal.vue`（聊天设置，v3.2.19：弹出提醒、显示消息内容、从提醒打开时用主窗口、提示音、特效，新的聊天开关都加在这里）。
  - 图片查看器 `ImageViewer.vue`（v3.2.16 从聊天拆出，类型在 `src/imageViewer.ts`）：缩放、拖动、切换、复制与另存，地址与操作由调用方给；聊天经 `ChatImageViewer.vue`、收纳经 `PhotoViewer.vue` 使用，新的图片预览也用它。
  - 工作台（v3.2.8）：`components/workbench/AppIcon.vue`（圆角方块 + `--app-<色>-bg` 色板 + 内置线性图标）、`FavoritesManager.vue`（管理常用）、`WorkbenchSettings.vue`（工作台设置：标签上限与所有应用的打开方式，v3.2.15）。
  - 更新日志：`ChangelogModal.vue`（v3.2.4，状态在 `useChangelog`，数据由 `src/changelog.ts` 在构建时打包 `docs/release-notes/v*.md`）。
  - 更新与 Markdown 展示（v3.1.2）：`UpdateDialogs.vue`（版本说明与安装确认，挂在 `App.vue`）、`MarkdownView.vue`（只读渲染版本说明，解析在 `src/markdownView.ts`，不用 `v-html`）。
  - 业务控件：`MarkdownNoteEditor.vue`（Milkdown Crepe，`card`/`ghost` 两种样式，200ms 防抖，提交前必须先调 `flush()`；`focus()` 将光标移至末尾）、`RecurringFields.vue`（循环规则）、`RecurringMoreFields.vue`（“更多选项”：休息时段、仅工作日、结束条件、生成待办；可用项须与 `recurring.ts::recurringMoreOptions` 一致）、`RecurringPreview.vue`（底部“接下来”预览）、`WeekdayPicker.vue`、`DateTimeInput.vue`（日期 / 时间选择，点选分钟后自动收起；各处选时间都用它）、`TaskBadges.vue`、`TagInput.vue`、`PriorityPicker.vue`、`SmartParseHint.vue`、`ChecklistProgress.vue`、`TaskBatchBar.vue`、`ListBatchBar.vue`、`Pagination.vue`、`StatsBarChart.vue`。
- **工具与纯函数模块**（含同名 `*.spec.ts` 单测）：
  - 接口与类型：`src/api.ts`（全部 Tauri `invoke` 封装）、`src/types.ts`。
  - 业务纯函数：`navigation.ts`（页签与侧边栏分组）、`settingsTabs.ts`（设置分页）、`emoji.ts`（聊天表情）、`timeline.ts`、`calendar.ts`、`tasks.ts`、`stickies.ts`、`stats.ts`、`recurring.ts`、`nlp.ts`、`search.ts`（多词为“且”，`#标签` / `@项目` 前缀匹配）、`due.ts`、`countdown.ts`（倒数天数）、`lunar.ts`（农历月日中文名与日历上的农历小字，提醒日期只由后端换算）、`reorder.ts`、`selection.ts`、`records.ts`、`retention.ts`、`todoSticky.ts`、`pagination.ts`、`attentionEffect.ts`、`cloudMode.ts`、`syncStatus.ts`、`quietHours.ts`、`keyboard.ts`、`modalStack.ts`、`notificationSound.ts`、`chat.ts`、`quadrant.ts`、`focus.ts`、`review.ts`、`localApi.ts`（本地接口接入配置文本）、`changelog.ts`（更新日志）、`chatEffects.ts`（下雪触发词与粒子，v3.2.17）、`callSession.ts` / `callView.ts`（通话连接过程与文案，v3.2.17）、`avatarCrop.ts`（头像裁剪几何，v3.2.16）、`screenshot.ts`（截图选区与标注，v3.2.16；画布绘制在 `screenshotRender.ts`）、`qrLogin.ts`（扫码登录：二维码矩阵转 SVG 路径、状态文案、按服务端时钟差算倒计时，v3.2.7）。
  - 编辑器与基础工具：`markdown.ts`、`markdownBaseline.ts`、`noteTextColor.ts`（便签文字颜色）、`stickyStrikeThrough.ts`（删除线移底）、`stickyTitleDrag.ts`（便签标题拖动 / 单击编辑的判定）、`clipboard.ts`、`format.ts`、`weekdays.ts`、`shortcut.ts`、`safeStorage.ts`、`startupError.ts`、`update.ts`。
  - 工作台子应用（v3.2.8，`src/workbench/`）：`icons.ts`（图标库与色板，后台经 `admin-web/src/utils/workbenchIcons.ts` 复用，不得引用 Tauri）、`registry.ts`（key → 按需加载的组件）、`catalog.ts`（目录纯函数，单测与 core 清单比对）、`sdk.ts`（子应用只经这里与外部交互：`appStorage`、`copyText`、`workdayFlags`、`secureRandomInt`）、`apps/<key>/`（`XxxApp.vue` + `logic.ts` + 单测，共用样式 `apps/apps.css`，类名 `wba-*`）。现有 9 个应用：`drive`、`workday-calc`、`timestamp`、`json-format`、`qr-generate`、`random-pick`、`password-gen`、`inventory`、`reading`。
  - 微盘（v3.2.18，`src/workbench/apps/drive/`）：`DriveApp.vue`（门槛页 + 左栏微盘 / 主区）、`store.ts`（微盘列表、按微盘整体拉取的快照、上传队列）、`logic.ts`（文件夹树、排序、搜索、命名，配 `logic.spec.ts`）、`actions.ts`（提示与文件菜单）、`components/`（`DriveBrowser` 由工作台、聊天侧栏 `ChatDrivePanel.vue`、`DrivePickModal` 共用；`DriveSaveModal` 存入、`DriveSendModal` 发送）；样式 `drive.css`，类名 `drv-*`。
  - 阅读成长（v3.2.14，`src/workbench/apps/reading/`）：`ReadingApp.vue`（门槛页 + 左栏读者 / 主区页签）、`store.ts`（读者列表、当前读者快照、按版本号整体重新拉取、离线快照存 `appStorage`）、`view.ts`（页签、弹窗、计时阅读、确认框）、`logic.ts`（周期、计划进度与超前落后、连续天数、月历、年度统计，配 `logic.spec.ts`；计划进度、连续天数、默认周期与 Rust `local_api/reading_query.rs` 共用 `testdata/progress-cases.json`，v3.2.15）、`covers.ts`（封面压缩复用收纳 `compressPhoto`）、`panes/`、`components/`；样式 `reading.css`，类名 `rd-*`。
  - 物品收纳（v3.2.9，`src/workbench/apps/inventory/`）：`InventoryApp.vue`（门槛页 + 左栏 / 主区 / 详情三栏）、`store.ts`（空间列表、当前空间快照与按 `seq` 增量合并 `mergeRows`、离线缓存、写操作）、`view.ts`（界面状态与派生查找表、提示、加入待办）、`logic.ts`（位置树、搜索、提醒分类、CSV、照片压缩参数，配 `logic.spec.ts`）、`photos.ts`（前端压缩上传与对象 URL 缓存）、`drag.ts`（鼠标事件实现的拖到位置树）、`icons.ts`（分类图标与 core `CATEGORY_ICONS` 单测比对）、`panes/`、`components/`；样式 `inventory.css`，类名 `inv-*`。
  - `src/styles.css`：全部窗口共用的全局样式表与主题设计令牌；组件私有样式写在 `.vue` 内。

### 2. 共享核心与云端服务（Rust Workspace：`Cargo.toml`）
- **`crates/core/`**（`task_reminder_core`）：客户端与服务端共享的模型（`models.rs`）、强类型枚举（`kinds.rs`）、LWW 冲突裁决（`lww.rs`）、REST/同步/更新包协议 DTO（`protocol.rs`）、后台权限点与角色规则（`permissions.rs`）、Web 后台 DTO（`console.rs`）、聊天协议与校验（`chat.rs`）、扫码登录协议（`qr_login.rs`，v3.2.7）、工作台内置应用清单与协议（`workbench.rs`，v3.2.8）、物品收纳协议与校验（`inventory.rs`，v3.2.9）、阅读成长协议与校验（`reading.rs`，v3.2.14）、微盘协议与校验（`drive.rs`，v3.2.18）、农历与公历互转（`lunar.rs`，v3.2.0，1900–2100 年；`tests/lunar_icu.rs` 与 ICU 比对，参照数据由 `scripts/lunar-icu-fixture.mjs` 生成）、同步可空字段的“缺省 / 显式为空”（`presence.rs`）与 SemVer 比较（`version.rs`）。
- **`server/`**（`task_reminder_server`）：Axum + Tokio + SQLx (MySQL 8.0) 单体云端服务。
  - `src/main.rs`（`serve` 与 `admin` CLI 应急子命令，后者在 `src/cli.rs`：`list` / `create` / `reset-password` / `set-status` / `roles` / `set-role`）、`src/error.rs`（统一错误响应）、`src/config.rs`（环境变量配置）、`src/bootstrap.rs`（启动自动迁移与初始管理员创建）、`src/auth.rs`（Argon2id、JWT、Refresh Token、按权限点鉴权的 `AuthUser`、发布令牌 `ReleaseAdmin`、来源信息 `ClientMeta`）、`src/audit.rs`（审计日志写入、查看合并与保留期清理）、`src/limiter.rs`（登录失败限流）、`src/events.rs`（进程内 SSE 广播中心，兼在线状态判定）、`src/qr_login.rs`（扫码登录会话中心 `QrLoginHub`，v3.2.7）、`src/calls.rs`（语音通话状态中心 `CallHub`，v3.2.17）、`src/routes/`（`system`、`auth`、`qr_login`（扫码登录）、`sync`、`admin`（账号）、`roles`、`sessions`、`console`（概览与审计查询）、`data`（业务数据维护）、`chat/`（在线聊天：`conversations`、`messages`、`files`、`thumbnail` 缩略图、`avatars` 头像、`pins` 置顶、`favorites` 收藏、`calls` 通话、`drive` 微盘（v3.2.18））、`chat_files`（后台聊天文件管理）、`workbench`（工作台目录、常用与后台上下架，v3.2.8）、`inventory/`（物品收纳：`spaces` 空间 / 成员 / 邀请、`data` 快照与增量 / 位置 / 分类 / 物品 / 动态、`files` 照片、`maintenance` 定时清理 / 删账号处理 / 后台统计，v3.2.9）、`reading/`（阅读成长：`readers` 读者 / 管理人 / 邀请 / 快照、`data` 书 / 计划 / 记录、`files` 封面、`maintenance` 清理 / 删账号 / 统计，v3.2.14）、`updates` 与 `updates/upload.rs`）。
  - `server/migrations/`：MySQL 迁移脚本（由 `sqlx::migrate!` 在服务启动时自动执行）。
  - `server/Dockerfile`：多阶段构建（`rust:1-bookworm` → `debian:bookworm-slim`），以非 root 用户 `appuser` 运行，内置 `/var/lib/task-reminder/` 下的 `updates`、`chat-files`、`inventory-files`、`reading-files` 四个持久化目录（新增目录时 Dockerfile 与 compose 卷一起加）。
  - `server/tests/`：MySQL 集成测试（涵盖认证、扫码登录、账号与后台管理、同步合并与兼容、更新包托管、在线聊天、工作台、物品收纳与阅读成长）。
- **`deploy/`**：生产编排模板（`docker-compose.yml`、`.env.example`、`my.cnf`）；语音通话中继 `coturn` 在 `calls` profile 里，`.env` 设了 `COMPOSE_PROFILES=calls` 才启动。

### 2.1 云端 Web 管理后台（`admin-web/`，v3.1.0）
- pnpm workspace 成员，Vue 3 + Vite + vue-router（hash 路由、`base: "./"`），无第三方 UI 库；由维护者构建后自行用 Nginx 部署到**不对外公开的私密机器**（参考配置见 `admin-web/README.md`）。
- **与客户端、服务端镜像完全解耦**：桌面端不得出现任何指向后台的入口、链接或地址；`server/Dockerfile` 与镜像工作流不构建、不托管后台。
- 结构：`src/api/`（`client.ts` 统一请求、401 自动续期、`authorizedFetch` 读原始流；`endpoints.ts` 全部接口）、`src/composables/`（`useAuth` 令牌只存内存 + 刷新令牌存 `sessionStorage`、`usePagedList`、`useSelection`、`useBatchAction`、`useConfirm`、`useToast`、`useTheme`、`useChatConsole`）、`src/views/`（概览、账号、账号详情、角色、数据维护、更新包、审计、在线聊天（v3.2.5，以当前账号收发 + 事件调试面板）、聊天文件（v3.2.6，权限点 `chat_files.manage`）、工作台应用（v3.2.8，权限点 `workbench.manage`）、个人中心、登录、强制改密）、`src/components/data/`（待办、循环提醒、提醒记录、回收站面板）、`src/utils/`（纯函数 + `*.spec.ts`）。
- 设计令牌维护在 `admin-web/src/styles/tokens.css`，命名与取值同 `src/styles.css`（改桌面端令牌时同步）。
- 与桌面端共用的纯函数（v3.2.7）：`admin-web/src/utils/emoji.ts`、`utils/qrLogin.ts` 只是转出 `src/emoji.ts`、`src/qrLogin.ts`，构建时一起打包；这两个文件不得引用 Tauri 或桌面端其他模块。后台聊天图片 / 文件：`utils/chatFiles.ts`（类型预判、大小校验、`crypto.subtle` 不可用时跳过秒传）、`utils/chatMedia.ts`（图片按 SHA-256 缓存成 `data:` 地址）、`components/ChatAttachment.vue`、`ChatEmojiPicker.vue`、`QrLoginPanel.vue`。
- 登录页（v3.2.15）：服务端声明 `auth.qr` 时默认显示“扫码登录”（每次打开都从扫码开始，不记住上次选择），可切换“账号密码”；健康接口返回前显示加载占位。
- 构建时 `VITE_API_BASE_URL` 指定接口前缀（默认 `/api/v1`，由 Nginx 反向代理）；后台登录的设备 ID 以 `web-console-` 开头（服务端据此审计后台登录）。
- **部署以 `docs/guide/admin-web-deploy.md` 为准**：线上挂在 Nginx 子路径 `/task-admin/`，打包必须用 `VITE_API_BASE_URL=./api/v1 pnpm admin:build`（默认的 `/api/v1` 会把请求发到站点根路径），包内容为 `dist/` 下的文件（`tar -czf … -C admin-web/dist .`）。事件流 `/task-admin/api/v1/sync/events` 须单独关闭 Nginx 缓冲（v3.2.5 在线聊天依赖）。部署的 CSP 为 `img-src 'self' data:`，后台显示接口取回的图片要转成 `data:` 地址（不要用 `blob:`）。改动部署方式时同步更新该指南。

### 3. 桌面端后端（`src-tauri/`）
- **入口与命令**：`main.rs`（插件、命令注册、启动初始化）、`state.rs`、`errors.rs`、`models.rs`（复导出 `task_reminder_core` 模型并补充本机 `AppSettings`）、`kinds.rs`、`commands/`（按业务拆分为 `tasks`、`recurring`、`notification`、`trash`、`settings`、`sticky`、`system`、`data`、`cloud`、`chat`、`focus`、`review`、`local_api`、`workbench`、`inventory`、`reading`、`screenshot`、`call`、`updater`（更新与更新包管理），公共 `ApiResult` 在 `commands/mod.rs`）。
- **数据库与本地合并**：
  - `db/`：`mod.rs`（双库句柄管理：本机设置固定在主库 `taskreminder.db`，业务库按模式切换至 `taskreminder.db` 或 `accounts/<user_id>.db`）、`tasks`、`recurring`、`records`、`sticky`、`settings`、`tombstones`、`import`、`labels`、`cloud_sync`、`time_sessions`、`migrations`、`tests`。
  - `src-tauri/migrations/`：SQLite 迁移脚本；新增后必须在 `db/migrations.rs` 的 `migration_scripts()` 中登记，新增同步列还须同步登记到 `sync_schema.rs` 的 `SYNC_TABLES`（单测会校验一致）。
  - `sync/`（`mod.rs`、`merge.rs`、`tests.rs`）：SQLite 行级 LWW 合并（供本地备份恢复与模式切换合并复用）；`sync_schema.rs` 定义同步表与列的前向兼容规则。
- **本机文件位置**：`local_files.rs`（“打开文件夹”，v3.2.18：SHA-256 → 本机路径记录 `<数据目录>/chat-file-paths.json`、存到“下载\任务提醒”、在资源管理器中选中）。
- **云端同步引擎**：`cloud/drive.rs`（微盘，v3.2.18：只转发 `drive/` 开头的接口，SSE `drive` 转发为 `drive-changed`）；`cloud/reading.rs`（阅读成长，v3.2.14：只转发 `reading/` 开头的接口、封面秒传上传与按哈希缓存到 `<数据目录>/cache/reading-covers`（100 MB 修剪）、SSE `reading` 转发为 `reading-changed`；转发与图片上传 / 下载复用 `cloud/inventory.rs` 的 `forward_api` / `upload_image` / `cached_image`）；`cloud/inventory.rs`（物品收纳，v3.2.9：只转发 `inventory/` 开头的接口、照片秒传上传与按哈希缓存到 `<数据目录>/cache/inventory-photos`（300 MB 修剪）、离线快照 `<数据目录>/cache/inventory/<用户>/<键>.json`、SSE `inventory` 转发为 `inventory-changed`、`inventory_todo_id`）；`cloud/workbench.rs`（工作台目录与常用，SSE `workbench` 转发为 `workbench-changed`，v3.2.8）；`cloud/qr_login.rs`（扫码登录，v3.2.7：轮询令牌只留在 Rust 内存，确认后与密码登录共用 `finish_login`）；`cloud/avatars.rs`（头像上传与按哈希缓存到 `<数据目录>/cache/avatars`，20 MB 修剪，v3.2.16）；`cloud/chat_files.rs`（聊天图片与文件，v3.2.6：SHA-256 秒传 → 上传、按哈希缓存到 `<数据目录>/cache/chat-files`（500 MB 修剪）、“正在输入”上报）；`cloud/mod.rs`（登录、写穿防抖 Push、游标 Pull、SSE 实时通知、双模式切换合并、管理员账号接口）；`cloud/token.rs`（访问令牌缓存与刷新，v3.2.3）；`cloud/chat.rs`（聊天 REST 代理、`event: chat` 分发与新消息提醒判定）；`chat_alert.rs`（聊天新消息合并卡片、节流与托盘闪动，v3.2.4）；`cloud/sse.rs`（事件流增量解析）；`http.rs`（统一的 `reqwest` + `rustls/ring` 客户端构造器）；`secrets.rs`（系统凭据库，存放云端 Refresh Token）。
- **提醒、窗口与系统能力**：
  - `scheduler.rs`、`notification_queue.rs`、`attention.rs`、`recurrence/`（`mod.rs`、`extended.rs`、`todo.rs`：到点生成便签待办，v3.2.8；`rest.rs`：休息时段，v3.2.19）、`reminder_points.rs`（待办多次提醒，v3.2.0）、`quiet_hours.rs`、`time.rs`。
  - `screenshot/`（截图，v3.2.16：`mod.rs` 会话与窗口、`capture.rs` GDI 截屏与窗口枚举；v3.2.17：`stitch.rs` 长图拼接纯函数、`scroll.rs` 滚动截图过程与自动滚动）。
  - `tray_flash.rs`（托盘图标闪动，v3.2.17）、`call.rs`（语音通话窗口与状态，v3.2.17）。
  - `focus.rs`（专注计时，v3.2.2）、`review.rs`（下班时间触发回顾，v3.2.2）。
  - `local_api/`（本地接口，v3.2.3）：`mod.rs`（服务启停、令牌、最近调用与 `logs/local-api.log`）、`http.rs`（前置校验、REST、MCP）、`tools.rs`（工具定义、权限与执行，`Backend` 抽象便于单测）、`backend.rs`（调用界面同款 Tauri 命令）、`query.rs`（搜索、筛选、日程等纯函数）、`inventory*.rs`（物品收纳工具，v3.2.10）、`reading.rs` / `reading_query.rs`（阅读成长工具与纯函数，v3.2.15）。
  - `updater/`（`mod.rs` 状态与后台检查、`client.rs` 查询与下载、`cache.rs` 安装包缓存、`installer.rs` 安装辅助进程，v3.0.2）。
  - `windows/`（`mod.rs`、`main_window.rs`、`standalone.rs`（独立聊天与工作台应用窗口）、`sticky.rs`、`placement.rs`、`todo_sticky.rs`）、`quick_add.rs`、`tray.rs`、`shortcuts.rs`、`autostart.rs`、`single_instance.rs`、`paths.rs`、`diagnostics.rs`（诊断日志）、`backup.rs`、`maintenance.rs`。
  - `holidays.rs` / `holiday_update.rs` 与 `src-tauri/data/holidays-cn.json`（法定节假日与调休）。
- **打包与资源**：
  - `src-tauri/capabilities/default.json`：窗口权限定义。
  - `src-tauri/tauri.conf.json`：窗口、打包、元数据配置。
  - `src-tauri/wix/install-dir.wxs`：WiX 片段，固定默认安装目录为 `Program Files\TaskReminderApp`。
  - `src-tauri/icons/`：图标源文件在 `icons/source/`（`icon.svg`、`icon-small.svg`），修改后运行 `python3 src-tauri/icons/source/render.py` 重新生成（需 `cairosvg`、`pillow`）。

### 4. 文档、脚本与 CI
- `docs/ROADMAP.md`：路线图与版本变更记录；`docs/task/`：版本需求与技术策划文档；`docs/release-notes/`：各版本发布说明（构建时打包进桌面端“更新日志”）；`docs/guide/`：部署与手机端对接指南（`admin-web-deploy.md`、`qr-login-mobile.md`、`inventory-mobile.md`、`reading-mobile.md`）。
- `.github/workflows/ci.yml`：五个任务（忽略 `docs/**`、`**/*.md`、`deploy/**`）——`holidays`（校验节假日数据只追加）、`server & core`（MySQL 8.0 + workspace `fmt`/`clippy`/`test`）、`frontend & admin`（Ubuntu：`pnpm build`、`pnpm test`、`pnpm admin:build`、`pnpm admin:test`）、`tauri (windows)`（Windows：`src-tauri` 的 `fmt`/`clippy`/`test`，用占位 `dist/` 跳过重复前端构建）、`e2e`（Playwright Chromium，固定 `ubuntu-24.04`，升级 Playwright 前不要改成 `ubuntu-latest`）。
- `.github/workflows/windows-msi.yml`：推送 `v*` tag 或手动触发，在 `windows-latest` 上构建 Windows x86_64 MSI 并上传为 Actions Artifact，配置仓库 Secrets（`TASKREMINDER_SERVER_URL`、`TASKREMINDER_RELEASE_TOKEN`）后可自动调用 `scripts/upload-release.mjs` 上传至自建更新服务。
- `.github/workflows/windows-release-cache.yml`：在 main 上预编译桌面端 release 依赖并保存缓存，`windows-msi.yml` 只读取（tag 之间读不到彼此的缓存）。
- `.github/workflows/server-docker.yml`：推送 `v*` tag 或手动触发构建并推送服务端 Docker 镜像（`ghcr.io/zhouyilong/task-reminder-server:<版本>` 与 `:latest`，默认仅构建 `linux/amd64`；手动触发时可通过 `platforms` 输入指定多架构）。
- `scripts/`：`tauri.mjs`（Tauri CLI / VS Dev Shell 包装）、`check-holidays.mjs`（+ `holidays-check.mjs` / `*.spec.mjs`）、`check-release-version.mjs`、`upload-release.mjs`（云端 MSI 发布）、`lunar-icu-fixture.mjs`（生成农历比对数据）。

---

## 构建、测试与开发命令

### 前端与桌面端
- `pnpm dev`：启动 Vite 前端开发服务器。
- `pnpm typecheck`：仅运行 `vue-tsc --noEmit` 类型检查。
- `pnpm build`：先类型检查再打包前端至 `dist/`。
- `pnpm test`：运行 Vitest 单元测试（`src/**/*.spec.ts` 与 `scripts/**/*.spec.mjs`）。
- `pnpm e2e`：运行 Playwright 端到端测试（`e2e/*.spec.ts`，Tauri 运行时由 `e2e/tauri-mock.js` 模拟）。
- `pnpm preview`：本地预览前端生产构建。
- `pnpm tauri dev`：运行完整 Tauri 桌面应用（若界面停留在旧版，先执行 `pnpm build`）。
- `pnpm tauri build --bundles msi`：构建 Windows MSI 生产安装包（产物在 `src-tauri/target/release/bundle/msi/`）。

### Web 管理后台（`admin-web/`）
- `pnpm admin:dev`：启动后台开发服务器（`http://127.0.0.1:5180`，`/api` 代理到 `TASKREMINDER_DEV_SERVER`，默认 `http://127.0.0.1:8080`）。
- `pnpm admin:build`：类型检查并构建到 `admin-web/dist/`。
- `pnpm admin:test`：运行后台 Vitest 单元测试（`admin-web/src/**/*.spec.ts`）。

### Rust 检查（客户端 + 服务端）
- **客户端（`src-tauri/`）**：
  - `cd src-tauri && cargo fmt --check`
  - `cd src-tauri && cargo clippy --all-targets -- -D warnings`
  - `cd src-tauri && cargo test`
- **共享核心与云端服务（仓库根 Workspace）**：
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace --locked`（运行 `server/tests/` 集成测试需设置 `TEST_DATABASE_URL=mysql://...`）

---

## 版本管理与云端更新包发布

### 版本升级同步策略（避免漏改或错改）
每次升级版本号时，严格按以下清单操作：

1. **必须同步修改的四处核心版本号**（改完执行 `node scripts/check-release-version.mjs v<版本>` 校验一致）：
   - `package.json`（`"version"`）
   - `src-tauri/Cargo.toml`（`[package].version`）
   - `src-tauri/tauri.conf.json`（`"version"`）
   - 根目录 `Cargo.toml`（`[workspace.package].version`，统一控制 `crates/core` 与 `server`）
2. **必须联动更新的配套文件**：
   - `Cargo.lock`：同步更新 `task_reminder_core` 与 `task_reminder_server` 的 `version`（否则 CI 与 `server/Dockerfile` 的 `--locked` 构建会失败）。
   - `src-tauri/Cargo.lock`：同步更新 `task_reminder_app` 与 `task_reminder_core` 的 `version`（CI 桌面端检查使用 `--locked`）。
   - `deploy/docker-compose.yml`：同步更新默认镜像 `image: ${SERVER_IMAGE:-ghcr.io/zhouyilong/task-reminder-server:<版本>}`。
   - `e2e/tauri-mock.js`：同步更新模拟返回的客户端与服务端 `version`（`e2e/updater.spec.ts` 中的候选新版本需高于当前版本）。
   - `admin-web/package.json` 的 `version` 仅作标识，随应用版本一并更新即可（不参与版本校验）。
3. **不要随应用版本误改的独立版本**：
   - `crates/core/src/protocol.rs` 的 `SCHEMA_VERSION`（当前 `3.0.0`）：仅代表云端业务同步数据结构/协议版本，普通迭代**不要改动**（`server/tests/integration.rs` 也会校验它）。
   - `src-tauri/migrations/` 与 `server/migrations/`：历史迁移版本号只追加、不修改。
4. **发布说明与路线图**：在 `docs/release-notes/v<版本>.md` 编写发布说明，并在 `docs/ROADMAP.md` 补充变更记录。

### 打包并上传到自建云端

1. 按上节同步版本号并运行版本校验。
2. 编写 `docs/release-notes/v<版本>.md`。
3. 在 Windows 执行 `pnpm tauri build --bundles msi`。
4. 设置 `TASKREMINDER_SERVER_URL` 和 `TASKREMINDER_RELEASE_TOKEN`，再执行 `pnpm release:upload`。也可以用 `TASKREMINDER_ADMIN_USERNAME` 和 `TASKREMINDER_ADMIN_PASSWORD` 登录。脚本默认按版本查找 MSI 与发布说明，可用 `--version`、`--file`、`--notes` 覆盖。用 `--draft` 上传未发布版本，明确传入 `--overwrite` 才覆盖同版本。

### 云端更新包上传与管理接口

自建服务通过 `app_releases` 表和 `UPDATES_STORAGE_DIR` 持久卷托管全部更新包。更新、发布脚本与桌面管理复用该服务。

- **服务地址**：客户端复用设置中的云端地址，默认值由 `DEFAULT_SERVER_URL` 定义。下载与安装、管理与上传支持 `http://` / `https://`（`updater::client::require_update_server`）；`secureTransport`（`is_secure_transport`：HTTPS 或本机回环）仅用于界面提示明文风险，不阻止下载。
- **鉴权方式（管理接口二选一）**：
  1. 静态发布令牌：`X-Release-Token: <RELEASE_UPLOAD_TOKEN>`（服务端配置 `RELEASE_UPLOAD_TOKEN` 环境变量后生效，推荐用于本地脚本或 AI 自动上传）。
  2. 管理员 JWT：`Authorization: Bearer <access_token>`（通过 `POST /api/v1/auth/login` 使用 `admin` 账号登录获取）。
- **核心接口一览**：
  - `GET /api/v1/updates/latest?platform=windows-x86_64&current_version=<semver>`（公开）：查询指定平台最新已发布版本及是否需要更新。
  - `GET /api/v1/updates/download/{id}`（公开）：流式下载已发布 MSI 安装包（返回原始字节与 `Content-Length`、`X-Content-SHA256`）。
  - `GET /api/v1/admin/releases`（需鉴权）：查看全部版本列表（含已下架记录与 `isLatestPublished` 标记）。
  - `POST /api/v1/admin/releases`（需鉴权）：`multipart/form-data` 上传新版本 MSI 安装包，服务端会校验 MSI 文件格式并自动计算 SHA-256。
    - `file`（必填）：`.msi` 文件本体（默认上限由服务端 `UPDATES_MAX_UPLOAD_MB` 控制，默认 100 MB）。
    - `version`（必填）：合法 SemVer 版本号（不含 `+build` 元数据，如 `3.0.2`）。
    - `platform`（可选，默认 `windows-x86_64`）：目标平台标识。
    - `notes`（可选）：更新说明文本（最大 65535 字节）。
    - `is_published`（可选，默认 `true`）：上传后是否立即上架。
    - `overwrite`（可选，默认 `false`）：同 `version + platform` 已存在时是否允许覆盖。
  - `PATCH /api/v1/admin/releases/{id}`（需鉴权）：JSON 修改 `notes` 或切换 `isPublished`（上架/下架止损）。
  - `DELETE /api/v1/admin/releases/{id}`（需鉴权）：删除版本记录并清理服务端磁盘上的 MSI 文件。
- **上传示例（`curl`）**：
  ```bash
  # 方式 1：使用 X-Release-Token（推荐）
  curl -fsS -X POST "$SERVER_URL/api/v1/admin/releases" \
    -H "X-Release-Token: $RELEASE_UPLOAD_TOKEN" \
    -F "file=@src-tauri/target/release/bundle/msi/任务提醒_3.0.2_x64_zh-CN.msi" \
    -F "version=3.0.2" \
    -F "platform=windows-x86_64" \
    -F "notes=<docs/release-notes/v3.0.2.md" \
    -F "is_published=true"

  # 方式 2：用 POST "$SERVER_URL/api/v1/auth/login" 登录，上传时改用 Authorization: Bearer $ADMIN_ACCESS_TOKEN
  ```

### 云端服务部署与更新（GHCR 镜像）

- **镜像来源**：推送 `v<版本>` tag 或手动触发 `.github/workflows/server-docker.yml` 后，GitHub Actions 自动构建并推送服务端镜像 `ghcr.io/zhouyilong/task-reminder-server:<版本>` 与 `:latest`（默认仅构建 `linux/amd64` 以匹配当前云主机并跳过 QEMU 仿真；如需多架构可在手动触发时传入 `platforms=linux/amd64,linux/arm64`）。云端直接拉取预构建镜像，不再在云主机上从源码编译 Rust。
- **部署配置**：`deploy/docker-compose.yml` 默认使用 `image: ${SERVER_IMAGE:-ghcr.io/zhouyilong/task-reminder-server:<版本>}`；如需临时指定版本或回滚，可通过 `deploy/.env` 或命令前传入 `SERVER_IMAGE=...` 覆盖。
- **线上标准更新步骤**（服务器地址见 `DEFAULT_SERVER_URL`，默认部署目录 `/root/workspace/task-reminder/deploy`）：
  1. **备份数据库**（升级前先在部署目录上级 `backups/` 保留一份 SQL 备份）：
     ```bash
     set -a && source /root/workspace/task-reminder/deploy/.env && set +a
     mkdir -p /root/workspace/task-reminder/backups
     docker exec -e MYSQL_PWD="$MYSQL_PASSWORD" task-reminder-mysql mysqldump --no-tablespaces -u"$MYSQL_USER" "$MYSQL_DATABASE" \
       > /root/workspace/task-reminder/backups/task_reminder-$(date +%Y%m%d-%H%M%S).sql
     ```
  2. **同步配置并拉取镜像**：将最新的 `deploy/docker-compose.yml` 同步到服务器（或在服务端直接指定 `SERVER_IMAGE=ghcr.io/zhouyilong/task-reminder-server:<版本>`），在部署目录执行：
     ```bash
     cd /root/workspace/task-reminder/deploy
     docker compose pull server
     docker compose up -d server
     ```
     服务启动时会自动执行 `server/migrations/` 中的增量 SQL 迁移，无需手动执行 SQL。
  3. **验收检查**：检查容器日志并访问健康接口确认版本号与状态：
     ```bash
     docker logs --tail 50 task-reminder-server
     curl -fsS http://127.0.0.1:8080/api/v1/health
     ```
- **本地从源码构建（可选兜底）**：仅在需要离线或本地调试构建镜像时，在仓库根目录执行 `docker build -f server/Dockerfile -t ghcr.io/zhouyilong/task-reminder-server:<版本> .`。

---

## 编码风格与 UI 样式约定

- **代码格式**：`.vue` / `.ts` / `.css` 使用 2 空格缩进；Vue 组件用 `PascalCase`；TS 变量/函数用 `camelCase`，类型用 `PascalCase`；CSS 类名用 `kebab-case`；Rust 使用 `snake_case` 与 `cargo fmt`。
- **设计令牌**：颜色一律使用 `src/styles.css` 中 `:root`（深色）与 `.light-theme`（浅色）定义的令牌（`--bg-*`、`--text-*`、`--primary*`、`--success-*`、`--warning-*`、`--danger-*`、`--violet-*`、`--chart-*`），禁止写死颜色；新增令牌须在深浅两套主题同时补齐。
- **字体与层级**：统一使用 `var(--font-sans)`（禁止引用未打包的 Web 字体）；文字层级为 `--text-title` > `--text-base` > `--text-muted` > `--text-faint`。
- **常用组件类**：`.cell-title` / `.cell-muted` / `.cell-time` / `.cell-empty`；`.chip` / `.status-pill` / `.time-chip`；`.table-card` / `.composer-card` / `.search-field`；弹窗里“左标签右控件”的表单用 `.form-grid` + `.form-grid-label` / `.form-grid-control`（`Modal` 的 `size="form"`）；空表用 `tr.table-empty-row > td[colspan] > .table-empty`；圆形勾选框用 `.check-round`；统计卡片用 `.stat-row > .stat-tile` / `.stats-card` / `.segmented`。
- **主题与响应式验收**：改动样式后须同时检查深色/浅色主题、侧边栏展开/收起，以及宽度 `< 980px`（侧边栏切换为横向标签栏）三种形态。

---

## 核心约束与踩坑记录

- **客户端自更新**：`src-tauri/src/updater/` 持有状态、下载与缓存。设置 `auto_update_enabled` 仅影响自动检查与下载。安装前必须确认就绪版本、二次校验、等便签保存回执，并在旧进程退出后启动 MSI。开发模式默认关闭后台自动检查，联调用 `TASKREMINDER_UPDATER_DEV_AUTO=1`。
- **安装辅助进程（`updater/installer.rs`）**：PowerShell 只能用 `CREATE_NO_WINDOW` 启动，**禁止加 `DETACHED_PROCESS`**（没有控制台时 `powershell.exe` 直接以 0 退出、不执行脚本）；主进程须等脚本写出启动标记后才退出。安装日志在 `<数据目录>/logs/update-install.log` 与 `update-msiexec.log`（不放 `updates/`，会被 `cache::prune` 清掉）。

### 0. 权限体系与后台数据维护（v3.1.0）
- **权限点固定在代码中**（`crates/core/src/permissions.rs` 的 `ALL_PERMISSIONS`，含依赖 `implies`），角色存 `roles` 表（`permissions` JSON）。系统角色 `admin` 恒为全部权限、`user` 无后台权限，二者不可改删；`users.role` 存角色 key。
- **鉴权**：接口统一用 `AuthUser` 提取器 + `auth.require(权限点)`；业务数据接口用 `auth.require_data(&state, 权限点)`（额外受 `ADMIN_DATA_ACCESS_ENABLED` 控制）。`AuthUser` 每次请求实时联查角色权限，改权限立即生效，JWT 中不缓存权限。
- **防越权**：只能授予/编辑权限集合不超过自己的角色（`roles::ensure_can_grant`）；只能管理权限不超过自己的账号（`admin::ensure_can_manage` / `lock_manageable_user`）；不能禁用、删除自己或修改自己的角色；至少保留一个启用的 `admin`。
- **旧客户端兼容**：`UserInfo.role` / `AdminUserSummary.role` 只输出 `admin` 或 `user`（`permissions::legacy_role`），真实角色走新增的 `roleKey`/`roleName`/`permissions` 字段；`PATCH /admin/users/{id}` 的旧字段 `role` 仅在与旧映射值不同时生效；`GET /admin/users` 不带 `page` 时保持返回数组。**不要给 `UserRole` 增加新变体**（旧客户端会反序列化失败）。
- **后台写业务数据**（`routes/data.rs`）必须与同步一致：先 `SELECT sync_seq ... FOR UPDATE` 锁账号，每行分配新 `server_seq`，提交后 SSE 通知（`device_id = "web-admin"`）；`updated_at = max(业务时区当前时间, 现有比较时间 + 1 秒)`（`next_updated_at`，时区来自 `BUSINESS_TIMEZONE`）；编辑带 `expectedUpdatedAt` 乐观并发（不一致 409）；删除只写墓碑，永久删除写 `EXPIRED_TOMBSTONE_TIME`。行读写复用 `routes/sync.rs` 的 `fetch_existing_*` / `upsert_*_batch`。循环提醒只允许改描述、标签、暂停，不改重复规则与 `next_trigger`。
- **审计**：后台写操作、数据查看（同一操作者对同一账号 30 分钟合并一条）与导出、后台登录（设备 ID 前缀 `web-console-`）与登录失败锁定均写 `audit_logs`（`audit::record`，失败只记日志不影响业务）；保留期 `AUDIT_RETENTION_DAYS`。
- **新增服务端环境变量**：`REFRESH_TOKEN_REUSE_GRACE_HOURS`（默认 24，v3.2.3）、`ADMIN_DATA_ACCESS_ENABLED`（默认 `true`）、`BUSINESS_TIMEZONE`（默认 `Asia/Shanghai`）、`AUDIT_RETENTION_DAYS`（默认 180）、`TRUST_PROXY_HEADERS`（默认 `false`，仅经可信代理访问时开启）。集成测试构造 `ServerConfig` 时需补齐这些字段，构造状态用 `AppState::new`。

### 0.1 扫码登录（v3.2.7）
- **谁来扫**：已登录的手机 App（独立项目）扫桌面端登录框或后台登录页上的二维码并在手机上确认；对接说明以 `docs/guide/qr-login-mobile.md` 为准，改接口时同步更新。
- **两把钥匙**：二维码内容 `taskreminder://qr-login?v=1&code=<随机码>` 只含 `code`（不含服务器地址与令牌）；取令牌要用只发给发起方的 `pollToken`。服务端 `QrLoginHub` 只存二者的 SHA-256，会话 2 分钟、一次性，只在内存（重启即失效）；确认后在发起方下一次轮询时才经 `auth::issue_login` 建会话并返回令牌，随即删除会话。
- **规则**：只有扫码的账号能确认；设备 ID 以 `web-console-` 开头的发起方是后台登录，扫码与确认都校验 `console.access`；`poll` 对不存在 / 令牌不符 / 已取走一律返回 `expired`。创建按 IP、手机端操作按账号限流（`qr_create_limiter` / `qr_mobile_limiter`）。
- **客户端**：只有健康接口 `authFeatures` 含 `auth.qr` 时显示“扫码登录”；桌面端 `pollToken` 不交给前端；倒计时用 `qrClockSkew` 换算成本机时间；关闭登录框或切回密码登录时调 `cancel`。二维码颜色用令牌 `--qr-bg` / `--qr-fg`（任何主题都是浅底深码）。

### 0.2 工作台与子应用（v3.2.8）
- **内置清单是唯一来源**：`crates/core/src/workbench.rs` 的 `BUILTIN_APPS` / `BUILTIN_CATEGORIES`。新增子应用要同时：在清单登记（`since_version` 写首发版本）、在 `src/workbench/registry.ts` 注册组件、图标只用 `WORKBENCH_ICONS` 里的（新增图标要同时改 core 与 `src/workbench/icons.ts`），单测会比对三者。
- **服务端登记**：启动时 `bootstrap::ensure_workbench_catalog` 只插入 `workbench_seeds` 里没有的项——后台改过、删过的不会被写回；不要在迁移里写死应用数据。后台每次改动在同一事务里加 `workbench_meta.catalog_version`，提交后 `events.publish_all(ServerEvent::Workbench)`，并写审计。
- **客户端**：目录 = 服务端已上架 ∩ 本机注册表 ∩ `minClientVersion` 满足；本地模式与旧服务端用 `WorkbenchCatalog::builtin()`。常用在云端模式（服务端声明 `workbench.prefs`）跟账号存服务端，`PUT` 整体覆盖；目录缓存、常用待推送、最近使用存前端本地存储，键带账号（`local` / `cloud:<用户 ID>`）。
- **打开方式（v3.2.12）**：`openApp` 按 `resolveOpenMode`（`catalog.ts`）决定独立窗口或工作台内标签；默认独立窗口的在 `DEFAULT_WINDOW_APPS`（`inventory`、`drive`），本机存 `workbench.openModes`（不分账号，与默认值相同时不保存）；独立窗口打不开时退回标签。独立窗口由 `windows/standalone.rs::open_standalone` 创建，同一应用复用一个窗口，只接受内置清单里的 key。
- **工作台设置（v3.2.15）**：入口在工作台首页“设置”（`WorkbenchSettings.vue`，主设置里不再有打开方式），对所有应用通用（行由目录生成，新应用自动出现），改动立即生效、只存本机。标签上限 `workbench.maxTabs`（1–6，默认 3）：超出时经 `trimTabs` 关掉最久没用的（`tabUsage` 记切换顺序，只在本次运行中），调小上限立即收敛，当前标签不关。子应用需要专属设置时在 `registry.ts` 的 `WORKBENCH_APP_SETTINGS` 登记组件（显示在该应用那一行下方），不要再往主设置里加。
- **子应用约束**：只经 `src/workbench/sdk.ts` 与外部交互，不直接 `invoke`；需要后端能力时在 `sdk.ts` 加白名单方法；本机数据只用 `appStorage`（不进业务库、不同步、不进备份）。

### 0.3 物品收纳（v3.2.9）
- **只存云端**：收纳数据在 MySQL（`inventory_*` 表），不进 SQLite 业务库、同步表、备份与导出，与 `SCHEMA_VERSION` 无关；本地模式只显示说明页。客户端只缓存（离线只读快照、照片）。健康接口 `inventoryFeatures` 含 `inventory.core` 才可用，`inventoryPhotoMaxBytes` 为照片上限。
- **空间模型**：每人一个个人空间（`personal_owner` 生成列唯一，首次 `GET /inventory/spaces` 时创建）+ 最多 5 个家庭；家庭两级角色（`owner` 唯一 / `member`），邀请须对方同意。所有接口先 `require_member`（非成员一律 404）。
- **写入与增量**：写操作经 `bump_seq` 锁空间行、序号加一并写到改动的每一行，同时写动态（`inventory_activities`，服务端生成中文 `summary`）；提交后 `notify_space` 经 SSE `event: inventory` 通知成员（`kind`：`data` / `members` / `invite` / `removed`）。客户端 `changes?after=` 补拉（含墓碑）；清理任务物理删除墓碑时推进 `min_seq`，更早的游标返回 410，客户端重新加载快照。编辑只提交改动字段（`ItemPatch` 用 `Presence` 区分省略与清除），字段级后写为准，不做 409。
- **删除与移动**：删除只写 `deleted_at`（回收站 30 天），“永久删除”写 `purged_at`（墓碑保留到清理）。跨空间移动 = 目标空间新建一行（新 ID，分类按同名匹配）+ 源空间写不进回收站的墓碑（`move_items_to_space`）。创建家庭时“移入个人数据”直接改 `space_id`，并把个人空间 `min_seq` 推到新序号。
- **照片**：前端统一重新编码（`photos.ts`：大图长边 ≤ 1280 px、WebP 质量 0.72 起逐级降到约 200 KB 以内，再不行缩到 1024 px；缩略图 240 px；WebP 不可用回退 JPEG），服务端只收 WebP / JPEG / PNG（文件头判定）、不做图像处理；文件按 SHA-256 存 `<INVENTORY_FILES_STORAGE_DIR>/<前两位>/<哈希>`，`inventory_item_files` 记引用，下载须该空间有物品引用，未引用超过 24 小时的由清理任务删除。
- **加入待办**：`inventory_create_todo` 经 `DbManager::create_generated_todo`（与循环提醒生成待办共用），ID = `inventory_todo_id(物品, 类型, 日期)`（命名空间前缀**不得修改**），已有行（含墓碑）不再生成；截止为那一天 17:30（已过则今天 / 明天 17:30），标签 `收纳`。
- **删账号**：`admin::delete_user` 在同一事务里先调 `inventory::handle_user_deleted`（删个人空间；他管理的家庭转给最早加入的成员，没有成员则解散）。
- **环境变量**：`INVENTORY_ENABLED`（默认 `true`）、`INVENTORY_FILES_STORAGE_DIR`（默认 `/var/lib/task-reminder/inventory-files`，compose 卷 `inventory_files`）、`INVENTORY_PHOTO_MAX_MB`（默认 2）、`INVENTORY_TRASH_DAYS`（默认 30）、`INVENTORY_ACTIVITY_RETENTION_DAYS`（默认 365），集成测试构造 `ServerConfig` 时需补齐。手机端对接以 `docs/guide/inventory-mobile.md` 为准，改接口时同步更新。

### 0.4 阅读成长（v3.2.14）
- **只存云端**：阅读数据在 MySQL（`reading_*` 表），不进 SQLite 业务库、同步表、备份与导出，与 `SCHEMA_VERSION` 无关；本地模式只显示说明页。健康接口 `readingFeatures` 含 `reading.core` 才可用。客户端只缓存（离线只读快照在 `appStorage`、封面文件）。
- **读者模型**：每个账号一个本人读者（`self_user_id` 唯一，首次 `GET /reading/readers` 时创建）+ 代管读者（孩子等没有账号的人）；管理人两级（`owner` / `manager`），每人最多管理 10 位读者，每位读者最多 5 名共同管理人。邀请两种：`manage`（所有人邀请对方共同管理）与 `plan_for`（请求为对方制定计划，同意后发起人成为对方本人读者的共同管理人），需要同意的一方总是 `to_user_id`。所有接口先 `require_manager`（非管理人一律 404）。
- **写入与刷新**：写操作经 `bump_version` 锁读者行、版本号加一并写动态（`reading_activities`，服务端生成中文 `summary`），提交后 `notify_reader` 经 SSE `event: reading` 通知全部管理人（`kind`：`data` / `managers` / `invite` / `removed`）；客户端按读者整体重新拉取快照（只带近 400 天记录，更早的按年份 `logs?year=` 取），不做增量与墓碑，书 / 计划 / 记录直接删除。记录只有记录人或所有人能改删；新建记录最多补记 30 天。
- **计划进度**只在前端算（`logic.ts::planProgress`：只按已过去的天数比较，今天还没读不算落后）。“每日提醒”经 `sdk.reading.createDailyReminder` 在本人的循环提醒里新建 `DAILY` / `WORKDAY` 提醒，`endsOn` 为计划结束日。
- **封面**：前端复用收纳照片的压缩规则，大图与缩略图各一份秒传；服务端表 `reading_files`、目录 `READING_FILES_STORAGE_DIR`（compose 卷 `reading_files`），单张上限固定 2 MB（`COVER_MAX_BYTES`），下载须该读者有书引用，未引用超过 24 小时的由清理任务删除。
- **删账号**：`admin::delete_user` 在同一事务里调 `reading::handle_user_deleted`（删本人读者；他作为所有人的代管读者转给最早加入的共同管理人，没有则删除）。
- **环境变量**：`READING_ENABLED`（默认 `true`）、`READING_FILES_STORAGE_DIR`（默认 `/var/lib/task-reminder/reading-files`），集成测试构造 `ServerConfig` 时需补齐。手机端对接以 `docs/guide/reading-mobile.md` 为准，改接口时同步更新。

### 1. 双模式存储、云端同步与数据一致性
- **双库隔离（v3.0.0）**：本机设备级设置（`settings` 表）始终存放在主库 `taskreminder.db`，不受模式与账号切换影响；业务库在本地模式指向 `taskreminder.db`，在云端模式热切换至 `accounts/<user_id>.db`。模式切换合并完成后，原 `taskreminder.db` 保留不动，并记录 `last_merged_account_id` 防止跨账号串号。
- **墓碑机制**：业务删除与定期清理一律写入 `deleted_at` + `updated_at`，禁止直接 `DELETE`；仅 `purge_expired_tombstones` 按保留期（本地 7 天，云端同步 60 天）物理删除。回收站“永久删除”（`expire_tombstones`）须把 `deleted_at` 设为 `EXPIRED_TOMBSTONE_TIME` 并刷新 `updated_at`。
- **同步列前向兼容**：
  - 合并前只给**本机库**补齐登记的同步列（`ensure_sync_columns`），**不要给远端补列**。
  - 新增同步列必须可空或带字面量 `DEFAULT`；仅本机使用的列放到 `settings` 或单独表（历史遗留的 `tasks.sticky_is_pinned` 登记在 `local_only`）。
  - 迁移中的 `ALTER TABLE ... ADD COLUMN` 遇到已存在列会自动跳过（`db/migrations.rs::adds_existing_column`）。
  - 写入同步表时禁止使用 `INSERT OR REPLACE` / `REPLACE`（会清空未知列），应使用 `UPDATE` 或 `ON CONFLICT DO UPDATE`。
  - 协议里后来新增的同步字段用 `Presence<T>`（v3.2.0）：缺省表示对方不认识、保留自己库里的现值，只有显式 `null` 才清空；同时在 `protocol.rs` 的 `SYNC_FEATURES` 登记，客户端据健康接口 `syncFeatures` 决定云端模式下能否使用。
- **云端同步状态码**：`src/syncStatus.ts` 统一映射云端状态码（`local` / `connected` / `syncing` / `offline` / `auth_required`），禁止按中文文案判断状态。
- **后台合并（v3.0.6）**：本地数据合并到云端走 `start_cloud_merge`（`CloudSyncService::start_background_merge`），立即返回，结束时发出 `cloud-merge-finished`。第一阶段不持 `sync_lock`、不切换活动库，只把本地快照分批推送；第二阶段持锁用 `changed_sync_rows` 补推期间改动，再切到账号镜像库并拉取。进度经 `CloudStatus.merge` 下发；合并中 `switch_to_cloud` / `switch_to_local` / `logout` / `set_server_url` 一律拒绝（`ensure_not_merging`）。不合并的切换仍走同步命令 `switch_to_cloud`。
- **左上角全局状态区**：`buildModeBadge` 统一生成徽标（合并进度 > 同步中 > 连接状态）；同步动效由 `useCloud` 的 `syncIndicator` 驱动（后端 `syncing` 状态或前端手动同步，最短展示 800ms），不要在各入口单独做同步动效。点击徽标的动作由 `ModeBadgeView.action` 决定（云端已连接时立即同步，本地模式与需要登录时打开设置，离线时立即重连（v3.2.4 起，此前为一键切回本地））。新版本提示只在标题栏版本号处（`src/update.ts` 的 `buildVersionBadge`），不再使用全局横幅。
- **离线自动恢复（v3.2.4）**：`sync_now_async` 失败（非认证错误）后经 `schedule_sync_retry` 退避重试（5、10、20、40、60 秒），成功即复位；SSE 读流 45 秒（`SSE_IDLE_TIMEOUT`，v3.2.5 起，服务端心跳 20 秒）无数据判定断线；重连退避 2–15 秒，等待可被 `reconnect_notify` 唤醒；`spawn_wake_watcher` 发现墙上时间跳变（休眠唤醒）时 `reconnect_now(true)` 重建连接。被新连接取代的旧 SSE 循环不得再改状态（先比对 `sse_generation`）。前端网络恢复 / 窗口激活时调 `cloud_reconnect(force=false)`（只在离线时生效），离线时点徽标是“立即重连”（`ModeBadgeAction = "reconnect"`）；`CloudStatus.retryAt` 为下次自动重连的 Unix 毫秒。
- **刷新令牌（v3.2.3）**：服务端每次刷新都轮换令牌，客户端一律经 `cloud/token.rs` 的 `TokenManager`：同一时间只刷新一次（排队者拿到锁后先看缓存）、刷新在独立任务里完成（调用方被取消也会保存新令牌）、被拒时只在本地令牌仍是发出去那枚时才清空并写 `settings.cloud_auth_lost_reason`。收到 401 后用 `refresh_token_after_rejected(被拒的访问令牌)`，不要自己发 `/auth/refresh`。退出前推送（`push_before_exit`）只用缓存中的访问令牌，不刷新。服务端 `user_sessions.previous_refresh_token_hash` 在新令牌被使用前、`REFRESH_TOKEN_REUSE_GRACE_HOURS`（默认 24，0 关闭）内仍可换取一次。`load_refresh_token` 读取凭据库失败时返回错误（按离线重试），不要当成未登录。
- **网络代理与 HTTP 客户端（v3.2.5）**：所有客户端经 `http.rs` 构建；本机设置 `settings.network_proxy_mode`（`none` 直连，默认 / `system` 跟随系统）在启动时先于任何客户端经 `http::set_proxy_mode` 生效。reqwest 只在**构建时**读取系统代理（环境变量、Windows 注册表手动代理，不支持 PAC），云端服务的客户端是 `http::SharedClient`，SSE 断线、`reconnect_now(force)`、改代理设置时 `rebuild_clients()` 重建；不要再把 `reqwest::Client` 长期存起来。SSE 读流循环中触发的同步一律 `spawn_event_sync()`（`Coalescer` 合并），不要在读流里 `await` 同步。
- **凭据存放（`secrets.rs`）**：云端 Refresh Token 在 Windows 上存系统凭据管理器（服务名 `TaskReminderApp`，开发构建 `TaskReminderApp-dev`，条目名 `{设备 ID}:cloud_refresh_token`），`settings.secret_storage` 记为 `keyring`；其他平台或写入失败时回退至本地数据库（`db`）。测试中的 `DbManager::new` 不访问系统凭据库，需要时用 `DbManager::with_secret_store` 注入 `secrets::MemoryStore`。

### 2. 提醒调度、循环规则与节假日
- **同步不清队列**（v3.1.1）：只有活动库真正切换时才清空提醒队列（`reset_and_reschedule`）；同账号增量同步用 `reschedule_after_sync`（重排计时器并对账队列，只撤下已处理或删除的项）。`apply_remote_changes` 只写入并统计确实有变化的行，避免推送回声触发刷新。
- **提醒队列与防重**：所有触发提醒的路径一律经 `ReminderScheduler::handle_task` / `handle_recurring`（持有 `fire_lock` 并按提醒记录判重），禁止绕过直接写记录或弹窗；一次性提醒只补发 7 天内错过的（`MISSED_REMINDER_LOOKBACK_DAYS`）。
- **勿扰与原生通知**：提醒入队后经 `ReminderScheduler::present` 处理——勿扰时段内只更新已有弹窗、不主动弹出、不播全屏效果、不发系统通知，并记 `quiet_held` 待结束时统一弹出。
- **全屏提醒效果与多屏定位**：仅 Windows 启用（`attention::supported`）；创建效果窗口与托盘“查看待处理提醒”均须在后台线程执行，避免 Windows 主线程死锁。弹窗与效果定位使用物理像素（`attention::popup_position`）。
- **循环模式兼容**：`schedule_weekdays` 存每周多天位掩码，同时写入 `schedule_weekday`（最早一天）兼容旧版；状态与模式由 `kinds.rs` 强类型枚举承载，**不认识的值原样保留（`Unknown`）**且本机不调度、不改写。
- **扩展循环规则（v3.2.0）**：`YEARLY`、`LUNAR_YEARLY`、`EVERY_N_WEEKS`、`EVERY_N_MONTHS` 的参数存 JSON 同步列 `recurring_tasks.repeat_options`，读写经 `recurrence/extended.rs`（`store_options` 只保留本模式用到的键，未知键原样保留）。农历提醒以 `lunar.rs` 的表为准，不要改用 ICU / `Intl`（日历视图的农历小字才用 `Intl`，仅供显示，极少数日期会差一天）。
- **提前提醒（v3.2.0）**：`repeat_options.advanceDays`，在原定时间之外提前 N 天多提醒一次；上限由 `max_advance_days` 决定（每月类 14 天，每隔 N 周为 7N − 1 天且不超过 30，每隔几个月与每年类 30 天，其余模式不支持），前端 `recurring.ts::maxAdvanceDays` 须一致。
- **待办多次提醒（v3.2.0）**：同步列 `tasks.reminder_offsets` 存相对 `due_at` 的提前分钟数，`reminder_time` 是下一个待触发的提醒点（游标）。推进与重算只用 `reminder_points.rs`（`cursor_for` / `next_point_after`），推迟提醒须经 `cap_postpone`，不越过下一个提醒点。
- **结束条件与临时提醒**：
  - 到达结束条件（`ends_on` / `remaining_count`）时，所有修改 `next_trigger` 的路径都必须调用 `apply_end_condition` 写入 `is_paused = 1`；剩余次数仅在 `advance_after_trigger` 真正触发时扣减，跳过本次不扣。
  - 临时提醒（`temp_trigger` / `temp_replaces`）仅经 `DbManager::set_recurring_temp` 写入；`update_recurring_task` 不改这两列且保存后须重新读库再计时；一条循环提醒同时最多一个临时提醒。
- **仅法定工作日生效（v3.2.3）**：存在 `repeat_options.workdayOnly`（只认 `true`，`WORKDAY` / `MONTHLY_LAST_WORKDAY` 与不认识的模式会被清掉）。`compute_next_trigger` 统一包一层跳过非工作日（搜索上限 2 年，每年类 30 年，找不到即报错拒绝保存）；`should_trigger_now` 在这一次落在非工作日时返回 false 作兜底（旧版本设备写来的触发时间）；`refreshed_workday_trigger` 同样重算。前端用 `supportsWorkdayOnly` / `isWorkdayOnly`，规则说明追加“ · 仅工作日”（桌面、后端 `describe_rule`、后台三处一致）。
- **到点生成便签待办（v3.2.8）**：`repeat_options.todoOnTrigger`（在 `RULE_KEYS` 中，区间间隔模式由 `store_options` 清掉）。生成只经 `ReminderScheduler::generate_todo`（`handle_recurring` 与 `handle_recurring_temp`，提前提醒不生成）→ `DbManager::create_recurring_todo`；待办 ID 用 `recurrence::recurring_todo_id`（循环提醒 ID + 触发日期，**命名空间前缀不得修改**），已有行（含墓碑）不再生成；截止时间 `recurring_todo_due`（早于当天 17:30 为当天，否则次日）。提醒照常弹出，载荷带 `generated_todo` 供弹窗显示“已生成待办”。
- **休息时段（v3.2.19）**：`repeat_options.restPeriods`（`[{"start","end"}]`，`HH:mm`，含开始不含结束，可跨午夜，最多 6 段），只用于 `INTERVAL_RANGE`。计算只经 `recurrence/rest.rs::compute_next`：落在时段内的跳过、结束时不补，其余保持原间隔；`should_trigger_now` 再兜底一次。规则说明桌面、后端 `describe_rest`、后台三处一致。
- **Cron 表达式**：数据库保存原始输入，`recurrence::cron_schedule_expr` 仅在计算时将 5 段（0/7 = 周日）转换为 `cron` crate 的 6 段格式（数字周几转英文缩写）。
- **法定节假日数据**：`src-tauri/data/holidays-cn.json` 同时作为客户端在线拉取源（jsDelivr / GitHub raw），**只允许追加新年份**；已有年份更正须在提交信息或 PR 标题含 `holidays-correction`，否则 CI `holidays` 任务失败。依赖节假日的模式（`WORKDAY`、`MONTHLY_LAST_WORKDAY`）在更新后经 `refreshed_workday_trigger` 重算。
- **时间唯一入口**：全仓统一使用 `time::now()` / `time::now_string()` 及 `time.rs` 格式化函数，禁止在其他模块直接调用 `Local::now()`；测试中用 `time::fix_now(...)` 固定时间。

### 3. 桌面便签与待办清单便签
- **窗口 URL 与 Linux 兼容**：所有 Tauri 窗口一律使用 `WebviewUrl::App(...)`，不要在开发模式使用 External URL（Linux WebKitGTK 会拒绝远程源 `invoke`）。Linux 下关闭便签透明并通过初始化脚本注入数据（样式挂在 `html.sticky-note-mode.is-linux`）。
- **贴边吸附（Windows）**：便签 `maximizable(false)`；`windows/sticky.rs` 的 `snap::install` 在 `WM_SYSCOMMAND` / `SC_MOVE` 前临时去掉 `WS_THICKFRAME | WS_MAXIMIZEBOX` 以屏蔽 Aero Snap。**禁止在窗口子类过程里直接调用 Tauri 窗口 API**，必须派发到后台线程；子类只在主线程挂载。
- **摆放、锚定与尺寸**：
  - 新便签位置统一由后端 `sticky::beside_position` → `placement::place_beside` 计算（右/左/下/上避让其他便签），前端不再自算坐标；从清单便签打开总放在清单旁。
  - 锚定只置顶、**不锁定拖动**；参照窗口锚定时新打开/新建便签经 `inherit_anchor_pin` 继承锚定。
  - 默认尺寸定义在 `models::STICKY_NOTE_WIDTH` / `STICKY_NOTE_HEIGHT`（420 × 300），旧默认尺寸关闭态打开时自动升级（`is_legacy_sticky_size`）。
  - 默认颜色“绿色”仅为前端显示规则（`resolveStickyColor`），库里仍存空字符串。
- **提醒弹窗大小（v3.2.19）**：`settings.notification_scale`（80–200，默认 100）。窗口尺寸与 `set_zoom` 用同一比例，只在 `scheduler.rs` 的 `current_popup_size` 计算；页面内布局始终按 340 × 154 设计，不要在前端再缩放。预览经 `ReminderScheduler::preview_popup`。
- **便签透明度（v3.2.18）**：`settings.sticky_note_opacity`（0.3–1）只管便签与便签集合，`window_opacity` 只管主窗口，两者都随 `ui-state-changed`（`UiStatePayload`）广播；设置里拖动只是预览，没保存就关闭时恢复。
- **保存时机**：关闭/完成便签前经 `saveBeforeClose`（失焦让输入法上屏 → `flush()` 编辑器 → 立即保存）；窗口失焦/隐藏时立即保存。`save_sticky_note_content` / `update_sticky_note_title` 不改 `sticky_is_open`。
- **记事便签（v3.2.5）**：同步列 `tasks.is_note`（1 = 记事、NULL = 待办，读写都规范成这两种，0 与 NULL 不算变化），协议 `SyncTaskRow.is_note: Presence<bool>`，只经 `set_task_note` / `create_sticky_note(isNote)` 写入。记事不进入便签集合（`todoStickyItems`）与 `useAppData().tasks`（待办、今天、四象限、日历、统计）；需要包含记事时用 `activeTasks`（搜索、标签管理、便签页）。便签集合输入框没写时间时截止时间默认 17:30（`defaultTodoDue`）；便签上清除截止时间走 `update_sticky_note_due`（同时清除多次提醒点）。
- **优先级与加急（v3.2.7）**：便签集合每行显示优先级标记（点击或右键修改），便签窗口标题前显示优先级与“急”标记（点击弹出菜单），记事便签不显示。只改优先级用 `set_task_priority`（不要用 `set_task_quadrant` 带上可能过期的加急值）；`set_task_priority` / `set_task_urgent` / `set_task_quadrant` 都会发 `sticky-note-changed`，已打开的便签经 `syncNoteMeta` 刷新 `priority` / `urgent`（`StickyNote` 模型含这两个字段）。
- **便签集合（`sticky-todo-list`，界面名称 v3.2.3 起为“便签集合”）**：窗口状态与颜色存本机 `settings.todo_sticky_state`（JSON）；双击打开便签；拖拽排序用鼠标事件实现（不要用 HTML5 原生拖放，会被 Windows WebView 文件拖放拦截）；加急存同步列 `tasks.urgent`（仅 `set_task_urgent` 写入）。
- **编辑器格式（v3.0.1）**：文字换色由 `src/noteTextColor.ts` 定义自定义 mark，删除线移底由 `src/stickyStrikeThrough.ts` 的 ProseMirror 插件维护；“一键复制”通过 `markdownToCopyText` 生成纯文本。

### 4. 待办、标签、列表与备份
- **截止时间与提前量**：提醒调度只看 `reminder_time`，展示与排序用 `taskAnchorTime`（`due_at` 优先）；只改时间的调用（稍后提醒、托盘推迟）不要传 `dueAt` / `tags` / `priority` / `project`（省略保留、传空/`null` 清除）。
- **标签与项目**：统一经 `models::normalize_tags` / `normalize_project` 规范化（前后端规则一致）；批量改名/合并/移除走 `db/labels.rs` 单事务，项目无独立表。
- **批量选择与清理**：提醒记录与已办事项多选经 `useListSelection`（已办批量删除复用 `batch_update_tasks`）；一键清理提醒记录由前端 `monthsAgoCutoff` 算好截止时间传给 `delete_reminder_records_before`（写墓碑）。
- **导入导出与自动备份**：文件对话框在后端 async 命令中经 `tauri-plugin-dialog` 弹出，不接受前端路径；备份文件名固定 `taskreminder-YYYYMMDD-HHMMSS.db`（`backup::resolve_backup` 防路径穿越），保留份数按本机 `auto_backup_keep`（7/14/30）。

### 5. 在线聊天（v3.1.1）
- **只存云端**：聊天数据在 MySQL（`chat_conversations` / `chat_members` / `chat_messages`），不进入 SQLite 业务库、同步表、备份与导出，也与 `SCHEMA_VERSION` 无关。本机仅有提醒开关（`settings.chat_notification_enabled` / `chat_sound_enabled`），单独读写，不放进 `AppSettings`。
- **服务端**：每个会话接口都经 `routes/chat` 的成员校验；写消息前用 `lock_conversation` 锁会话行，保证自增 ID 按提交顺序可见（客户端依赖 `afterId` 补拉不漏）。聊天时间一律 UTC。公共大厅固定 ID `public-lobby`，由启动初始化创建。账号禁用或会话下线后，SSE 连接在 15 秒内关闭。
- **环境变量**：`CHAT_ENABLED`（默认 `true`）、`CHAT_RETENTION_DAYS`（默认 0）、`CHAT_RATE_LIMIT_PER_10S`（默认 20，上传另行按同一上限计数）、`CHAT_FILES_STORAGE_DIR`（默认 `/var/lib/task-reminder/chat-files`，compose 卷 `chat_files`）、`CHAT_IMAGE_MAX_MB`（10）、`CHAT_FILE_MAX_MB`（50），上限经健康接口 `chatFileLimits` 返回，集成测试构造 `ServerConfig` 时需补齐；`CHAT_CALLS_ENABLED`、`TURN_URLS`、`TURN_SECRET`（语音通话，v3.2.17；后两项须同时配置，否则服务拒绝启动）；开关状态经健康接口 `chatEnabled` 返回，旧服务端缺省视为关闭。
- **事件流**：`/api/v1/sync/events` 上聊天用独立事件名 `chat`，旧客户端自动忽略；客户端按字节缓冲、整行解码（中文可能跨网络分块）。
- **客户端提醒（v3.2.4）**：是否提醒由后端 `alert_for` 判定（本人与系统消息、免打扰、勿扰时段、正在查看的会话一律不提醒）；合并与节流统一在 `chat_alert::ChatAlertCenter`：按会话合并成提醒弹窗窗口里的“新消息”卡片（`scheduler::show_chat_popup`，不抢焦点；有待处理提醒时提醒优先，`publish_queue` 在卡片还在时不隐藏窗口），用户“忽略”后冷却 2 分钟，提示音全局 10 秒、系统通知全局 60 秒最多一次（系统通知跟随 `native_notification_enabled`），主窗口在前台时只响提示音。有未查看的新消息时托盘图标闪动（v3.2.17 起改由 `tray_flash.rs`，见下文）；打开会话、上报已读、其他设备读过 / 清空都会经 `chat_alert_mark_seen` 移除。聊天**仍不得**播全屏效果、写提醒记录或参与“再次提醒”。
- **删除与历史（v3.2.4）**：“删除”只对本人（`chat_message_hidden`），“清空聊天记录”推进 `chat_members.cleared_before_id`；所有按会话取消息的查询都要经 `messages.rs::visible_messages` 过滤，会话摘要的最后一条也要跳过（`previous_visible`）。新事件 `messages_hidden` / `conversation_cleared` 只发本人。健康接口 `chatFeatures`（`chat.hide`、`chat.search`）决定客户端是否显示删除与搜索。客户端每个会话内存中最多 200 条（`capMessages`），`hasNewer` 表示正在看历史上下文（`aroundId`），此时实时消息不追加。
- **同时从对方的记录中删除（v3.2.20）**：`messages/hide` 带 `forEveryone`，确认框勾选项默认不勾选；限自己发的消息，群主可删群内任何人的，没有时限，系统消息与通话记录不行。服务端 `delete_for_everyone` 直接删除消息行（不留撤回提示，置顶级联、收藏一并移除、重算 `last_message_id`），消息已不存在按成功处理（重试幂等）；事件复用 `messages_hidden`（`forEveryone: true`，发给全部成员），旧客户端也会移除。能力 `chat.delete_for_everyone` 没有声明时不显示勾选项（旧服务端会忽略参数、只对自己隐藏）。断线期间的删除由 `catchUp` 用最新一页经 `dropDeleted` 比对。
- **请求与稳定性（v3.2.5）**：聊天 REST 经 `chat_json`（网络瞬断重试 2 次，发送依赖 `clientMsgId` 幂等）；会产生副作用的建群用 `chat_json_once`。离线时前端仍允许发送，失败项在连接恢复后自动重发一次；聊天页可见时每 30 秒按 `afterId` 兜底补拉当前会话。SSE 无数据 45 秒判定断线。
- **提醒框内容（v3.2.19）**：`ChatPreferences.show_content`（`settings.chat_show_content`，默认关闭）关闭时，卡片与系统通知只写 `HIDDEN_PREVIEW`、不带图片（未接来电除外）；新增会显示消息内容的提醒方式时同样要判断。
- **渲染安全**：消息正文只经 `parseMessageSegments` 分段后用文本节点渲染，禁止 `v-html`；链接经 `chat_open_link`（仅 `http(s)`）交给系统浏览器，不要用会让应用窗口跳转的链接。
- **图片与文件（v3.2.6）**：服务端表 `chat_files`（`sha256` 唯一，文件存 `<CHAT_FILES_STORAGE_DIR>/<前两位>/<哈希>`，同一内容只存一份），消息经 `chat_messages.file_id` 引用，`content` 为文件名；撤回时清空 `file_id`。图片由服务端按文件头判定（PNG / JPEG / GIF / WebP / BMP，SVG 一律按文件），下载只经 `…/messages/{msgId}/file`（须对本人可见、未撤回），非图片一律 `application/octet-stream` + `nosniff`。客户端先 `POST /chat/files/lookup` 秒传，404 再 multipart 上传（带 `sha256` 字段由服务端校验）；必须在健康接口声明 `chat.files` 时才显示入口（旧服务端会把文件名当文本发出去）。粘贴的截图经 `chat_upload_bytes` 以原始字节请求体传给后端，文件名放请求头 `x-file-name`（UTF-8 十六进制）。后台“聊天文件”页（权限点 `chat_files.manage`）可删除与一键清理未引用文件（上传超过 24 小时），删除后消息的 `attachment.available = false`。
- **正在输入（v3.2.6）**：`POST /chat/conversations/{id}/typing` 不落库，经 SSE `typing` 事件发给其他成员（服务端 `TypingThrottle` 2 秒节流）；客户端输入时最多每 3 秒上报一次，显示 6 秒，收到对方消息即清除；不得触发任何提醒。
- **复制图片（v3.2.14）**：右键与图片查看器的“复制图片”经 `chat_copy_image` 取原图（`chat_file_bytes`，非缩略图），`clipboard.rs` 用 `image` 解码后经 `arboard` 写剪贴板（Windows 同时写 `CF_DIBV5` 与 `PNG`），不要在前端用 `navigator.clipboard` 写图片。
- **列表缩略图（v3.2.13）**：新上传的图片由服务端 `chat/thumbnail.rs` 生成 640 px JPEG，与原图放在一起（`<哈希>.preview.jpg`），附件带 `thumbnailSha256`；解码失败或没有变小时不生成，客户端直接用原图。消息列表用 `chatFileUrl(…, true)`，查看、复制与另存一律取原图。
- **独立聊天窗口（v3.2.11）**：标签 `chat`，由聊天页“独立窗口”或托盘“打开独立聊天”打开。关闭只是隐藏（`windows::handle_window_event`），以保留草稿与正在进行的上传；改动 `ChatView` 时两个窗口都要验证。附件草稿只在内存中，按会话保存，切换账号即清除。
- **左栏收起（v3.2.15）**：`ChatView` 的 `chatAsideCollapsed`（本机，主窗口与独立聊天窗口经 `storage` 事件同步）；收起后为头像窄栏 `.chat-rail`（未读角标 `.chat-unread.is-corner`）。`Ctrl+B` 只在聊天页的监听里处理（不进全局快捷键，避免和编辑器加粗冲突）；`Ctrl+F` 先经视图级 `search` 事件让收起的左栏展开再聚焦（打开会话时 `Ctrl+F` 仍是 `ChatThread` 的搜索聊天记录）；容器宽度 ≤ 690px 的单栏布局不收起。
- **文件传输助手（v3.2.21）**：会话类型 `transfer`，只有本人一个成员，由 `conversations::ensure_transfer` 在取会话列表时创建，唯一键 `transfer_key` 复用 `direct_key` 列。没有单独的微盘（`open_drive` 拒绝、`load_spaces` 排除，客户端改用 `personal`，“聊天文件”仍按会话 ID 取）；删除与清空直接删消息行，收藏的快照保留；删账号时 `delete_transfer`。界面按 `kind === "transfer"` 隐藏免打扰、撤回、通话与正在输入，新增按会话类型区分的文案时要覆盖它。
- **从提醒打开聊天（v3.2.21）**：新消息卡片与闪动的托盘图标都经 `cloud::open_chat_from_alert`，默认打开独立聊天窗口，`ChatPreferences.open_in_main`（`settings.chat_open_in_main`）为真时用主窗口；快捷键走 `open_chat_from_shortcut`，规则不变。
- **独立窗口锚定（v3.2.21）**：`windows/standalone.rs` 按窗口标签把锚定、位置（物理像素）与内容区大小（逻辑像素）存本机 `settings.standalone_windows`，失去焦点或关闭时保存，新建窗口时恢复；锚定只置顶、不锁定拖动。
- **头像（v3.2.16）**：健康接口 `chatFeatures` 含 `chat.avatars` 才显示入口。客户端裁成 256 × 256 JPEG 再传（`PUT /chat/avatar`、`PUT /chat/conversations/{id}/avatar`，请求体为原始字节，≤ 256 KB，只收 WebP / JPEG / PNG），内容存 MySQL `chat_avatars`（按 SHA-256 去重，不占文件卷）；换掉、移除、删账号时须在同一事务里清引用后调 `avatars::release`。消息不带头像，前端用 `useChat().avatars` 按发送人取。群头像只有群主能改，会发系统消息。
- **截图（v3.2.16）**：仅 Windows（`screenshot::supported`，不支持时不显示入口、不注册快捷键）。先截屏再开窗口，`ScreenshotService` 同时只有一个会话；发起、建窗口都须在后台线程。任何结束路径都经 `close(原因)`（关窗口、丢弃画面、恢复为截图隐藏的窗口）。某块屏幕截取、建窗口、页面出错（`screenshot_failed`）或 10 秒没准备好时只经 `drop_shot` / `fail` 放弃这一块，全部失败才结束并弹出系统提示；页面出错不要调 `screenshot_cancel`。每一步写 `<数据目录>/logs/screenshot.log`（只记状态与错误），新增诊断日志一律用 `diagnostics::append`。完成后写剪贴板，有发起窗口时发 `screenshot-finished`，由 `ChatThread` 经 `screenshot_take` 取图放进草稿（不直接发送）。全局快捷键 `settings.screenshot_shortcut`（默认 `CommandOrControl+Alt+X`）：聊天在最前面且打开了会话时放进草稿，否则只复制。前端坐标一律用画面物理像素。
- **托盘闪动（v3.2.17）**：只经 `tray_flash::update(choose(…))` 切换，`choose` 决定闪什么（聊天的发送人 / 群头像优先，其次未处理提醒的应用图标；勿扰时段不因提醒闪）；其他代码不要直接改托盘图标，`tray::refresh` 会重新判断。“空白”帧必须用 `blank_pixels`（每像素透明度 1/255）：透明度全为 0 的图标会被 Windows 画成两条黑色竖块。
- **滚动截图（v3.2.17）**：从截图选区开始，截图窗口只留遮罩与边框（边框在选区外 1 像素），按钮在不抢焦点、不会被截到的面板窗口里。拼接规则只改 `stitch.rs` 并补单测：对不上时返回 `Lost`，不要硬拼。期间临时占用全局 `Esc`，结束路径仍一律经 `close()`。
- **特效（v3.2.17）**：由 `useChat().liveMessage`（刚到达或刚发出的消息，不含历史与补拉）触发，`ChatThread` 按消息 ID 去重；新特效在 `chatEffects.ts` 加触发规则，遵守开关 `chatEffects` 与 `prefers-reduced-motion`。
- **置顶与收藏（v3.2.17）**：能力 `chat.pins` / `chat.conversation_pin` / `chat.favorites`。会话内置顶每个会话最多 20 条，置顶人或群主可取消；会话列表置顶存 `chat_members.pinned_at`，只对本人。收藏存内容快照，被收藏引用的 `chat_files` 不能当作未引用清理。图片与文件接口用 `ChatFileSource` 指明来源。
- **语音通话（v3.2.17）**：只有一对一。服务端 `calls.rs` 的 `CallHub` 只在内存里管状态，音频不经过服务端；能力 `chat.calls` 只在配置了 `TURN_URLS` + `TURN_SECRET`（可用 `CHAT_CALLS_ENABLED=false` 关闭）时声明。桌面端 `call_*` 事件只交给通话窗口（事件名 `call-event`），不走 `chat-event`；连接过程在 `src/callSession.ts`（依赖注入，改动须补 `callSession.spec.ts`），只由呼叫方发 offer。通话记录是 `msgType = "call"` 的消息，只有未接听才提醒，不能撤回、转发、置顶、收藏。中继配置在 `deploy/docker-compose.yml` 的 `coturn`，改参数后要用 `turnutils_uclient -y` 验证双方都走中继的情况（`TURN_INTERNAL_IP` 填错时只有这种情况不通）。
- **微盘（v3.2.18）**：能力 `chat.drive`（`DRIVE_ENABLED` 默认 `true`、`DRIVE_QUOTA_MB` 默认 2048、`DRIVE_TRASH_DAYS` 默认 30，集成测试构造 `ServerConfig` 时需补齐）。微盘键为 `personal` 或会话 ID，权限每次按会话成员身份判断，没有单独的成员表；群解散时在同一事务里删除。文件引用 `chat_files`（不重复存储），因此“未引用文件”的判断必须计入 `drive_nodes`（`chat_files.rs` 的 `REF_COUNT`），新增引用 `chat_files` 的表时同样要加。写操作锁微盘行并加版本号，SSE `event: drive` 后客户端整体重新拉取。拖放是窗口级事件：聊天侧栏打开时由侧栏接收，`ChatThread` 跳过。“定位到聊天”经 `chat_locate_message` 发 `chat-locate-message` 给聊天窗口。`StandaloneTool` 里没有全局确认框，子应用要自带确认弹窗。
- **打开文件夹（v3.2.18）**：`chat_open_folder` 先用记录的本机路径（文件还在就算，被用户改过也打开它），没有才存到“下载\任务提醒”（同名同内容复用，否则加序号，绝不覆盖）；只在资源管理器中选中，不直接运行文件。`ChatFileSource` 是对象参数 `source`：`{conversationId, messageId}`、`{favoriteId}` 或 `{driveKey, nodeId}`。
- **新消息卡片缩略图（v3.2.16）**：`ChatDigestItem.image` 为最后一条图片消息的附件，弹窗经 `chatFileUrl` 取缩略图；弹窗高度只由 `scheduler::popup_height` 决定，内容变化后调 `fit_popup`（底边不动）。消息撤回经 `ChatAlertCenter::retract` 去掉内容与缩略图。
- **Esc（v3.2.6）**：聊天页的 Esc 由 `ChatView` 处理视图级 `escape`：先关右键菜单，再交给 `ChatThread.handleEscape()`（图片预览 → 表情 → 搜索 → 引用），都没有时 `getCurrentWindow().hide()`。

### 6. 四象限、专注计时与回顾（v3.2.2）
- **四象限**：不新增字段，重要 = 优先级 ≥ 中（2），紧急 = `urgent`（`src/quadrant.ts`）。拖动只经 `set_task_quadrant` 一次写入两列；只在跨过“重要”边界时改优先级。
- **计时记录同步表 `time_sessions`**：每行是一个已结束的专注段，进行中的计时只存本机 `settings.focus_state`。`SyncChangeSet.time_sessions` 为空时不输出，旧版本忽略；客户端只在健康接口声明 `time.sessions` 时推送（`CloudSyncService::server_supports`，SSE 重连时清缓存），否则留在 `pending_mutations`。新增后来的同步表时在 `SYNC_TABLES` 填 `create_sql`（列全部用 `initial`），`ensure_sync_columns` 给旧库建表，`merge_table` 在源库缺表时跳过。
- **服务端迁移的约束名**：MySQL 外键名在库内唯一，新表的约束与索引名要带表名前缀（如 `fk_time_sessions_user`），不要与已有表重名（`fk_sessions_user` 已属于 `user_sessions`）。
- **计时器在后端**（`focus.rs`）：状态推进全是纯函数（`advance` / `restore` 等），`FocusService` 按墙上时间唤醒（最长 60 秒心跳）。重启时距上次心跳超过 2 分钟视为在心跳时暂停。到点提示经 `AttentionPayload::for_focus` 播放全屏效果（类型 `FOCUS`，提示文字放 `hint`），不进提醒队列、不写提醒记录；勿扰时段内不提示，提示音由主窗口收到 `focus-alert` 后播放。
- **回顾**：偏好与“已看过”存本机 `settings.review_prefs` / `review_state`；弹出哪一张由前端 `review.ts::pendingReview` 决定（上周 > 下班今日 > 昨日），后端 `review.rs` 只在下班时间到点显示主窗口并发 `review-due`。周回顾看过时同时记下昨天，同一天不再弹昨日回顾；没有内容时直接记为看过。

### 7. 本地接口与 MCP（v3.2.3）
- **安全边界**：默认关闭，只绑定 `127.0.0.1`；`http::guard` 校验 `Host`（`127.0.0.1:端口` / `localhost:端口`）、拒绝任何带 `Origin` 的请求（防网页与 DNS 重绑定）、Bearer 令牌常量时间比较、每分钟认证失败超过 10 次返回 429；请求体上限 1 MiB（MCP 与照片接口 `MAX_PHOTO_BODY_BYTES` 48 MiB，v3.2.12）。健康接口 `/api/v1/health` 不要令牌。
- **写入路径**：工具一律经 `backend.rs` 调用界面所用的 Tauri 命令（`app.state::<AppState>()`），不要直接写库；写入成功后 `Backend::changed` 广播 `data-updated` 并刷新托盘。工具在 `spawn_blocking` 中执行。合并中（`is_merging`）写入返回 `busy`；便签窗口打开时不改正文（`sticky_open`）。
- **工具与权限**：新增工具在 `tools.rs::tool_defs` 登记访问级别（`Read` / `Write` / `Delete`），`tools/list` 只列出当前权限允许的；“允许删除”依赖“允许修改”。修改类工具支持 `expectedUpdatedAt`（REST 用 `If-Match`），新建支持 `requestId`（REST 用 `Idempotency-Key`，内存缓存 10 分钟）。
- **MCP**：无状态 Streamable HTTP 子集——`POST /mcp` 一次一条 JSON-RPC 消息，只回 JSON；通知回 202；`GET /mcp` 回 405；工具执行失败放在结果的 `isError`，未知工具 / 方法才用 JSON-RPC 错误。
- **物品收纳工具（v3.2.10）**：`local_api/inventory.rs`（10 个 `inventory_*` 工具、内存镜像、`Remote` 抽象便于单测）+ `inventory_query.rs`（路径解析、搜索、需关注，纯函数）。另受本机设置 `local_api_inventory_scope`（`none` 默认 / `personal` / `all`）控制：为 `none` 时不列出也不执行；`personal` 只看个人空间。只在云端模式可用，经 `CloudSyncService::inventory_api_from(…, Some("local-api"))` 请求（服务端据请求头 `X-Client-Source` 在动态里标“ · 经本地 AI”，见 `routes/inventory::capture_client_source`），网络请求在工具的阻塞线程里经 `Handle::block_on` 等待（20 秒超时）。每次查询前按 `seq` 补拉增量，连不上时用镜像回答并带 `stale`，写入一律拒绝；写入后发 `inventory-changed` 让收纳界面刷新。搜索规则与前端 `logic.ts` 共用用例 `src/workbench/apps/inventory/testdata/search-cases.json`（两边单测都读），改规则时两边一起改。家庭管理、跨空间移动、永久删除不提供工具；调用记录只记物品名称，不记搜索词。
- **收纳照片工具（v3.2.12）**：`inventory_add_photos` / `inventory_remove_photos`（访问级别 `Write`）与 `inventory_create_item.photos`；照片来源是本机图片路径（只读图片扩展名、≤ 30 MB）或 base64。`local_api/inventory_photo.rs` 用 `image` 库解码、按 EXIF 摆正、垫白底，统一编码为 JPEG（规格同前端 `photos.ts`：长边 1280 / 约 200 KB、不行缩到 1024，缩略图 240），全部编码成功后才经 `Remote::upload_photo`（`inventory_upload_photo` 秒传）上传，再 `PATCH` 整个 `photos` 列表；删除按 `inventory_get_item` 返回的序号（从 1 开始）。
- **阅读成长工具（v3.2.15）**：`local_api/reading.rs`（13 个 `reading_*` 工具，`ReadingRemote` 抽象便于单测）+ `reading_query.rs`（纯函数，与前端共用 `src/workbench/apps/reading/testdata/progress-cases.json`）。受本机设置 `local_api_reading_scope`（`none` 默认 / `self` 只有本人读者 / `all` 全部能管理的读者）控制；只在云端模式可用，经 `CloudSyncService::reading_api_from(…, Some("local-api"))` 请求，服务端阅读动态复用收纳的 `source_suffix` 标“ · 经本地 AI”。每次调用先取读者列表，读者 `version` 变了才重新拉快照，早于快照 `logsSince` 的记录按年份 `logs?year=` 补取；离线时读用镜像带 `stale`、写一律拒绝；写入后发 `reading-changed`。书按 `bookTitle` 匹配（忽略书名号，完全相同优先、其次唯一包含），找不到时报错列出相近的书、**不自动加入书架**；**只提供删除阅读记录**（书与计划在服务端直接删除，不开放）；读者、管理人、邀请、封面、每日提醒不提供工具。调用记录只记读者名与书名。REST 前缀 `/api/v1/reading/readers/{读者 ID 或 me}/…`。
- **本机设置**：`settings.local_api_enabled` / `local_api_port` / `local_api_allow_write` / `local_api_allow_delete` / `local_api_inventory_scope`（v3.2.10）/ `local_api_reading_scope`（v3.2.15）；令牌经 `secrets` 存凭据库（键 `local_api_token`，失败时存 `settings.local_api_token`）。权限与令牌即时生效，开关与端口变化才重启服务。

### 8. 前端、托盘、快捷键与打包陷阱
- **Vue Proxy 与 Tauri 插件实例**：凡是 Tauri 插件返回、带 JS 私有字段（`#field`）的类实例（如 `Channel`、`Update`），一律使用 `shallowRef` 而非 `ref` 存储。
- **`alert` / `confirm`（v3.2.19）**：`tauri-plugin-dialog` 会把两者换成异步命令，依赖权限 `dialog:allow-message`（`src/capabilities.spec.ts` 校验）；`confirm` 返回 Promise，必须 `await`。弹窗内的保存错误优先用 `Modal` 的 `error`。
- **同步命令不要建窗口（v3.2.19）**：非 async 的 Tauri 命令在主线程执行，直接或间接创建窗口会让 Windows 卡死，须放到独立线程。
- **`onMounted` 异常隔离**：多个相互独立的异步初始化操作必须分别用独立的 `try/catch` 包裹，避免单点失败阻断后续初始化。
- **主窗口显示（v3.2.12）**：所有打开主窗口的入口经 `windows::main_window::show`（`tray::show_main` 只是转调）：显示后恢复最小化（Windows 再按 `IsIconic` 确认）、标题栏不在任何工作区时移回、发 `main-window-ping` 心跳（页面在 `src/main.ts` 挂载前注册，回 `main_window_pong`），5 秒无回应 `reload()`，异常写 `<数据目录>/logs/window.log`。`tauri.conf.json` 的主窗口 `visible: false`，`setup` 拿到单实例锁后（非开机自启）再显示。二次启动经 `single_instance::activation`（本机回环端口 + 一次性口令写在数据目录 `.taskreminder.activate`）唤起已运行的实例。
- **托盘与全局快捷键**：托盘刷新走 `tray::request_refresh`（后台线程，勿在持锁或主线程同步调菜单 API）；所有全局快捷键集中在 `shortcuts::apply_shortcuts` 统一注销后注册（`plan` 负责去重，重复的组合键报错不注册）。v3.2.6 的“显示/隐藏主窗口”存本机 `settings.main_window_shortcut`：`NULL` 为默认 `CommandOrControl+Alt+T`，空字符串为用户清除；动作是 `tray::toggle_main`（在最前面时隐藏，否则显示并置前）。v3.2.14 的“呼出聊天”同理存 `settings.chat_shortcut`（默认 `CommandOrControl+Alt+C`），v3.2.16 的“截图”存 `settings.screenshot_shortcut`（默认 `CommandOrControl+Alt+X`），动作是 `screenshot::start_from_shortcut`。“呼出聊天”的动作是 `cloud::toggle_chat`：有独立聊天窗口时切换它，否则经 `open_chat_from_shortcut` 打开主窗口聊天页；主窗口已在前面时只发 `chat-shortcut`，由前端决定切到聊天页还是隐藏；本地模式等同显示/隐藏主窗口。
- **Tauri 版本须成对升级**：`src-tauri/Cargo.lock` 中的 `tauri` 与 `@tauri-apps/api` 的主、次版本必须一致，否则 `tauri build` 会直接报错；升级 Rust 依赖（`cargo update`）时同步升级 npm 包。
- **不可修改的应用内部标识**：`productName` 显示为“任务提醒”，但**严禁修改** `identifier`（`ylfty.top`）、数据目录名 `TaskReminderApp`（`paths.rs`）、凭据库服务名（`secrets.rs`）、自启项名（`autostart.rs`）、Cargo 包名，以及 `bundle.windows.wix.upgradeCode`（`c07d9d18-1428-57a1-8abe-04831ec6eead`，改了会被 Windows 识别为两个应用）。安装目录通过 `wix/install-dir.wxs` 保持在 `Program Files\TaskReminderApp`。

---

## 测试与提交指南

- **前端单测**：Vitest（`pnpm test`），纯函数逻辑优先抽到 `src/*.ts` 配同名 `*.spec.ts`；前端改动至少执行 `pnpm build` 与 `pnpm test`。
- **端到端测试**：Playwright（`pnpm e2e`），使用 `e2e/tauri-mock.js` 模拟 Tauri 运行时（新增前端依赖的后端命令时同步补进 mock）；只断言 DOM 与 `invoke` 参数，切换异步 Tab 后先用 `openTab` 等待 `.section-title` 变更。
- **Rust 测试与检查**：提交前执行 `cargo fmt`、`cargo clippy --all-targets -- -D warnings` 与 `cargo test`（客户端在 `src-tauri/`，服务端在根目录 `--workspace`）；Linux 构建对 `src-tauri/gen/schemas/` 的无关改动不要提交。
- **提交规范**：提交信息使用简短中文祈使句（如 `feat: 新增更新包管理弹窗`、`fix: 修复提醒弹窗缩放定位`）；PR 附简要摘要、测试步骤与 UI 变更截图。
