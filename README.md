# 任务提醒（Task Reminder）

一款轻量、高颜值的跨平台桌面待办提醒与便签应用，采用 **Tauri 2 + Vue 3 + TypeScript** 构建桌面端，并提供基于 **Rust (Axum) + MySQL 8.0 + Docker** 的自托管云端服务，支持纯本地离线使用与多设备实时云同步无缝切换。

---

## 核心功能

### 待办管理与多维视图
- **今天 / 日历视图**：集中展示当日提醒时间线；支持月视图与周视图查看待办与循环提醒，在日历中直接拖动即可改期（自动保持截止时间与提醒提前量）。
- **智能录入与筛选**：支持自然语言快速解析（如 `明天下午3点 交周报 #工作 @季度总结 !高`），内置全局搜索面板（`Ctrl+K`）、标签/项目批量管理（重命名、合并、移除）、待办/已办/记录多选批量操作与回收站恢复。
- **统计面板**：汇总完成率、近 12 周提醒与完成趋势、按标签与项目统计分布，提供图表与数据表双视图。

### 强触达提醒与循环规则
- **灵活的循环模式**：支持区间间隔、每天、法定工作日（内置中国节假日与调休安排，支持在线自动追加新年份）、每周多天、每月固定日 / 最后一天 / 最后一个工作日以及 Cron 表达式；支持设置结束日期或次数、跳过本次、暂停/恢复与单次临时提醒。
- **多层级提醒触达**：
  - 排队式提醒弹窗，支持“完成”“知道了”与多档“稍后提醒”，可选提示音与系统原生通知。
  - **全屏注意效果（Windows）**：支持多屏展示、自定义光晕强度与颜色，以及未处理定时再次提醒。
  - **勿扰时段**：勿扰期间静默记录不打扰，结束后统一弹出积压提醒。

### 桌面便签与待办清单便签
- **独立桌面便签**：每张便签为独立浮动窗口，内置基于 Milkdown Crepe 的 Markdown 所见即所得编辑器，支持勾选清单进度、文字换色、删除线自动移底、一键复制纯文本、多色纸面主题、置顶锚定（仍可拖动）、自动避让摆放与 Windows 贴边吸附。
- **待办清单便签**：常驻桌面的未完成待办聚合清单，支持加急标记、鼠标拖拽排序、双击打开对应便签与底部快速添加。

### 本地 / 云端双模式与自托管服务
- **双模式自由切换**：
  - **本地模式**：数据完全保存在本机 SQLite，无需账号即可离线使用。
  - **云端模式**：连接自建云端服务，支持账号隔离、本地账号镜像库（离线可读可写）、增量推拉与 SSE 多端实时同步。
  - 两种模式可随时安全切换并按 LWW + 墓碑规则双向合并（切换前自动备份本地数据库）。
- **自托管与管理**：内置 `admin` / `user` 两级角色，管理员可在桌面端直接管理账号，并支持在云端服务托管与分发应用更新包。

### 在线聊天（云端模式）
- 同一云端服务上的账号之间支持私聊、群聊与公共大厅，提供在线状态、引用回复、撤回、已读同步与新消息通知，任意消息可转为待办。聊天记录只保存在云端服务上。

### 数据备份与系统集成
- **导入导出与自动备份**：支持 JSON 全量备份导出与合并导入、Markdown 待办导出、ICS 日历导出；每日自动本地备份（保留份数可配置为 7 / 14 / 30 份）。
- **桌面体验**：深色 / 浅色双主题、界面缩放与透明度调节、全局快捷键（快速添加待办、一键显隐全部便签）、系统托盘（显示下一条提醒并支持快捷完成/推迟）、开机自启与单实例运行。

---

## 项目结构

```text
taskReminder/
├── src/                  # Vue 3 + TypeScript 前端（6 个窗口入口、视图、组件与纯函数单测）
├── src-tauri/            # Tauri 2 桌面端 Rust 后端（SQLite、调度器、便签窗口、云同步引擎）
├── crates/core/          # 桌面端与云端共享的 Rust 核心模型、枚举、LWW 合并与协议 DTO
├── server/               # Axum + SQLx (MySQL 8.0) 自托管云端服务与 Dockerfile
├── deploy/               # 生产环境 Docker Compose 编排模板与 MySQL 轻量配置
├── e2e/                  # Playwright 端到端测试（基于 e2e/tauri-mock.js）
├── scripts/              # 构建、校验与辅助脚本
└── docs/                 # 路线图、版本需求策划与发布说明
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
```

> **开发与生产实例共存**：`pnpm tauri dev` 会自动使用独立数据目录 `data-dev/` 与锁文件，并在窗口标题栏和托盘显示 `[开发]` 标识，可与已安装的正式版同时运行互不干扰。若 `pnpm tauri dev` 显示旧版前端资源，先执行一次 `pnpm build` 即可。

### 3. 测试与代码检查
```bash
# 前端类型检查、构建、单元测试与端到端测试
pnpm typecheck
pnpm build
pnpm test
pnpm e2e

# 客户端 Rust 检查与测试
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test

# 共享核心与云端服务检查与测试（仓库根目录）
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked   # 完整 MySQL 集成测试需设置 TEST_DATABASE_URL
```

---

## 打包与云端服务部署

### 桌面端打包
Tauri 需在目标操作系统上构建对应安装包，产物位于 `src-tauri/target/release/bundle/`：

```bash
# Windows 构建 MSI 安装包（默认安装目录固定为 Program Files\TaskReminderApp）
pnpm tauri build --bundles msi

# macOS / Linux 构建当前平台安装包
pnpm tauri build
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
- **桌面软件更新**：默认后台检查并下载。主窗口显示就绪横幅，经确认后才安装和重启。下载与发布支持 HTTP 和 HTTPS，公网 HTTP 地址会提示明文传输风险。
- **云端更新包托管**：服务端默认挂载持久卷 `updates_data` 到 `/var/lib/task-reminder/updates`，支持通过管理员 JWT 或可选 `RELEASE_UPLOAD_TOKEN`（`X-Release-Token` 头）经 `POST /api/v1/admin/releases` 上传与管理 MSI 安装包。详细接口与发布步骤见 [AGENTS.md](AGENTS.md)。

---

## 相关文档
- [AGENTS.md](AGENTS.md)：仓库架构细节、开发约束、测试规范与云端发布接口指南
- [docs/ROADMAP.md](docs/ROADMAP.md)：功能路线图与版本演进记录
- [docs/release-notes/](docs/release-notes/)：各版本发布说明
- [docs/task/](docs/task/)：重点版本需求策划与技术方案
