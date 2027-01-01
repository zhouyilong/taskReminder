# 仓库指南

## 项目结构要点

仓库是前后端分离 + Rust Monorepo：桌面客户端（Vue 3 + Tauri 2，`src/`、`src-tauri/`）、客户端与服务端共享的核心（`crates/core/`）、自托管云端服务（Axum + MySQL，`server/`）和独立部署的 Web 管理后台（`admin-web/`）。目录与模块的分工直接看代码；这里只记代码里看不出来的约定。

### 前端（`src/`）
- 新增窗口入口要同时改 `vite.config.ts` 的多页面配置，并把窗口标签登记到 `src-tauri/capabilities/default.json` 的 `windows`。
- 提醒弹窗（`NotificationApp.vue`）没有待处理提醒时也用来显示聊天“新消息”卡片；页面按 340 × 154 设计，只有一个会话且最后一条是图片时加高到 244（常量在 `scheduler.rs`），改版式时用 `e2e/v3212.spec.ts` 校验内容不溢出。
- 独立窗口（`standalone.html`：标签 `chat` 为独立聊天，`workbench-<应用 key>` 为工作台应用）在登录账号、服务器或模式变化时整页重新加载，不保留旧账号的内存数据。
- 截图窗口与滚动截图控制面板共用 `screenshot.html`（`window.__SCREENSHOT_SCROLL__` 为真时挂载 `ScreenshotScrollPanel.vue`）。
- “便签集合”的内部标识沿用旧名 `todo-sticky`（曾叫“待办清单便签”）。
- 页签定义在 `src/navigation.ts`；新增页签须登记到 `NAV_GROUPS` 的某个组或 `NAV_FOOTER`（单测会校验），当前页所在组不能折叠。
- 设置弹窗按 `src/settingsTabs.ts` 分页，外部跳转用 `useSettings().openSettings(分页)`；模板里直接绑定点击事件时要写 `openSettings()`，否则事件对象会被当成分页参数。
- `src/composables/` 是模块级单例状态；全部 Tauri `invoke` 经 `src/api.ts` 封装；业务纯函数放 `src/*.ts` 并配同名 `*.spec.ts`。
- 组件约定：
  - 全局确认框用 `confirmAction`（`option` 为可选勾选项），独立聊天窗口也挂了一份。
  - `MarkdownNoteEditor.vue` 有 200ms 防抖，提交前必须先调 `flush()`。
  - 循环提醒新建与编辑共用 `RecurringEditModal`；`RecurringMoreFields.vue` 的可用项须与 `recurring.ts::recurringMoreOptions` 一致。
  - 聊天界面的按钮用图标按钮 `.chat-icon-btn`（`is-active` / `is-small`），图标放 `src/chatIcons.ts`，名称写在 `title` 与 `aria-label`（v3.2.22）。
  - 选日期时间（`datetime-local`）或只选时间（`time`）用 `DateTimeInput.vue`，只选日期用 `<input class="input" type="date">`；图片预览一律用 `ImageViewer.vue`（地址与操作由调用方给）；新的聊天开关都加在 `ChatSettingsModal.vue`。
  - 只读 Markdown（如版本说明）用 `MarkdownView.vue`，不用 `v-html`；“更新日志”由 `src/changelog.ts` 在构建时打包 `docs/release-notes/v*.md`。
- 与后台共用的 `src/emoji.ts`、`src/qrLogin.ts`，以及工作台图标库 `src/workbench/icons.ts`（后台经 `admin-web/src/utils/workbenchIcons.ts` 复用），都不得引用 Tauri 或桌面端其他模块。
- 工作台子应用在 `src/workbench/apps/<key>/`（`XxxApp.vue` + `logic.ts` + 单测），各有类名前缀（共用样式 `wba-*`，微盘 `drv-*`，阅读 `rd-*`，收纳 `inv-*`，家庭日历 `fam-*`）；微盘的 `DriveBrowser` 由工作台、聊天侧栏与选择弹窗共用。阅读成长的计划进度、连续天数、默认周期与 Rust `local_api/reading_query.rs` 共用 `src/workbench/apps/reading/testdata/progress-cases.json`。
- `src/styles.css` 是全部窗口共用的全局样式与主题令牌，组件私有样式写在 `.vue` 内；聊天样式在 `src/chat.css`。

### 共享核心与云端服务
- 农历以 `crates/core/src/lunar.rs`（1900–2100 年）为准；`tests/lunar_icu.rs` 与 ICU 比对，参照数据由 `scripts/lunar-icu-fixture.mjs` 生成。
- 服务端迁移在 `server/migrations/`，启动时由 `sqlx::migrate!` 自动执行；`server/tests/` 是 MySQL 集成测试。
- `server/Dockerfile` 以非 root 用户 `appuser` 运行，持久化目录在 `/var/lib/task-reminder/` 下；新增持久化目录时 Dockerfile 与 `deploy/docker-compose.yml` 的卷一起加。语音通话中继 `coturn` 在 compose 的 `calls` profile 里，`.env` 设了 `COMPOSE_PROFILES=calls` 才启动。

### Web 管理后台（`admin-web/`）
- 与客户端、服务端镜像完全解耦：**桌面端不得出现任何指向后台的入口、链接或地址**；`server/Dockerfile` 与镜像工作流不构建、不托管后台。
- 后台设计令牌 `admin-web/src/styles/tokens.css` 的命名与取值同 `src/styles.css`，改桌面端令牌时同步。
- 后台的结构、构建与其他约定见 `admin-web/AGENTS.md`；部署以 `docs/guide/admin-web-deploy.md` 为准。

### 桌面端后端（`src-tauri/`）
- SQLite 迁移在 `src-tauri/migrations/`，新增后必须在 `db/migrations.rs` 的 `migration_scripts()` 中登记；新增同步列还须登记到 `sync_schema.rs` 的 `SYNC_TABLES`（单测会校验）。
- 图标源文件在 `src-tauri/icons/source/`（`icon.svg`、`icon-small.svg`），修改后运行 `python3 src-tauri/icons/source/render.py` 重新生成（需 `cairosvg`、`pillow`）。Mac 菜单栏图标（`tray-mac*.svg`）用 `node src-tauri/icons/source/render-tray-mac.mjs` 生成。
- 安装目录由 WiX 片段 `src-tauri/wix/install-dir.wxs` 固定为 `Program Files\TaskReminderApp`。

### 文档与 CI
- `docs/ROADMAP.md`：路线图与变更记录；`docs/task/`：版本需求与技术策划；`docs/release-notes/`：各版本发布说明；`docs/guide/`：部署、发版与手机端对接指南。
- Mac 打包（`macos-release.yml`）只读取 `macos-release-cache.yml` 在 main 上生成的缓存，两者的 `CARGO_PROFILE_RELEASE_LTO` 与构建命令必须一致。
- CI（`.github/workflows/ci.yml`）忽略 `docs/**`、`**/*.md`、`deploy/**`；`e2e` 任务固定 `ubuntu-24.04`，升级 Playwright 前不要改成 `ubuntu-latest`。

---

## 构建、测试与开发命令

- 前端：`pnpm build`（类型检查 + 打包到 `dist/`）、`pnpm test`（Vitest）、`pnpm e2e`（Playwright，Tauri 运行时由 `e2e/tauri-mock.js` 模拟）；其余脚本见 `package.json`。
- `pnpm tauri dev` 运行完整桌面应用，界面停留在旧版时先执行 `pnpm build`；`pnpm tauri build --bundles msi` 构建 Windows MSI（产物在 `src-tauri/target/release/bundle/msi/`）。
- 后台：`pnpm admin:dev`（`http://127.0.0.1:5180`，`/api` 代理到 `TASKREMINDER_DEV_SERVER`，默认 `http://127.0.0.1:8080`）、`pnpm admin:build`、`pnpm admin:test`。
- Rust 有两个独立工作区，分别检查：
  - 客户端：在 `src-tauri/` 里执行 `cargo fmt --check`、`cargo clippy --all-targets -- -D warnings`、`cargo test`。
  - 共享核心与服务端（仓库根）：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace --locked`（运行 `server/tests/` 集成测试需设置 `TEST_DATABASE_URL=mysql://...`）。

---

## 版本与发版

- 升级版本号、写发布说明、打包上传更新包、更新线上服务端的完整清单与步骤在 `docs/guide/release.md`，**发版或改版本号前先读它**。
- 不要随应用版本改动：`crates/core/src/protocol.rs` 的 `SCHEMA_VERSION`（当前 `3.0.0`，只代表云端同步协议版本，`server/tests/integration.rs` 会校验）；`src-tauri/migrations/` 与 `server/migrations/` 的历史迁移只追加、不修改。

---

## 编码风格与 UI 样式约定

- **代码格式**：`.vue` / `.ts` / `.css` 使用 2 空格缩进；Vue 组件用 `PascalCase`；TS 变量/函数用 `camelCase`，类型用 `PascalCase`；CSS 类名用 `kebab-case`；Rust 使用 `snake_case` 与 `cargo fmt`。
- **设计令牌**：颜色一律使用 `src/styles.css` 中 `:root`（深色）与 `.light-theme`（浅色）定义的令牌（`--bg-*`、`--text-*`、`--primary*`、`--success-*`、`--warning-*`、`--danger-*`、`--violet-*`、`--chart-*`），禁止写死颜色；新增令牌须在深浅两套主题同时补齐。
- **配色风格（v3.2.25）**：晴空（默认，取值就在 `src/styles.css`）、松石、石墨（`src/skins.css` 只写与晴空不同的令牌），与深浅模式任意组合；由 `src/skin.ts` 写到 `<html data-skin>`，本机 `appSkin` 保存，经 `app-skin-changed` 通知其他窗口，新窗口入口须调 `installSkin()`。圆角、控件高度、选中态等形状也走令牌（`--radius*`、`--control-height`、`--nav-active-*`、`--card-border` 等），不要按风格单独写组件样式；主色底上的文字用 `--text-on-primary`。齐全与对比度由 `src/skin.spec.ts` 校验；便签、便签集合的纸张颜色不随风格变。
- **字体与层级**：统一使用 `var(--font-sans)`（禁止引用未打包的 Web 字体）；文字层级为 `--text-title` > `--text-base` > `--text-muted` > `--text-faint`。
- **常用组件类**：`.cell-title` / `.cell-muted` / `.cell-time` / `.cell-empty`；`.chip` / `.status-pill` / `.time-chip`；`.table-card` / `.composer-card` / `.search-field`；弹窗里“左标签右控件”的表单用 `.form-grid` + `.form-grid-label` / `.form-grid-control`（`Modal` 的 `size="form"`）；空表用 `tr.table-empty-row > td[colspan] > .table-empty`；圆形勾选框用 `.check-round`；统计卡片用 `.stat-row > .stat-tile` / `.stats-card` / `.segmented`。
- **主题与响应式验收**：改动样式后须同时检查三种配色风格、深色/浅色主题、侧边栏展开/收起，以及宽度 `< 980px`（侧边栏切换为横向标签栏）三种形态。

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
- **环境变量**：`REFRESH_TOKEN_REUSE_GRACE_HOURS`（默认 24，v3.2.3）、`ADMIN_DATA_ACCESS_ENABLED`（默认 `true`）、`BUSINESS_TIMEZONE`（默认 `Asia/Shanghai`）、`AUDIT_RETENTION_DAYS`（默认 180）、`TRUST_PROXY_HEADERS`（默认 `false`，仅经可信代理访问时开启）。集成测试构造 `ServerConfig` 时需补齐这些字段，构造状态用 `AppState::new`。

### 0.1 扫码登录（v3.2.7）
- **谁来扫**：已登录的手机 App（独立项目）扫桌面端登录框或后台登录页上的二维码并在手机上确认；对接说明以 `docs/guide/qr-login-mobile.md` 为准，改接口时同步更新。
- **两把钥匙**：二维码内容 `taskreminder://qr-login?v=1&code=<随机码>` 只含 `code`（不含服务器地址与令牌）；取令牌要用只发给发起方的 `pollToken`。服务端 `QrLoginHub` 只存二者的 SHA-256，会话 2 分钟、一次性，只在内存（重启即失效）；确认后在发起方下一次轮询时才经 `auth::issue_login` 建会话并返回令牌，随即删除会话。
- **规则**：只有扫码的账号能确认；设备 ID 以 `web-console-` 开头的发起方是后台登录，扫码与确认都校验 `console.access`；`poll` 对不存在 / 令牌不符 / 已取走一律返回 `expired`。创建按 IP、手机端操作按账号限流（`qr_create_limiter` / `qr_mobile_limiter`）。
- **客户端**：只有健康接口 `authFeatures` 含 `auth.qr` 时显示“扫码登录”；桌面端 `pollToken` 不交给前端；倒计时用 `qrClockSkew` 换算成本机时间；关闭登录框或切回密码登录时调 `cancel`。二维码颜色用令牌 `--qr-bg` / `--qr-fg`（任何主题都是浅底深码）。

### 0.2 工作台与子应用（v3.2.8）
- **内置清单是唯一来源**：`crates/core/src/workbench.rs` 的 `BUILTIN_APPS` / `BUILTIN_CATEGORIES`。新增子应用要同时：在清单登记（`since_version` 写首发版本）、在 `src/workbench/registry.ts` 注册组件、图标只用 `WORKBENCH_ICONS` 里的（新增图标要同时改 core 与 `src/workbench/icons.ts`），单测会比对三者。
- **服务端登记**：启动时 `bootstrap::ensure_workbench_catalog` 只插入 `workbench_seeds` 里没有的项——后台改过、删过的不会被写回；不要在迁移里写死应用数据。后台每次改动在同一事务里加 `workbench_meta.catalog_version`，提交后 `events.publish_all(ServerEvent::Workbench)`，并写审计。
- **客户端**：目录 = 服务端已上架 ∩ 本机注册表 ∩ `minClientVersion` 满足；本地模式与旧服务端用 `WorkbenchCatalog::builtin()`。常用在云端模式（服务端声明 `workbench.prefs`）跟账号存服务端，`PUT` 整体覆盖；目录缓存、常用待推送、最近使用存前端本地存储，键带账号（`local` / `cloud:<用户 ID>`）。
- **打开方式（v3.2.12）**：`openApp` 按 `resolveOpenMode`（`catalog.ts`）决定独立窗口或工作台内标签；默认独立窗口的在 `DEFAULT_WINDOW_APPS`（`inventory`、`drive`、`family`），本机存 `workbench.openModes`（不分账号，与默认值相同时不保存）；独立窗口打不开时退回标签。独立窗口由 `windows/standalone.rs::open_standalone` 创建，同一应用复用一个窗口，只接受内置清单里的 key。
- **工作台设置（v3.2.15）**：入口在工作台首页“设置”（`WorkbenchSettings.vue`；主设置里没有打开方式），对所有应用通用（行由目录生成，新应用自动出现），改动立即生效、只存本机。标签上限 `workbench.maxTabs`（1–6，默认 3）：超出时经 `trimTabs` 关掉最久没用的（`tabUsage` 记切换顺序，只在本次运行中），调小上限立即收敛，当前标签不关。子应用需要专属设置时在 `registry.ts` 的 `WORKBENCH_APP_SETTINGS` 登记组件（显示在该应用那一行下方），不要往主设置里加。
- **“今天”页需要关注与角标（v3.2.26）**：条目规则在 `apps/<key>/attention.ts`（纯函数），取数与缓存在同目录 `attentionSource.ts`，在 `registry.ts` 的 `WORKBENCH_ATTENTION` 登记；`useAttention` 只在主窗口运行，每个账号一套来源，切换账号即丢弃。工作台角标只由它写（`setBadge`），子应用不要自己写角标。请求量要控制住：启动只核对列表，序号 / 版本没变的不取明细，之后由 `*-changed` 事件合并触发（`refreshQueue.ts`）。只在页面显示，不弹窗、不响铃、不写提醒记录。开关（`workbench.attentionOff`）与忽略（`workbench.attentionIgnored.<账号>`，键 + 日期）只存本机。
- **打开到指定页面（v3.2.26）**：`openApp(key, target)`，类型 `WorkbenchTarget`；标签直接写 `workbench/target.ts`，新独立窗口经 `__WORKBENCH_TARGET__` 注入，已打开的窗口收 `workbench-open-target`。子应用用 `sdk.useOpenTarget` 接收，有弹窗时只把窗口带到前面、不切换。
- **子应用约束**：只经 `src/workbench/sdk.ts` 与外部交互，不直接 `invoke`；需要后端能力时在 `sdk.ts` 加白名单方法；本机数据只用 `appStorage`（不进业务库、不同步、不进备份）。

### 0.3 物品管理（v3.2.9；v3.2.24 由“物品收纳”改名，内部标识 `inventory` 等不变）
- **只存云端**：收纳数据在 MySQL（`inventory_*` 表），不进 SQLite 业务库、同步表、备份与导出，与 `SCHEMA_VERSION` 无关；本地模式只显示说明页。客户端只缓存（离线只读快照、照片）。健康接口 `inventoryFeatures` 含 `inventory.core` 才可用，`inventoryPhotoMaxBytes` 为照片上限。
- **空间模型**：每人一个个人空间（`personal_owner` 生成列唯一，首次 `GET /inventory/spaces` 时创建）+ 最多 5 个家庭；家庭两级角色（`owner` 唯一 / `member`），邀请须对方同意。所有接口先 `require_member`（非成员一律 404）。
- **写入与增量**：写操作经 `bump_seq` 锁空间行、序号加一并写到改动的每一行，同时写动态（`inventory_activities`，服务端生成中文 `summary`）；提交后 `notify_space` 经 SSE `event: inventory` 通知成员（`kind`：`data` / `members` / `invite` / `removed`）。客户端 `changes?after=` 补拉（含墓碑）；清理任务物理删除墓碑时推进 `min_seq`，更早的游标返回 410，客户端重新加载快照。编辑只提交改动字段（`ItemPatch` 用 `Presence` 区分省略与清除），字段级后写为准，不做 409。
- **删除与移动**：删除只写 `deleted_at`（回收站 30 天），“永久删除”写 `purged_at`（墓碑保留到清理）。跨空间移动 = 目标空间新建一行（新 ID，分类按同名匹配）+ 源空间写不进回收站的墓碑（`move_items_to_space`）。创建家庭时“移入个人数据”直接改 `space_id`，并把个人空间 `min_seq` 推到新序号。
- **照片**：前端统一重新编码（`photos.ts`：大图长边 ≤ 1280 px、WebP 质量 0.72 起逐级降到约 200 KB 以内，再不行缩到 1024 px；缩略图 240 px；WebP 不可用回退 JPEG），服务端只收 WebP / JPEG / PNG（文件头判定）、不做图像处理；文件按 SHA-256 存 `<INVENTORY_FILES_STORAGE_DIR>/<前两位>/<哈希>`，`inventory_item_files` 记引用，下载须该空间有物品引用，未引用超过 24 小时的由清理任务删除。
- **加入待办**：`inventory_create_todo` 经 `DbManager::create_generated_todo`（与循环提醒生成待办共用），ID = `inventory_todo_id(物品, 类型, 日期)`（命名空间前缀**不得修改**），已有行（含墓碑）不再生成（`inventory_todo_states` 按同一 ID 查 `none` / `active` / `done`，v3.2.26）；截止为那一天 17:30（已过则今天 / 明天 17:30），标签 `物品`（v3.2.24 前为 `收纳`），标题前缀 `[物品]`。
- **采购（v3.2.24）**：表 `inventory_purchases`，状态只有 `pending` → `received`，能力 `inventory.purchase`（客户端没有时隐藏全部采购入口，提醒页退回“生成购物清单”）。服务端在 `routes/inventory/data/purchases.rs`（`data.rs` 的子模块，复用 `WriteCtx`），快照只带待购买与近 400 天入库的；删除直接写 `deleted_at` + `purged_at`（不进回收站）。库存不足自动加入只经 `auto_restock`（物品新建 / 修改 / 批量后，从“不缺”变成“缺”且没有待购买时），判定用 core 的 `needs_restock`。入库（`receive_purchases`）：补货加到原物品并更新单价与购买日期，否则新建物品；`locationId` 省略为默认位置、`null` 为未放置，已入库的跳过（幂等）。前端纯函数在 `apps/inventory/purchase.ts`（配 `purchase.spec.ts`）。
- **采购发到家庭待办（v3.2.28）**：能力 `inventory.purchase_family`（家庭日历可用时才声明），只用于家庭空间。一项采购同一时间只在一条家庭待办里（`family_entry_id`，待办删除后保留、接口不返回）；待办勾完成只写 `bought_at` / `bought_by`，**状态仍是 `pending`**，统计“待购买”时要排除（前端 `toBuyOf` / `boughtOf`）。联动都在同一事务：物品侧在 `routes/inventory/data/family_todo.rs`，待办侧与清单文字在 `routes/family/purchases.rs`（只改与系统生成文字一致的行，待办已完成时不动）。**加锁顺序固定为先 `family_boards`、后 `inventory_spaces`**（写 `family_entries` 会因外键锁空间行，反过来会死锁）：新增会改动已关联采购项的写操作，须用 `begin_linked` 开始事务，改动前后调 `linked_before` / `sync_linked`；改动家庭待办的完成或删除状态时调 `family_todo_changed`。
- **改名**：工作台目录的旧名称由 `bootstrap.rs` 的 `BUILTIN_RENAMES`（种子 `rename:inventory:3.2.24`）只在仍是旧默认值时改写；以后内置应用改名照此加一条，不要在迁移里改数据。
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

### 0.5 家庭日历（v3.2.27）
- **只存云端，与我的待办分开**：数据在 MySQL（`family_*` 表），不进 `tasks`、SQLite 业务库、同步表、备份与导出，与 `SCHEMA_VERSION` 无关；只在日历、今天、便签、便签集合与 `get_agenda` 里合在一起显示。家庭、成员与邀请沿用 `inventory_spaces` / `inventory_members` / `inventory_invites` 与 `/inventory/spaces…` 接口，个人空间不可用。健康接口 `familyFeatures` 含 `family.core` 才可用（`FAMILY_ENABLED` 默认 `true`，且要求 `INVENTORY_ENABLED`；集成测试构造 `ServerConfig` 时需补齐）。
- **规则只有一份**：重复展开、提醒对象与提醒时刻只在 `crates/core/src/family_rules.rs`，校验在 `family.rs`；前端经 `family_occurrences` 取展开结果，不要在前端再实现一遍。提醒对象 = 相关的人里有账号的，一个都没有时为全家。
- **服务端**：每个接口先校验家庭成员（非成员与个人空间一律 404）；写操作锁 `family_boards` 行、用它自己的 `seq`（不动 `inventory_spaces.seq`）、写动态，提交后经 SSE `event: family` 通知。`createdBy` / `doneBy` 等存**家人 ID**，不是账号 ID；`family_people` 由 `ensure_people` 按成员表比对维护，行不物理清理。改备注须带 `noteRev`，不一致返回 409 `NOTE_CONFLICT`；其他字段后写为准。`admin::delete_user` 在同一事务里调 `family::handle_user_deleted`。
- **桌面端镜像在 Rust**（`src-tauri/src/family/`）：没有打开应用也要提醒，所以由 `FamilyService` 取数、落盘（`cache/family/<用户>/`）并发 `family-changed`；写请求只经 `FamilyService::api`（`sdk.family.request`），成功后先更新镜像再返回。
- **提醒**：走 `ReminderScheduler::handle_family`（类型 `FAMILY`）。提醒记录 ID 由账号 + 内容 ID + 哪一次 + 提醒时刻算出（`alerts::record_id`，**命名空间不得修改**），这样多台电脑写的是同一条、能互相撤下。弹窗的“完成”先请求服务端，成功才撤下；“稍后提醒”只存本机。家庭弹窗由 `withdraw_family` 按镜像撤下。
- **其他页面**：主窗口用 `useFamily`（日历、今天只读叠加，待办可勾掉，不能拖动改期）；统计不计入家庭提醒。“需要关注”只列与自己有关的：今天之前逾期的待办、7 天内别人新安排给自己的（点开或忽略后消失）。
- **便签集合**：家庭待办经 `family_sticky_todos` 单独成组，不进 `todoStickyItems`；重复的到当天才显示，底部输入框只添加自己的待办。
- **家庭便签**：`sticky-family.html` + `FamilyStickyApp.vue`，标签 `sticky-family-<内容 ID>`，窗口由 `windows/family_sticky.rs` 管理；位置、大小、颜色、锚定与是否打开只存本机 `settings.family_stickies`（按账号）。与普通便签共用的收尾、标题、锚定逻辑在 `src/stickyWindow.ts`；新增按标签前缀处理便签的代码时，三种窗口（`sticky-note-item-`、`sticky-todo-list`、`sticky-family-`）都要覆盖。备注冲突只在 `familySticky.ts` 的 `createStickySession` 处理，不要直接覆盖对方的。
- **手机端对接**以 `docs/guide/family-mobile.md` 为准，改接口时同步更新。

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
- **左上角全局状态区**：`buildModeBadge` 统一生成徽标（合并进度 > 同步中 > 连接状态）；同步动效由 `useCloud` 的 `syncIndicator` 驱动（后端 `syncing` 状态或前端手动同步，最短展示 800ms），不要在各入口单独做同步动效。点击徽标的动作由 `ModeBadgeView.action` 决定（云端已连接时立即同步，本地模式与需要登录时打开设置，离线时立即重连）。新版本提示只在标题栏版本号处（`src/update.ts` 的 `buildVersionBadge`），不使用全局横幅。
- **离线自动恢复（v3.2.4）**：`sync_now_async` 失败（非认证错误）后经 `schedule_sync_retry` 退避重试（5、10、20、40、60 秒），成功即复位；SSE 读流 45 秒（`SSE_IDLE_TIMEOUT`，v3.2.5 起，服务端心跳 20 秒）无数据判定断线；重连退避 2–15 秒，等待可被 `reconnect_notify` 唤醒；`spawn_wake_watcher` 发现墙上时间跳变（休眠唤醒）时 `reconnect_now(true)` 重建连接。被新连接取代的旧 SSE 循环不得再改状态（先比对 `sse_generation`）。前端网络恢复 / 窗口激活时调 `cloud_reconnect(force=false)`（只在离线时生效），离线时点徽标是“立即重连”（`ModeBadgeAction = "reconnect"`）；`CloudStatus.retryAt` 为下次自动重连的 Unix 毫秒。
- **刷新令牌（v3.2.3）**：服务端每次刷新都轮换令牌，客户端一律经 `cloud/token.rs` 的 `TokenManager`：同一时间只刷新一次（排队者拿到锁后先看缓存）、刷新在独立任务里完成（调用方被取消也会保存新令牌）、被拒时只在本地令牌仍是发出去那枚时才清空并写 `settings.cloud_auth_lost_reason`。收到 401 后用 `refresh_token_after_rejected(被拒的访问令牌)`，不要自己发 `/auth/refresh`。退出前推送（`push_before_exit`）只用缓存中的访问令牌，不刷新。服务端 `user_sessions.previous_refresh_token_hash` 在新令牌被使用前、`REFRESH_TOKEN_REUSE_GRACE_HOURS`（默认 24，0 关闭）内仍可换取一次。`load_refresh_token` 读取凭据库失败时返回错误（按离线重试），不要当成未登录。
- **网络代理与 HTTP 客户端（v3.2.5）**：所有客户端经 `http.rs` 构建；本机设置 `settings.network_proxy_mode`（`none` 直连，默认 / `system` 跟随系统）在启动时先于任何客户端经 `http::set_proxy_mode` 生效。reqwest 只在**构建时**读取系统代理（环境变量、Windows 注册表手动代理，不支持 PAC），云端服务的客户端是 `http::SharedClient`，SSE 断线、`reconnect_now(force)`、改代理设置时 `rebuild_clients()` 重建；不要把 `reqwest::Client` 长期存起来。SSE 读流循环中触发的同步一律 `spawn_event_sync()`（`Coalescer` 合并），不要在读流里 `await` 同步。
- **凭据存放（`secrets.rs`）**：云端 Refresh Token 在 Windows 上存系统凭据管理器（服务名 `TaskReminderApp`，开发构建 `TaskReminderApp-dev`，条目名 `{设备 ID}:cloud_refresh_token`），`settings.secret_storage` 记为 `keyring`；其他平台或写入失败时回退至本地数据库（`db`）。测试中的 `DbManager::new` 不访问系统凭据库，需要时用 `DbManager::with_secret_store` 注入 `secrets::MemoryStore`。

### 2. 提醒调度、循环规则与节假日
- **同步不清队列**（v3.1.1）：只有活动库真正切换时才清空提醒队列（`reset_and_reschedule`）；同账号增量同步用 `reschedule_after_sync`（重排计时器并对账队列，只撤下已处理或删除的项）。`apply_remote_changes` 只写入并统计确实有变化的行，避免推送回声触发刷新。
- **提醒队列与防重**：所有触发提醒的路径一律经 `ReminderScheduler::handle_task` / `handle_recurring`（持有 `fire_lock` 并按提醒记录判重），禁止绕过直接写记录或弹窗；一次性提醒只补发 7 天内错过的（`MISSED_REMINDER_LOOKBACK_DAYS`）。
- **勿扰与原生通知**：提醒入队后经 `ReminderScheduler::present` 处理——勿扰时段内只更新已有弹窗、不主动弹出、不播全屏效果、不发系统通知，并记 `quiet_held` 待结束时统一弹出。
- **全屏提醒效果与多屏定位**：仅 Windows 启用（`attention::supported`）；创建效果窗口与托盘“查看待处理提醒”均须在后台线程执行，避免 Windows 主线程死锁。弹窗与效果定位使用物理像素（`attention::popup_position`）。
- **循环模式兼容**：`schedule_weekdays` 存每周多天位掩码，同时写入 `schedule_weekday`（最早一天）兼容旧版；状态与模式由 `kinds.rs` 强类型枚举承载，**不认识的值原样保留（`Unknown`）**且本机不调度、不改写。
- **扩展循环规则（v3.2.0）**：`YEARLY`、`LUNAR_YEARLY`、`EVERY_N_WEEKS`、`EVERY_N_MONTHS` 的参数存 JSON 同步列 `recurring_tasks.repeat_options`，读写经 `recurrence/extended.rs`（`store_options` 只保留本模式用到的键，未知键原样保留）。农历提醒以 `lunar.rs` 的表为准，不要改用 ICU / `Intl`（日历视图的农历小字才用 `Intl`，仅供显示，极少数日期会差一天）。
- **提前提醒（v3.2.0）**：`repeat_options.advanceDays`，在原定时间之外提前 N 天多提醒一次；上限由 `max_advance_days` 决定（每月类 14 天，每隔 N 周为 7N − 1 天且不超过 30，每隔几个月与每年类 30 天，其余模式不支持），前端 `recurring.ts::maxAdvanceDays` 须一致。`advanceWorkday`（v3.2.22，只认 `true`，只随 `advanceDays` 保留）：提前的那天不是法定工作日时经 `shift_to_workday` 往前挪到最近的工作日，总提前天数不超过上述上限（找不到时用原来那天）；节假日数据更新后 `reschedule_workday_tasks` 对它重新计时。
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

### 3. 桌面便签与便签集合
- **窗口 URL 与 Linux 兼容**：所有 Tauri 窗口一律使用 `WebviewUrl::App(...)`，不要在开发模式使用 External URL（Linux WebKitGTK 会拒绝远程源 `invoke`）。Linux 下关闭便签透明并通过初始化脚本注入数据（样式挂在 `html.sticky-note-mode.is-linux`）。
- **贴边吸附（Windows）**：便签 `maximizable(false)`；`windows/sticky.rs` 的 `snap::install` 在 `WM_SYSCOMMAND` / `SC_MOVE` 前临时去掉 `WS_THICKFRAME | WS_MAXIMIZEBOX` 以屏蔽 Aero Snap。**禁止在窗口子类过程里直接调用 Tauri 窗口 API**，必须派发到后台线程；子类只在主线程挂载。
- **摆放、锚定与尺寸**：
  - 新便签位置统一由后端 `sticky::beside_position` → `placement::place_beside` 计算（右/左/下/上避让其他便签），前端不自算坐标；从清单便签打开总放在清单旁。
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
- **客户端提醒（v3.2.4）**：是否提醒由后端 `alert_for` 判定（本人与系统消息、免打扰、勿扰时段、正在查看的会话一律不提醒）；合并与节流统一在 `chat_alert::ChatAlertCenter`：按会话合并成提醒弹窗窗口里的“新消息”卡片（`scheduler::show_chat_popup`，不抢焦点；有待处理提醒时提醒优先，`publish_queue` 在卡片还在时不隐藏窗口），用户“忽略”后冷却 2 分钟，提示音全局 10 秒、系统通知全局 60 秒最多一次（系统通知跟随 `native_notification_enabled`），主窗口在前台时只响提示音。有未查看的新消息时托盘图标闪动（由 `tray_flash.rs` 负责，见下文）；打开会话、上报已读、其他设备读过 / 清空都会经 `chat_alert_mark_seen` 移除。聊天**仍不得**播全屏效果、写提醒记录或参与“再次提醒”。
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
- **文件传输助手（v3.2.21）**：会话类型 `transfer`，只有本人一个成员，由 `conversations::ensure_transfer` 在取会话列表时创建，唯一键 `transfer_key` 复用 `direct_key` 列。v3.2.22 起有自己的会话微盘（只有本人，微盘列表中排在“我的微盘”之后）；删除与清空直接删消息行，收藏的快照保留；删账号时 `delete_transfer`。界面按 `kind === "transfer"` 隐藏免打扰、撤回、通话与正在输入，新增按会话类型区分的文案时要覆盖它。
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
- **打开文件夹（v3.2.18）**：`chat_open_folder` 先用记录的本机路径（文件还在就算，被用户改过也打开它），没有才存到“下载\任务提醒”（同名同内容复用，否则加序号，绝不覆盖）；只在资源管理器中选中，不直接运行文件。`ChatFileSource` 是对象参数 `source`：`{conversationId, messageId}`、`{favoriteId}`、`{driveKey, nodeId}` 或 `{shareCode, nodeId, token}`（v3.2.23，serde 无标签枚举，分享变体排在最前）。
- **保存文件进度与取消（v3.2.26）**：保存 / 打开文件夹一律经 `useDownloads`（微盘经 `sdk.ts`），不要直接调 `api.chatSaveFile` / `chatOpenFolder`。后端 `cloud/downloads.rs` 按 `downloadId` 登记，进度事件 `chat-download-progress` 只发给发起的窗口；目标文件与缓存都在下载完并校验哈希后才写，取消（`chat_cancel_download`）不留文件、返回空值。同一文件（SHA-256）下载中不重复开始，完成与取消的提示统一由 `DownloadBar` 显示。
- **微盘分享（v3.2.23）**：能力 `drive.share`（`DRIVE_SHARE_ENABLED` 默认 `true`；`DRIVE_SHARE_BASE_URL` 可选，用于拼对外链接；集成测试构造 `ServerConfig` 时需补齐）。服务端在 `routes/chat/drive/share.rs`（`drive.rs` 的子模块，复用 `begin` / `finish` / `Tree`），表 `drive_shares` / `drive_share_items`；文件夹分享是“活的”，每次打开按当前目录树展开。分享人能否访问每次实时判断（账号启用 + 会话成员），失去访问即失效。提取码原文保存（分享人可再次查看），访问令牌 = HMAC(`JWT_SECRET`, `drive-share:` + 分享 ID + `:` + 提取码)，改提取码即失效；试错、查询与创建都经 `SendLimiter` 限流（`exceeded` 只看不计）。公开页面 `/s/{code}` 是 `server/assets/share/` 的静态文件（`include_str!` 编进二进制，严格 CSP，只用 `textContent` 渲染，接口用相对地址），改它不需要前端构建；公开下载复用 `serve_attachment`。分享的文件列表带 `thumbnailSha256`（桌面端按哈希校验缓存）。客户端入口都在微盘应用里；聊天里点到分享链接经 `drive/opener.ts` 由 `ChatView` 弹出 `ShareOpenModal`。
- **新消息卡片缩略图（v3.2.16）**：`ChatDigestItem.image` 为最后一条图片消息的附件，弹窗经 `chatFileUrl` 取缩略图；弹窗高度只由 `scheduler::popup_height` 决定，内容变化后调 `fit_popup`（底边不动）。消息撤回经 `ChatAlertCenter::retract` 去掉内容与缩略图。
- **Esc（v3.2.6）**：聊天页的 Esc 由 `ChatView` 处理视图级 `escape`：先关右键菜单，再交给 `ChatThread.handleEscape()`（图片预览 → 表情 → 搜索 → 引用），都没有时 `getCurrentWindow().hide()`。

### 6. 四象限、专注计时与回顾（v3.2.2）
- **四象限**：不新增字段，重要 = 优先级 ≥ 中（2），紧急 = `urgent`（`src/quadrant.ts`）。拖动只经 `set_task_quadrant` 一次写入两列；只在跨过“重要”边界时改优先级。
- **计时记录同步表 `time_sessions`**：每行是一个已结束的专注段，进行中的计时只存本机 `settings.focus_state`。`SyncChangeSet.time_sessions` 为空时不输出，旧版本忽略；客户端只在健康接口声明 `time.sessions` 时推送（`CloudSyncService::server_supports`，SSE 重连时清缓存），否则留在 `pending_mutations`。新增后来的同步表时在 `SYNC_TABLES` 填 `create_sql`（列全部用 `initial`），`ensure_sync_columns` 给旧库建表，`merge_table` 在源库缺表时跳过。
- **服务端迁移的约束名**：MySQL 外键名在库内唯一，新表的约束与索引名要带表名前缀（如 `fk_time_sessions_user`），不要与已有表重名（`fk_sessions_user` 已属于 `user_sessions`）。
- **计时器在后端**（`focus.rs`）：状态推进全是纯函数（`advance` / `restore` 等），`FocusService` 按墙上时间唤醒（最长 60 秒心跳）。重启时距上次心跳超过 2 分钟视为在心跳时暂停。到点提示经 `AttentionPayload::for_focus` 播放全屏效果（类型 `FOCUS`，提示文字放 `hint`），不进提醒队列、不写提醒记录；勿扰时段内不提示，提示音由主窗口收到 `focus-alert` 后播放。
- **回顾**：偏好与“已看过”存本机 `settings.review_prefs` / `review_state`；弹出哪一张由前端 `review.ts::pendingReview` 决定（上周 > 下班今日 > 昨日），后端 `review.rs` 只在下班时间到点显示主窗口并发 `review-due`。周回顾看过时同时记下昨天，同一天不再弹昨日回顾；没有内容时直接记为看过。

### 7. 本地接口与 MCP（v3.2.3）
- **功能改动要同步（容易漏）**：新增或修改待办、记事便签、循环提醒（含 `repeat_options` 规则键）、物品管理（含采购）、阅读成长、家庭日历的字段或行为时，同一次改动里检查 `local_api/`：工具参数（`tools.rs` 的 `task_fields` / `recurring_fields` 等）、写入（`merge_repeat_options`、`backend.rs`）、输出（`query.rs` 的 `task_json` / `recurring_json`）、日程预估（`recurring_occurrences` 须与 `ReminderScheduler` 的弹出规则一致）、工具说明与 `MCP_INSTRUCTIONS`；有意不提供的在需求文档中写明原因。
- **安全边界**：默认关闭，只绑定 `127.0.0.1`；`http::guard` 校验 `Host`（`127.0.0.1:端口` / `localhost:端口`）、拒绝任何带 `Origin` 的请求（防网页与 DNS 重绑定）、Bearer 令牌常量时间比较、每分钟认证失败超过 10 次返回 429；请求体上限 1 MiB（MCP 与照片接口 `MAX_PHOTO_BODY_BYTES` 48 MiB，v3.2.12）。健康接口 `/api/v1/health` 不要令牌。
- **写入路径**：工具一律经 `backend.rs` 调用界面所用的 Tauri 命令（`app.state::<AppState>()`），不要直接写库；写入成功后 `Backend::changed` 广播 `data-updated` 并刷新托盘。工具在 `spawn_blocking` 中执行。合并中（`is_merging`）写入返回 `busy`；便签窗口打开时不改正文（`sticky_open`）。
- **工具与权限**：新增工具在 `tools.rs::tool_defs` 登记访问级别（`Read` / `Write` / `Delete`），`tools/list` 只列出当前权限允许的；“允许删除”依赖“允许修改”。修改类工具支持 `expectedUpdatedAt`（REST 用 `If-Match`），新建支持 `requestId`（REST 用 `Idempotency-Key`，内存缓存 10 分钟）。
- **MCP**：无状态 Streamable HTTP 子集——`POST /mcp` 一次一条 JSON-RPC 消息，只回 JSON；通知回 202；`GET /mcp` 回 405；工具执行失败放在结果的 `isError`，未知工具 / 方法才用 JSON-RPC 错误。
- **物品管理工具（v3.2.10）**：`local_api/inventory.rs`（12 个 `inventory_*` 工具，v3.2.24 起另有子模块 `inventory/purchase.rs` 的 6 个采购工具，服务端没有 `inventory.purchase` 时返回不可用、内存镜像、`Remote` 抽象便于单测）+ `inventory_query.rs`（路径解析、搜索、需关注，纯函数）。另受本机设置 `local_api_inventory_scope`（`none` 默认 / `personal` / `all`）控制：为 `none` 时不列出也不执行；`personal` 只看个人空间。只在云端模式可用，经 `CloudSyncService::inventory_api_from(…, Some("local-api"))` 请求（服务端据请求头 `X-Client-Source` 在动态里标“ · 经本地 AI”，见 `routes/inventory::capture_client_source`），网络请求在工具的阻塞线程里经 `Handle::block_on` 等待（20 秒超时）。每次查询前按 `seq` 补拉增量，连不上时用镜像回答并带 `stale`，写入一律拒绝；写入后发 `inventory-changed` 让收纳界面刷新。搜索规则与前端 `logic.ts` 共用用例 `src/workbench/apps/inventory/testdata/search-cases.json`（两边单测都读），改规则时两边一起改。家庭管理、跨空间移动、永久删除不提供工具；调用记录只记物品名称，不记搜索词。
- **收纳照片工具（v3.2.12）**：`inventory_add_photos` / `inventory_remove_photos`（访问级别 `Write`）与 `inventory_create_item.photos`；照片来源是本机图片路径（只读图片扩展名、≤ 30 MB）或 base64。`local_api/inventory_photo.rs` 用 `image` 库解码、按 EXIF 摆正、垫白底，统一编码为 JPEG（规格同前端 `photos.ts`：长边 1280 / 约 200 KB、不行缩到 1024，缩略图 240），全部编码成功后才经 `Remote::upload_photo`（`inventory_upload_photo` 秒传）上传，再 `PATCH` 整个 `photos` 列表；删除按 `inventory_get_item` 返回的序号（从 1 开始）。
- **阅读成长工具（v3.2.15）**：`local_api/reading.rs`（13 个 `reading_*` 工具，`ReadingRemote` 抽象便于单测）+ `reading_query.rs`（纯函数，与前端共用 `src/workbench/apps/reading/testdata/progress-cases.json`）。受本机设置 `local_api_reading_scope`（`none` 默认 / `self` 只有本人读者 / `all` 全部能管理的读者）控制；只在云端模式可用，经 `CloudSyncService::reading_api_from(…, Some("local-api"))` 请求，服务端阅读动态复用收纳的 `source_suffix` 标“ · 经本地 AI”。每次调用先取读者列表，读者 `version` 变了才重新拉快照，早于快照 `logsSince` 的记录按年份 `logs?year=` 补取；离线时读用镜像带 `stale`、写一律拒绝；写入后发 `reading-changed`。书按 `bookTitle` 匹配（忽略书名号，完全相同优先、其次唯一包含），找不到时报错列出相近的书、**不自动加入书架**；**只提供删除阅读记录**（书与计划在服务端直接删除，不开放）；读者、管理人、邀请、封面、每日提醒不提供工具。调用记录只记读者名与书名。REST 前缀 `/api/v1/reading/readers/{读者 ID 或 me}/…`。
- **家庭日历工具（v3.2.27）**：`local_api/family.rs`（7 个 `family_*` 工具，`FamilyRemote` 抽象便于单测）+ `family_query.rs`（匹配与输出，纯函数）。受本机设置 `local_api_family_scope`（`none` 默认 / `all`）控制；直接读 `FamilyService` 的镜像，写入经 `FamilyService::api_from(…, Some("local-api"))`，离线时读带 `stale`、写一律拒绝。重复的内容修改、删除必须指明 `scope`，否则报错；家庭或家人找不到、有重名时报错并列出，不自动新建；`requestId` 换算成固定内容 ID。范围为 `all` 时 `get_agenda` 多一个 `family` 数组，只含与自己有关、没完成的，其 ID 不能用于 `complete_task`。调用记录只记标题。REST 前缀 `/api/v1/family/…`。**不提供**：创建 / 解散家庭、邀请与移出、增改家人、恢复已删除、提醒开关。
- **采购发到家庭待办（v3.2.28）**：`inventory_send_purchases` 会写入家庭日历并提醒家人，因此同时受 `local_api_inventory_scope` 与 `local_api_family_scope` 控制（`tools.rs` 的 `SEND_PURCHASES`），服务端没有 `inventory.purchase_family` 时返回不可用；有意不提供“没买到”。
- **本机设置**：`settings.local_api_enabled` / `local_api_port` / `local_api_allow_write` / `local_api_allow_delete` / `local_api_inventory_scope`（v3.2.10）/ `local_api_reading_scope`（v3.2.15）/ `local_api_family_scope`（v3.2.27）；令牌经 `secrets` 存凭据库（键 `local_api_token`，失败时存 `settings.local_api_token`）。权限与令牌即时生效，开关与端口变化才重启服务。

### 8. 前端、托盘、快捷键与打包陷阱
- **Vue Proxy 与 Tauri 插件实例**：凡是 Tauri 插件返回、带 JS 私有字段（`#field`）的类实例（如 `Channel`、`Update`），一律使用 `shallowRef` 而非 `ref` 存储。
- **`alert` / `confirm`（v3.2.19）**：`tauri-plugin-dialog` 会把两者换成异步命令，依赖权限 `dialog:allow-message`（`src/capabilities.spec.ts` 校验）；`confirm` 返回 Promise，必须 `await`。弹窗内的保存错误优先用 `Modal` 的 `error`。
- **同步命令不要建窗口（v3.2.19）**：非 async 的 Tauri 命令在主线程执行，直接或间接创建窗口会让 Windows 卡死，须放到独立线程。
- **`onMounted` 异常隔离**：多个相互独立的异步初始化操作必须分别用独立的 `try/catch` 包裹，避免单点失败阻断后续初始化。
- **主窗口显示（v3.2.12）**：所有打开主窗口的入口经 `windows::main_window::show`（`tray::show_main` 只是转调）：显示后恢复最小化（Windows 再按 `IsIconic` 确认）、标题栏不在任何工作区时移回、发 `main-window-ping` 心跳（页面在 `src/main.ts` 挂载前注册，回 `main_window_pong`），5 秒无回应 `reload()`，异常写 `<数据目录>/logs/window.log`。`tauri.conf.json` 的主窗口 `visible: false`，`setup` 拿到单实例锁后（非开机自启）再显示。二次启动经 `single_instance::activation`（本机回环端口 + 一次性口令写在数据目录 `.taskreminder.activate`）唤起已运行的实例。
- **托盘与全局快捷键**：托盘刷新走 `tray::request_refresh`（后台线程，勿在持锁或主线程同步调菜单 API）；所有全局快捷键集中在 `shortcuts::apply_shortcuts` 统一注销后注册（`plan` 负责去重，重复的组合键报错不注册）。v3.2.6 的“显示/隐藏主窗口”存本机 `settings.main_window_shortcut`：`NULL` 为默认 `CommandOrControl+Alt+T`，空字符串为用户清除；动作是 `tray::toggle_main`（在最前面时隐藏，否则显示并置前）。v3.2.14 的“呼出聊天”同理存 `settings.chat_shortcut`（默认 `CommandOrControl+Alt+C`），v3.2.16 的“截图”存 `settings.screenshot_shortcut`（默认 `CommandOrControl+Alt+X`），动作是 `screenshot::start_from_shortcut`。“呼出聊天”的动作是 `cloud::toggle_chat`：有独立聊天窗口时切换它，否则经 `open_chat_from_shortcut` 打开主窗口聊天页；主窗口已在前面时只发 `chat-shortcut`，由前端决定切到聊天页还是隐藏；本地模式等同显示/隐藏主窗口。
- **Tauri 版本须成对升级**：`src-tauri/Cargo.lock` 中的 `tauri` 与 `@tauri-apps/api` 的主、次版本必须一致，否则 `tauri build` 会直接报错；升级 Rust 依赖（`cargo update`）时同步升级 npm 包。
- **Mac 应用形态（v3.2.31）**：逻辑都在 `src-tauri/src/macos_app.rs`（只在 Mac 编译）。主窗口、独立聊天与工作台窗口都不显示时切成菜单栏应用（程序坞图标消失），显示前调 `show_in_dock`；新增这类窗口要登记到 `is_document`。隐藏主窗口或独立窗口一律经 `windows::hide`（前端用 `api.hideCurrentWindow()`），不要直接 `window.hide()`：全屏时要等退出动画结束再隐藏，否则窗口会重新出现。已激活的菜单栏应用改回普通应用时，须经 `take_menu_bar` 才会换上自己的菜单。自启时先以不可激活方式启动（不抢焦点），再改成菜单栏应用并取消隐藏。
- **Mac 面板与图标**：提醒弹窗与“快速添加”经 `notification_panel.rs` 转成不激活面板，不要对它们调 `show()` / `set_focus()`。菜单栏图标是单色模板 `icons/tray-mac*.png`（源文件在 `icons/source/`，44 × 44、只用透明度），设置图标时按 `tray::APP_ICON_TEMPLATED` 区分。
- **平台文案**：快捷键、托盘等说法一律用 `src/platform.ts`（`shortcutText` / `modKeyLabel` / `trayLabel`），Windows 的输出必须与原文逐字相同。端到端用例要断言平台文案时用 `test.use({ mockPlatform })` 固定平台。
- **不可修改的应用内部标识**：`productName` 显示为“任务提醒”，但**严禁修改** `identifier`（`ylfty.top`）、数据目录名 `TaskReminderApp`（`paths.rs`）、凭据库服务名（`secrets.rs`）、自启项名（`autostart.rs`）、Cargo 包名，以及 `bundle.windows.wix.upgradeCode`（`c07d9d18-1428-57a1-8abe-04831ec6eead`，改了会被 Windows 识别为两个应用）。安装目录通过 `wix/install-dir.wxs` 保持在 `Program Files\TaskReminderApp`。

---

## 测试与提交指南

- **前端单测**：Vitest（`pnpm test`），纯函数逻辑优先抽到 `src/*.ts` 配同名 `*.spec.ts`；前端改动至少执行 `pnpm build` 与 `pnpm test`。
- **端到端测试**：Playwright（`pnpm e2e`），使用 `e2e/tauri-mock.js` 模拟 Tauri 运行时（新增前端依赖的后端命令时同步补进 mock）；只断言 DOM 与 `invoke` 参数，切换异步 Tab 后先用 `openTab` 等待 `.section-title` 变更。
- **Rust 测试与检查**：提交前执行 `cargo fmt`、`cargo clippy --all-targets -- -D warnings` 与 `cargo test`（客户端在 `src-tauri/`，服务端在根目录 `--workspace`）；在 Linux 或 macOS 上构建会改动 `src-tauri/gen/schemas/`，这些无关改动不要提交。
- **提交规范**：提交信息使用简短中文祈使句（如 `feat: 新增更新包管理弹窗`、`fix: 修复提醒弹窗缩放定位`）；PR 附简要摘要、测试步骤与 UI 变更截图。
