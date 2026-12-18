# Web 管理后台（admin-web）发布与更新指南

本文档用于指导将独立的 Web 管理后台（`admin-web/`）打包、首次部署到独立服务器的 Nginx 子路径，以及后续版本迭代时的更新与回滚操作。

> **架构说明**
> - `admin-web/` 为纯静态站点（Vue 3 + Vite + Hash 路由），与桌面端和云端 Docker 镜像完全解耦。
> - 建议部署在**不对外公开**（或受内网 / VPN / IP 白名单保护）的机器上，由 Nginx 反向代理请求至云端服务（默认地址 `http://104.168.101.151:8080`）。
> - 使用相对路径构建（`base: "./"` + `VITE_API_BASE_URL=./api/v1`）后，同一份构建产物可部署在**任意子路径**下（如 `/task-admin/`），不会占用根路径 `/` 或根路径 `/api/`。

---

## 一、首次发布

### 1. 本地构建打包

在仓库根目录执行：

```bash
# 1. 拉取最新代码并安装/同步依赖
git pull --ff-only
pnpm install --frozen-lockfile

# 2. （可选）运行后台单元测试确认无回归
pnpm admin:test

# 3. 使用相对接口前缀构建，适配任意子路径部署
VITE_API_BASE_URL=./api/v1 pnpm admin:build
```

构建完成后，静态产物位于 `admin-web/dist/`（入口为 `index.html`，资源在 `assets/`）。

> **说明**：即使将来改用独立域名根路径部署，`VITE_API_BASE_URL=./api/v1` 同样可用（只需把下面 Nginx 中的 `/task-admin` 换成 `/`），推荐统一用此命令构建。

### 2. 上传产物到目标服务器

在目标服务器准备静态文件目录（例如 `/srv/task-reminder-admin`）：

```bash
# 在目标服务器创建目录
ssh user@目标服务器 "mkdir -p /srv/task-reminder-admin"

# 上传构建产物（推荐使用 rsync；若无 rsync 可用 scp -r admin-web/dist/* ...）
rsync -avz --delete admin-web/dist/ user@目标服务器:/srv/task-reminder-admin/
```

### 3. 配置 Nginx（非根路径部署）

在目标服务器已有的 `server { ... }` 块中加入以下 `location` 配置。示例将后台挂载在 `/task-admin/`，如需更换路径，将下文所有 `/task-admin` 统一替换为目标路径即可，**无需重新打包前端**。

```nginx
# 1. 访问不带末尾斜杠时自动补齐（关键：确保 ./assets 与 ./api/v1 相对路径解析正确）
location = /task-admin {
    return 301 /task-admin/;
}

# 2. 反向代理云端服务接口（不占用根路径 /api/，同源访问免跨域与 HTTPS 混合内容拦截）
location ^~ /task-admin/api/ {
    proxy_pass http://104.168.101.151:8080/api/;
    proxy_set_header Host 104.168.101.151:8080;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;

    # 允许上传 MSI 更新包（需不小于云端 UPDATES_MAX_UPLOAD_MB，默认 100m）
    client_max_body_size 110m;
    proxy_request_buffering off;
    proxy_read_timeout 300s;
}

# 3. 带内容哈希的静态资源长期缓存
location ^~ /task-admin/assets/ {
    alias /srv/task-reminder-admin/assets/;
    expires 1y;
    add_header Cache-Control "public, immutable" always;
    add_header X-Content-Type-Options nosniff always;
}

# 4. 在线聊天的实时事件流（v3.2.5 起需要）：关闭缓冲、长连接不超时（服务端每 20 秒发心跳）
#    用精确匹配，优先于上面的 /task-admin/api/；缺少这一段时聊天页一直“正在连接…”或消息要刷新才出现
location = /task-admin/api/v1/sync/events {
    proxy_pass http://104.168.101.151:8080/api/v1/sync/events;
    proxy_set_header Host 104.168.101.151:8080;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
    proxy_http_version 1.1;
    proxy_set_header Connection "";
    proxy_buffering off;
    proxy_cache off;
    proxy_read_timeout 1h;
}

# 6. 微盘分享页（v3.2.23 起需要）：客户端经本代理连接时，分享链接是 /task-admin/s/<分享码>
#    页面用相对地址请求 ../api/v1/shares/…，会走上面的第 2 段；缺少这一段时打开分享链接是 Nginx 的 404
location ^~ /task-admin/s/ {
    proxy_pass http://104.168.101.151:8080/s/;
    proxy_set_header Host 104.168.101.151:8080;
    proxy_set_header X-Real-IP $remote_addr;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_set_header X-Forwarded-Proto $scheme;
}

# 5. 后台静态页面入口（使用 ^~ 避免被站点其他正则 location 劫持）
location ^~ /task-admin/ {
    alias /srv/task-reminder-admin/;
    index index.html;

    # 入口 HTML 禁止强缓存，保证发版后浏览器立即加载新资源
    add_header Cache-Control "no-cache" always;
    add_header Content-Security-Policy "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'" always;
    add_header X-Content-Type-Options nosniff always;
    add_header Referrer-Policy same-origin always;
    add_header X-Robots-Tag "noindex, nofollow" always;
}
```

#### 配置要点与避坑

- **末尾斜杠不可省略**：
  - `location ^~ /task-admin/` 与 `alias /srv/task-reminder-admin/;` 末尾都必须带 `/`。
  - `proxy_pass http://104.168.101.151:8080/api/;` 末尾必须带 `/api/`，这样 `/task-admin/api/v1/...` 会准确改写为云端的 `/api/v1/...`。
- **事件流（v3.2.5）**：“在线聊天”页用 `fetch` 长连接读取 `/task-admin/api/v1/sync/events`，经过普通的 `/task-admin/api/` 时会被 Nginx 缓冲，实时消息到不了浏览器，必须用第 4 段单独关闭缓冲。从 v3.2.5 之前的配置升级时，只需在已有 `server` 块中补上第 4 段。
- **微盘分享页（v3.2.23）**：分享链接按客户端连接的服务器地址拼成，客户端填的是本代理地址时链接就是 `/task-admin/s/<分享码>`，必须有第 6 段（`proxy_pass` 末尾带 `/s/`）。分享页给没有账号的人打开，不要给这一段和 `/task-admin/api/v1/shares/` 加 IP 白名单。经代理访问时云端看到的来源 IP 都是代理的，提取码试错限制按代理 IP 合并计算。
- **访问控制建议**：若该 Nginx 可从公网访问，建议在 `/task-admin/` 和 `/task-admin/api/` 中增加 IP 白名单（`allow <你的IP/网段>; deny all;`）或通过内网 / VPN 隔离。**不建议**对 `/task-admin/api/` 启用 HTTP `auth_basic`，否则会与后台接口自身的 `Authorization: Bearer` 认证头冲突。
- **关于来源 IP 审计**：云端服务默认 `TRUST_PROXY_HEADERS=false`。只要云端 `8080` 端口本身仍直接暴露公网，就**不要**开启该项（避免被伪造 `X-Forwarded-For` 绕过限流）；仅当云端服务限制为只能经可信反向代理访问时再考虑开启。

### 4. 重载 Nginx 并验收

```bash
# 校验配置语法并平滑重载
nginx -t && nginx -s reload
```

验收检查项：
1. 探活反代接口：访问 `https://你的域名/task-admin/api/v1/health`，应返回类似：
   ```json
   {"status":"ok","version":"3.1.0","schemaVersion":"3.0.0"}
   ```
2. 访问页面：打开 `https://你的域名/task-admin/`（或 `/task-admin`，应自动 301 跳转带 `/`），使用拥有 `console.access` 权限的管理员账号登录。
3. 验证核心功能：概览页数据加载正常、账号/角色列表可查、刷新页面不会 404。
4. 打开“在线聊天”（v3.2.5），右上角应显示“实时连接正常”，调试面板能看到 `connected` 事件。

---

## 二、后续更新步骤

当 `admin-web/` 有新功能或修复需要上线时，按以下步骤更新。

> **升级顺序提示**：若本次迭代同时改动了云端接口与管理后台，请**先升级云端服务，再更新管理后台前端**，避免前端调用尚未上线的新接口。

### 1. 本地拉取代码并重新构建

```bash
git pull --ff-only
pnpm install --frozen-lockfile
pnpm admin:test
VITE_API_BASE_URL=./api/v1 pnpm admin:build
```

### 2. 发布到目标服务器（二选一）

#### 方式 A：使用 `rsync` 同步（推荐）

`--delete` 会自动清理旧版本遗留的哈希文件（`assets/*.js` / `*.css`）：

```bash
rsync -avz --delete admin-web/dist/ user@目标服务器:/srv/task-reminder-admin/
```

#### 方式 B：使用 `scp` 原子切换并保留上一版备份（无 `rsync` 时或需要随时回滚）

```bash
# 1. 本地打包
tar -czf /tmp/admin-web-dist.tar.gz -C admin-web/dist .

# 2. 上传压缩包
scp /tmp/admin-web-dist.tar.gz user@目标服务器:/tmp/admin-web-dist.tar.gz

# 3. 在目标服务器解压到临时目录并原子切换（旧版保留到 .bak）
ssh user@目标服务器 '
  set -e
  rm -rf /srv/task-reminder-admin.new
  mkdir -p /srv/task-reminder-admin.new
  tar -xzf /tmp/admin-web-dist.tar.gz -C /srv/task-reminder-admin.new
  rm -rf /srv/task-reminder-admin.bak
  if [ -d /srv/task-reminder-admin ]; then
    mv /srv/task-reminder-admin /srv/task-reminder-admin.bak
  fi
  mv /srv/task-reminder-admin.new /srv/task-reminder-admin
  rm -f /tmp/admin-web-dist.tar.gz
'

# 4. 清理本地临时包
rm -f /tmp/admin-web-dist.tar.gz
```

> 仅更新静态文件时，**无需重启或 reload Nginx**。

### 3. 更新后验收

1. 刷新浏览器页面（如入口已配置 `Cache-Control: no-cache`，普通刷新即可拉取最新 `index.html` 与新版哈希资源；必要时可执行硬刷新 `Ctrl/Cmd + Shift + R`）。
2. 检查浏览器开发者工具 Network 面板，确认无 404/500 错误，新功能生效。

---

## 三、快速回滚

- **如果使用了方式 B（保留了 `.bak` 目录）**：
  ```bash
  ssh user@目标服务器 '
    set -e
    mv /srv/task-reminder-admin /srv/task-reminder-admin.failed
    mv /srv/task-reminder-admin.bak /srv/task-reminder-admin
  '
  ```
- **如果是通过 Git 版本回退**：
  ```bash
  git checkout v<旧版本号>
  pnpm install --frozen-lockfile
  VITE_API_BASE_URL=./api/v1 pnpm admin:build
  rsync -avz --delete admin-web/dist/ user@目标服务器:/srv/task-reminder-admin/
  # 回滚完成后切回主分支
  git checkout main
  ```

---

## 四、常见问题排查

| 现象 | 常见原因与处理 |
| --- | --- |
| 访问 `/task-admin`（无末尾 `/`）后白屏或资源 404 | 缺少 `location = /task-admin { return 301 /task-admin/; }`，导致 `./assets/` 被解析到根路径 `/assets/`。 |
| 接口请求发往 `/api/v1/...` 而非 `/task-admin/api/v1/...` | 构建时漏传了 `VITE_API_BASE_URL=./api/v1`，重新按本文档命令构建并上传。 |
| 接口返回 `404` | 检查 Nginx `proxy_pass` 末尾是否漏写了 `/api/`（正确为 `http://104.168.101.151:8080/api/;`）。 |
| 接口返回 `502 Bad Gateway` | 检查部署前端的服务器是否能直连云端服务：`curl -fsS http://104.168.101.151:8080/api/v1/health`。 |
| 上传 MSI 更新包失败（`413` 或超时） | 确认 `/task-admin/api/` 中配置了 `client_max_body_size 110m;`、`proxy_request_buffering off;` 与 `proxy_read_timeout 300s;`。 |
| 在线聊天一直“正在连接…”，或消息要刷新才出现 | 缺少第 4 段事件流配置（或未关闭 `proxy_buffering`），按上文补上后 `nginx -s reload`。 |
| 发版后浏览器仍显示旧页面 | 确认 `/task-admin/` 响应头带有 `Cache-Control: no-cache`，且没有被外层代理/CDN 强缓存 `index.html`。 |
