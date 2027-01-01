# 版本管理与发版

本文从仓库根目录 `AGENTS.md` 拆出，升级版本号、发版、上传更新包与线上服务端更新时按这里执行。

## 版本升级同步策略（避免漏改或错改）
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

## 打包并上传到自建云端

1. 按上节同步版本号并运行版本校验。
2. 编写 `docs/release-notes/v<版本>.md`。
3. 在 Windows 执行 `pnpm tauri build --bundles msi`。
4. 设置 `TASKREMINDER_SERVER_URL` 和 `TASKREMINDER_RELEASE_TOKEN`，再执行 `pnpm release:upload`。也可以用 `TASKREMINDER_ADMIN_USERNAME` 和 `TASKREMINDER_ADMIN_PASSWORD` 登录。脚本默认按版本查找 MSI 与发布说明，可用 `--version`、`--file`、`--notes` 覆盖。用 `--draft` 上传未发布版本，明确传入 `--overwrite` 才覆盖同版本。

## 云端更新包上传与管理接口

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

## 云端服务部署与更新（GHCR 镜像）

- **镜像来源**：推送 `v<版本>` tag 或手动触发 `.github/workflows/server-docker.yml` 后，GitHub Actions 自动构建并推送服务端镜像 `ghcr.io/zhouyilong/task-reminder-server:<版本>` 与 `:latest`（默认仅构建 `linux/amd64` 以匹配当前云主机并跳过 QEMU 仿真；如需多架构可在手动触发时传入 `platforms=linux/amd64,linux/arm64`）。云端直接拉取预构建镜像，不在云主机上从源码编译 Rust。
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

## 相关工作流与脚本

- `.github/workflows/windows-msi.yml`：推送 `v*` tag 或手动触发，在 `windows-latest` 上构建 Windows x86_64 MSI 并上传为 Actions Artifact，配置仓库 Secrets（`TASKREMINDER_SERVER_URL`、`TASKREMINDER_RELEASE_TOKEN`）后可自动调用 `scripts/upload-release.mjs` 上传至自建更新服务。
- `.github/workflows/windows-release-cache.yml`：在 main 上预编译桌面端 release 依赖并保存缓存，`windows-msi.yml` 只读取（tag 之间读不到彼此的缓存）。
- `.github/workflows/macos-release.yml`：推送 `v*` tag 或手动触发，在 Apple 芯片 Runner 上构建、签名并打出 DMG 与更新包；推 tag 时更新包直接上架（v3.2.31 起，之前为草稿）；要先传草稿时改用手动触发并勾选“草稿”。与 Windows 工作流互不影响。
- `.github/workflows/macos-release-cache.yml`：同上，为 Mac 打包预编译依赖。两个 Mac 工作流的 `CARGO_PROFILE_RELEASE_LTO` 必须一致。升级 Rust 依赖后，等 main 上这两个缓存工作流跑完再推 tag，打包才用得上缓存。
- `.github/workflows/server-docker.yml`：推送 `v*` tag 或手动触发构建并推送服务端 Docker 镜像（`ghcr.io/zhouyilong/task-reminder-server:<版本>` 与 `:latest`，默认仅构建 `linux/amd64`；手动触发时可通过 `platforms` 输入指定多架构）。
- `scripts/`：`tauri.mjs`（Tauri CLI / VS Dev Shell 包装）、`check-holidays.mjs`（+ `holidays-check.mjs` / `*.spec.mjs`）、`check-release-version.mjs`、`upload-release.mjs`（云端 MSI 发布）、`lunar-icu-fixture.mjs`（生成农历比对数据）。
