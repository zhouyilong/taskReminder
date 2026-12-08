-- v3.2.3 本机设置（不同步）
-- 云端登录失效的原因（刷新令牌被拒时写入，重新登录后清空），登录拦截层据此说明为什么要重新登录
ALTER TABLE settings ADD COLUMN cloud_auth_lost_reason TEXT NOT NULL DEFAULT '';
-- 本地接口（AI 工具经 REST / MCP 访问待办）：开关、端口与权限
ALTER TABLE settings ADD COLUMN local_api_enabled INTEGER NOT NULL DEFAULT 0;
ALTER TABLE settings ADD COLUMN local_api_port INTEGER NOT NULL DEFAULT 18630;
ALTER TABLE settings ADD COLUMN local_api_allow_write INTEGER NOT NULL DEFAULT 1;
ALTER TABLE settings ADD COLUMN local_api_allow_delete INTEGER NOT NULL DEFAULT 1;
-- 本地接口访问令牌：Windows 存系统凭据管理器，其他平台或写入失败时存这里（见 secrets.rs）
ALTER TABLE settings ADD COLUMN local_api_token TEXT NOT NULL DEFAULT '';
