# 任务提醒 · Web 管理后台（admin-web）

云端服务的 Web 管理后台：账号与角色管理、登录设备管理、业务数据维护、更新包管理与操作审计。

- 技术栈：Vue 3 + Vite + TypeScript + vue-router（hash 路由），无第三方 UI 组件库。
- 与桌面端**完全解耦**：桌面端不包含任何指向本后台的入口；云端服务镜像也不托管本后台。
- 独立静态站点，建议部署在**不对外公开**的私密机器上，通过云端服务公开的 `/api/v1` 接口工作。
- 安全不依赖前端隐藏：所有权限都在云端服务按权限点校验（见 `docs/task/v3.1.0-requirements.md`）。

## 部署

**以 [`docs/guide/admin-web-deploy.md`](../docs/guide/admin-web-deploy.md) 为准**（实际部署在 Nginx 子路径 `/task-admin/`，构建命令 `VITE_API_BASE_URL=./api/v1 pnpm admin:build`，含首次发布、更新、回滚与排查）。下文“Nginx 参考配置”只是根路径部署的示例。

## 本地开发

```bash
pnpm install
pnpm admin:dev          # http://127.0.0.1:5180，/api 代理到 http://127.0.0.1:8080
pnpm admin:test         # Vitest 单元测试
pnpm admin:build        # 类型检查 + 构建，产物在 admin-web/dist/
```

本地服务端地址不同可设置 `TASKREMINDER_DEV_SERVER=http://host:port pnpm admin:dev`。

## 构建配置

| 变量 | 默认值 | 说明 |
|---|---|---|
| `VITE_API_BASE_URL` | `/api/v1` | 云端服务接口前缀。默认同源，由 Nginx 把 `/api/` 反向代理到云端服务；也可写完整地址（如 `https://task.example.com/api/v1`，服务端已允许跨域且鉴权走 `Authorization` 头） |

构建产物使用相对路径（`base: "./"`）与 hash 路由，可放在任意子路径下，无需 SPA 回退配置。

## 登录与会话

- 使用拥有「登录后台」（`console.access`）权限的云端账号登录；没有该权限的账号登录后会被立即注销。
- 访问令牌只保存在内存，刷新令牌保存在 `sessionStorage`：关闭标签页即需重新登录。
- 每个浏览器生成一个 `web-console-` 前缀的设备 ID，在「登录设备」中显示为「Web 管理后台 · 浏览器 / 系统」，可被下线。

## Nginx 参考配置（根路径部署示例）

实际的子路径部署见 [`docs/guide/admin-web-deploy.md`](../docs/guide/admin-web-deploy.md)。以下仅为参考，访问控制（内网、IP 白名单、Basic Auth 等）请按私密机器的实际环境调整。

```nginx
server {
    listen 443 ssl;
    server_name admin.internal.example;

    ssl_certificate     /etc/nginx/certs/admin.crt;
    ssl_certificate_key /etc/nginx/certs/admin.key;

    # 仅允许内网访问（示例）
    allow 10.0.0.0/8;
    allow 192.168.0.0/16;
    deny  all;

    root  /srv/task-reminder-admin;   # 拷贝 admin-web/dist/ 的内容到这里
    index index.html;

    add_header Content-Security-Policy "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'" always;
    add_header X-Content-Type-Options nosniff always;
    add_header Referrer-Policy same-origin always;
    add_header X-Robots-Tag "noindex, nofollow" always;

    location = /index.html {
        add_header Cache-Control "no-cache";
        # 上面的安全头在含 add_header 的 location 中需要重复声明
        add_header Content-Security-Policy "default-src 'self'; img-src 'self' data:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'; form-action 'self'" always;
        add_header X-Content-Type-Options nosniff always;
        add_header Referrer-Policy same-origin always;
    }

    location /assets/ {
        expires 1y;
        add_header Cache-Control "public, immutable";
    }

    # 在线聊天页（v3.2.5）的实时事件流：关闭缓冲，长连接不超时（服务端每 20 秒发心跳）
    location = /api/v1/sync/events {
        proxy_pass https://task.example.com;
        proxy_set_header Host task.example.com;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        proxy_http_version 1.1;
        proxy_set_header Connection "";
        proxy_buffering off;
        proxy_cache off;
        proxy_read_timeout 1h;
    }

    # 反向代理云端服务接口（同源访问，无需跨域）
    location /api/ {
        proxy_pass https://task.example.com;     # 云端服务地址
        proxy_set_header Host task.example.com;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
        client_max_body_size 110m;               # 上传 MSI，需不小于服务端 UPDATES_MAX_UPLOAD_MB
        proxy_request_buffering off;
        proxy_read_timeout 300s;
    }
}
```

若云端服务前也有反向代理，并希望审计日志记录真实来源 IP，请在云端服务设置 `TRUST_PROXY_HEADERS=true`（仅当服务只能经可信代理访问时开启）。
