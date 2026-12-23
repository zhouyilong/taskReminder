# 任务提醒（Task Reminder）

一款轻量、高颜值的跨平台桌面待办提醒与便签应用，采用 **Tauri 2 + Vue 3 + TypeScript** 构建桌面端，并提供基于 **Rust (Axum) + MySQL 8.0 + Docker** 的自托管云端服务，支持纯本地离线使用与多设备实时云同步无缝切换。

![“今天”页：统计、需要关注与当日时间线](docs/images/today.webp)

Windows 安装包见 [Releases](https://github.com/zhouyilong/taskReminder/releases)；各版本更新内容见 [发布说明](docs/release-notes/)。

---

## 界面预览

| 桌面便签、便签集合与提醒弹窗 | 三种配色风格与深浅模式 |
| :---: | :---: |
| ![桌面便签、便签集合与提醒弹窗](docs/images/stickies.webp) | ![晴空、松石与石墨三种配色风格](docs/images/themes.webp) |
| **日历**：待办与循环提醒，拖动改期 | **四象限**：按优先级与加急划分 |
| ![日历月视图](docs/images/calendar.webp) | ![四象限](docs/images/quadrant.webp) |
| **在线聊天**：群聊、图片文件与置顶 | **工作台**：小工具与生活应用 |
| ![在线聊天](docs/images/chat.webp) | ![工作台首页](docs/images/workbench.webp) |

<details>
<summary><b>更多截图</b>：循环提醒、专注、统计、物品管理、阅读成长、微盘</summary>

| 循环提醒 | 专注计时 |
| :---: | :---: |
| ![循环提醒列表](docs/images/recurring.webp) | ![专注计时](docs/images/focus.webp) |
| **统计** | **物品管理** |
| ![统计](docs/images/stats.webp) | ![物品管理](docs/images/inventory.webp) |
| **阅读成长** | **微盘** |
| ![阅读成长](docs/images/reading.webp) | ![微盘](docs/images/drive.webp) |

</details>

> 截图中的人名、待办与文件均为虚构的示例数据；便签与配色两张为多个窗口的拼图。

---

## 核心功能

### 待办管理与多维视图
- **今天**：集中展示当日提醒时间线与今日专注；云端模式下还会列出“需要关注”——临期或该归还的物品、库存不足、待采购、落后的阅读计划与收到的邀请，点击直达。
- **日历视图**：月视图与周视图查看待办与循环提醒，可显示农历与传统节日，直接拖动即可改期（自动保持截止时间与提醒提前量）。
- **四象限**：按优先级与加急把待办分成四格，拖动即可调整。
- **智能录入与筛选**：自然语言快速解析（如 `明天下午3点 交周报 #工作 @季度总结 !高`、`农历八月十五 妈妈生日 提前3天`），全局搜索面板（`Ctrl+K`），标签 / 项目批量管理，待办 / 已办 / 记录多选批量操作与回收站恢复。
- **专注计时**：番茄钟与正计时，可绑定待办，到点提示休息，并按天、按待办统计专注时长。
- **统计与回顾**：完成率、近 12 周趋势、标签与项目分布；每日首次打开或下班时间弹出今日 / 昨日回顾，每周首次打开弹出上周回顾。

### 强触达提醒与循环规则
- **灵活的循环模式**：区间间隔、每天、法定工作日（内置中国节假日与调休安排，支持在线更新）、每周多天、每隔几周、每月固定日 / 最后一天 / 最后一个工作日、每隔几个月、每年（公历 / 农历）以及 Cron 表达式；支持“仅法定工作日生效”、间隔提醒的休息时段、结束日期或次数、提前几天提醒（可避开非工作日）、跳过本次、暂停 / 恢复与单次临时提醒。
- **待办多次提醒**：一个截止时间最多设置 5 个提醒点，如提前 1 天、提前 1 小时、准时。
- **到点生成便签待办**：循环提醒触发时可自动新建一条当天截止的待办。
- **多层级提醒触达**：
  - 排队式提醒弹窗，支持“完成”“知道了”与多档“稍后提醒”，弹窗大小可调（80%–200%），可选提示音与系统原生通知。
  - **全屏注意效果（Windows）**：支持多屏展示、自定义光晕强度与颜色，以及未处理时定时再次提醒。
  - **托盘图标闪动（Windows）**：有未处理的提醒或聊天新消息时闪动，处理或查看后停止。
  - **勿扰时段**：期间静默记录不打扰，结束后统一弹出积压提醒。

### 桌面便签与便签集合
- **独立桌面便签**：每张便签为独立浮动窗口，内置基于 Milkdown Crepe 的 Markdown 所见即所得编辑器，支持勾选清单进度、文字换色、删除线自动移底、一键复制纯文本、多色纸面主题、优先级与加急标记、置顶锚定（仍可拖动）、自动避让摆放与 Windows 贴边吸附。
- **记事便签**：只想记点东西时可设为“记事”，不进入待办、今天与四象限。
- **便签集合**：常驻桌面的未完成待办聚合清单，支持优先级与加急标记、鼠标拖拽排序、双击打开对应便签与底部快速添加。

### 本地 / 云端双模式与自托管服务
- **双模式自由切换**：
  - **本地模式**：数据完全保存在本机 SQLite，无需账号即可离线使用。
  - **云端模式**：连接自建云端服务，支持账号隔离、本地账号镜像库（离线可读可写）、增量推拉、SSE 多端实时同步与断线自动重连；可用账号密码或已登录的手机 App 扫码登录。
  - 两种模式可随时安全切换并按 LWW + 墓碑规则双向合并（切换前自动备份本地数据库）。
- **账号与权限**：内置 `admin` / `user` 系统角色，可按权限点组合自定义角色；管理员可在桌面端管理账号与应用更新包。
- **Web 管理后台**：独立部署的 [`admin-web/`](admin-web/README.md)，提供账号与角色、登录设备、业务数据维护、更新包、聊天文件、工作台应用与审计日志管理。

### 在线聊天（云端模式）
- 同一云端服务上的账号之间支持私聊、群聊与公共大厅，提供在线状态、正在输入、引用回复、撤回、转发、已读同步、历史搜索、消息与会话置顶、收藏和头像，任意消息可转为待办。
- 支持表情、图片与文件（SHA-256 秒传与去重），保存文件时显示进度并可取消；“文件传输助手”用于在自己的设备之间传文字与文件；Windows 上可截图标注、滚动截长图，并支持一对一语音通话（需在服务端部署中继）。
- **微盘**：每个账号有自己的微盘，每个会话有成员共享的微盘；聊天里的图片与文件可一键存入，也可从微盘选择文件发送，并能在工作台单独打开。文件或文件夹可生成分享链接，设置有效期与提取码，对方无需账号，用浏览器即可查看和下载。
- 新消息合并为右下角卡片提醒，默认不显示消息内容；聊天可在独立窗口打开并锚定在最前。消息与文件保存在云端服务上，本机只缓存查看过的图片与文件，聊天内容不进入本地备份与导出。

### 工作台
- **小工具**：工作日计算、时间戳转换、JSON 格式化、二维码生成、随机抽签、密码生成；每个应用都可选择在工作台内以标签打开，或用独立窗口打开。
- **物品管理（云端模式）**：按“房间 → 家具 → 格层”记录物品位置与照片，支持家庭共享、到期与借出提醒、搜索和 CSV 导出。
- **采购清单（物品管理内）**：家人共用一份清单，库存不足自动加入，买到后一键入库并统计花费，也可生成带复选框的便签带去超市。
- **阅读成长（云端模式）**：为自己、孩子或家人制定读书计划，记录阅读与书架，查看连续天数与年度统计。

### AI 与本地接口（MCP）
- 在“设置 → AI 与本地接口”开启后，Claude Code、Cursor 等支持 MCP 的工具可以查询和管理待办、循环提醒，并可按授权范围访问物品管理（含采购）与阅读成长；同时提供 REST 接口（默认 `http://127.0.0.1:18630/api/v1`）。
- 默认关闭，只监听本机并要求访问令牌；“允许修改”“允许删除”与物品、阅读的访问范围可分别控制。

### 数据备份与系统集成
- **导入导出与自动备份**：JSON 全量备份导出与合并导入、Markdown 待办导出、ICS 日历导出；每日自动本地备份（保留份数可配置为 7 / 14 / 30 份）。
- **全局快捷键**：快速添加待办、显隐全部便签、显示 / 隐藏主窗口（默认 `Ctrl+Alt+T`）、呼出聊天（默认 `Ctrl+Alt+C`）、截图（默认 `Ctrl+Alt+X`，仅 Windows），均可修改或清除。
- **桌面体验**：晴空 / 松石 / 石墨三种配色风格，可与深色 / 浅色模式任意组合；界面缩放、主窗口与便签透明度分别调节、系统托盘（显示下一条提醒并支持快捷完成 / 推迟）、应用内更新与更新日志、开机自启与单实例运行。

---

## 项目结构

```text
taskReminder/
├── src/                  # Vue 3 + TypeScript 前端（9 个窗口入口、视图、组件、工作台应用与纯函数单测）
├── src-tauri/            # Tauri 2 桌面端 Rust 后端（SQLite、调度器、窗口、云同步引擎、截图、本地接口）
├── crates/core/          # 桌面端与云端共享的 Rust 核心模型、枚举、LWW 合并与协议 DTO
├── server/               # Axum + SQLx (MySQL 8.0) 自托管云端服务与 Dockerfile
├── admin-web/            # 独立部署的云端 Web 管理后台（Vue 3 + Vite）
├── deploy/               # 生产环境 Docker Compose 编排模板、MySQL 轻量配置与语音中继
├── e2e/                  # Playwright 端到端测试（基于 e2e/tauri-mock.js）
├── scripts/              # 构建、校验与辅助脚本
└── docs/                 # 路线图、版本需求策划、发布说明、部署 / 对接指南与 README 截图
```

---

## 本地开发指南

### 1. 环境准备
- **Node.js 22+** 与 **pnpm 10+**（可用 `corepack enable` 启用）
- **Rust stable** 工具链（通过 [rustup](https://rustup.rs/) 安装）
- **平台构建依赖**：
  - **Windows**：Visual Studio C++ Build Tools + WebView2（构建 MSI 还需 WiX Toolset）
  - **macOS**：Xcode Command Line Tools
  - **Ubuntu 24.04（Linux）**：
    ```bash
    sudo apt-get update
    sudo apt-get install -y build-essential pkg-config libssl-dev \
      libgtk-3-dev libsoup-3.0-dev libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev \
      libayatana-appindicator3-dev librsvg2-dev
    ```
    如遇 Linux 文件监听上限（`ENOSPC`）或 GPU 渲染节点权限提示：
    ```bash
    sudo sysctl -w fs.inotify.max_user_watches=524288
    sudo usermod -aG render "$USER"
    ```

### 2. 启动桌面端开发
```bash
# 安装前端依赖
pnpm install

# 仅启动前端开发服务器（浏览器预览）
pnpm dev

# 启动完整 Tauri 桌面应用（debug 模式）
pnpm tauri dev

# 启动 Web 管理后台（http://127.0.0.1:5180，/api 默认代理到 http://127.0.0.1:8080）
pnpm admin:dev
```

> **开发与生产实例共存**：`pnpm tauri dev` 会自动使用独立数据目录 `data-dev/` 与锁文件，并在窗口标题栏和托盘显示 `[开发]` 标识，可与已安装的正式版同时运行互不干扰。若 `pnpm tauri dev` 显示旧版前端资源，先执行一次 `pnpm build` 即可。

### 3. 测试与代码检查
```bash
# 前端类型检查、构建、单元测试与端到端测试
pnpm typecheck
pnpm build
pnpm test
pnpm e2e            # 首次运行前先执行 pnpm exec playwright install chromium

# Web 管理后台类型检查、构建与单元测试
pnpm admin:build
pnpm admin:test

# 客户端 Rust 检查与测试（子 shell 中执行，完成后仍在仓库根目录）
(cd src-tauri && cargo fmt --check && cargo clippy --all-targets -- -D warnings && cargo test)

# 共享核心与云端服务检查与测试（仓库根目录）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked   # 完整 MySQL 集成测试需设置 TEST_DATABASE_URL
```

### 4. 更新 README 截图
界面有明显变化时，用示例数据重新生成 `docs/images/`（首次运行前先安装 Playwright 的 Chromium）：
```bash
node scripts/readme-screenshots.mjs                  # 全部
node scripts/readme-screenshots.mjs calendar chat    # 只生成指定的几张
```

---

## 打包与云端服务部署

### 桌面端打包
Tauri 需在目标操作系统上构建对应安装包，产物位于 `src-tauri/target/release/bundle/`：

```bash
# Windows 构建 MSI 安装包（默认安装目录固定为 Program Files\TaskReminderApp）
pnpm tauri build --bundles msi

# 配置默认只生成 MSI，其他平台需显式指定包类型
pnpm tauri build --bundles app,dmg        # macOS
pnpm tauri build --bundles deb,appimage   # Linux
```

### 自托管云端服务部署（Docker Compose）
云端服务采用多阶段 Docker 构建，单容器空闲内存约 15–30 MB，适合轻量云主机长期运行：

```bash
# 1. 复制并编辑环境变量配置（修改数据库密码、JWT_SECRET 等）
cp deploy/.env.example deploy/.env

# 2. 拉取预构建镜像并启动 MySQL 8.0 与云端服务（服务启动时自动执行数据库迁移与初始管理员创建）
docker compose -f deploy/docker-compose.yml pull
docker compose -f deploy/docker-compose.yml up -d

# 3. 验证服务健康状态
curl -fsS http://127.0.0.1:8080/api/v1/health
```

- **首次管理员初始化**：若未设置 `INIT_ADMIN_PASSWORD`，首次启动会自动生成 16 位随机强密码并在容器日志中打印一次；也可通过内置 CLI 应急运维：
  ```bash
  docker exec task-reminder-server task-reminder-server admin list
  docker exec task-reminder-server task-reminder-server admin reset-password --username admin
  ```
- **功能开关与上限**：聊天、微盘与分享、物品管理、阅读成长默认开启，开关、文件大小与容量上限、保留天数等见 [`deploy/.env.example`](deploy/.env.example)。
- **数据持久化**：除 MySQL 数据卷 `mysql_data` 外，更新包、聊天与微盘文件、物品照片与阅读封面分别存放在 `updates_data`、`chat_files`、`inventory_files`、`reading_files` 卷中，备份时请一并考虑。
- **反向代理**：经 Nginx 等代理访问时，需转发 `/api/`（使用微盘分享时还要转发 `/s/`），`client_max_body_size` 需大于聊天文件与更新包的上限，并为事件流 `/api/v1/sync/events` 关闭缓冲。
- **语音通话（可选）**：默认关闭。按 `deploy/.env.example` 中的步骤配置 `COMPOSE_PROFILES=calls` 与 `TURN_*`、放行端口后，启动 `coturn` 中继即可开启。
- **升级**：升级前先备份数据库，并先升级服务端、再升级客户端；服务启动时自动执行数据库迁移。
- **桌面软件更新**：Windows 端默认在后台检查并下载，标题栏版本号处显示进度与新版本标记，点击并确认后才安装和重启。下载与发布支持 HTTP 和 HTTPS，公网 HTTP 地址会提示明文传输风险。
- **云端更新包托管**：服务端默认挂载持久卷 `updates_data` 到 `/var/lib/task-reminder/updates`，支持通过管理员 JWT 或可选 `RELEASE_UPLOAD_TOKEN`（`X-Release-Token` 头）经 `POST /api/v1/admin/releases` 上传与管理 MSI 安装包。详细接口与发布步骤见 [docs/guide/release.md](docs/guide/release.md)。

### Web 管理后台部署
`admin-web/` 是独立静态站点，不包含在客户端与服务端镜像中，建议部署在不对外公开的机器上。构建与 Nginx 配置以 [docs/guide/admin-web-deploy.md](docs/guide/admin-web-deploy.md) 为准。

---

## 相关文档
- [AGENTS.md](AGENTS.md)：仓库开发约束、踩坑记录与测试规范
- [docs/guide/release.md](docs/guide/release.md)：版本号同步、更新包上传接口与线上部署步骤
- [docs/ROADMAP.md](docs/ROADMAP.md)：功能路线图与版本演进记录
- [docs/release-notes/](docs/release-notes/)：各版本发布说明
- [docs/guide/](docs/guide/)：管理后台部署指南，以及扫码登录、物品管理、阅读成长的手机端对接说明
- [docs/task/](docs/task/)：重点版本需求策划与技术方案
