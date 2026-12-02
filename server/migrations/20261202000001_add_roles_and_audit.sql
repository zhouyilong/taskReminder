-- TaskReminder v3.1.0：角色（权限点组合）与后台操作审计日志

CREATE TABLE roles (
  role_key    VARCHAR(32)  NOT NULL PRIMARY KEY,
  name        VARCHAR(64)  NOT NULL,
  description VARCHAR(255) NOT NULL DEFAULT '',
  permissions JSON         NOT NULL COMMENT '权限点数组；admin 在代码中恒为全部权限',
  is_system   TINYINT(1)   NOT NULL DEFAULT 0,
  created_at  DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  updated_at  DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

INSERT INTO roles (role_key, name, description, permissions, is_system) VALUES
  ('admin',    '超级管理员', '拥有全部权限',                 JSON_ARRAY(), 1),
  ('user',     '普通用户',   '仅使用桌面端同步自己的数据',   JSON_ARRAY(), 1),
  ('operator', '数据运维',   '协助排查与修复账号数据',
     JSON_ARRAY('console.access', 'users.view', 'sessions.manage', 'data.view', 'data.edit', 'data.export'), 0),
  ('auditor',  '只读审计',   '只读查看账号、数据与审计日志',
     JSON_ARRAY('console.access', 'users.view', 'data.view', 'audit.view'), 0);

-- users.role 扩展为可存放自定义角色 key（现有 admin / user 数据不变）
ALTER TABLE users MODIFY COLUMN role VARCHAR(32) NOT NULL DEFAULT 'user' COMMENT 'roles.role_key';
ALTER TABLE users ADD INDEX idx_users_role (role);

CREATE TABLE audit_logs (
  id              BIGINT UNSIGNED NOT NULL AUTO_INCREMENT PRIMARY KEY,
  actor_user_id   VARCHAR(36)  NULL,
  actor_username  VARCHAR(64)  NOT NULL DEFAULT '',
  action          VARCHAR(64)  NOT NULL COMMENT '如 user.create / data.task.update / release.delete',
  target_type     VARCHAR(32)  NOT NULL DEFAULT '',
  target_user_id  VARCHAR(36)  NULL,
  target_id       VARCHAR(64)  NULL,
  summary         JSON         NULL,
  ip              VARCHAR(64)  NOT NULL DEFAULT '',
  user_agent      VARCHAR(255) NOT NULL DEFAULT '',
  created_at      DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  INDEX idx_audit_created (created_at),
  INDEX idx_audit_actor (actor_user_id, created_at),
  INDEX idx_audit_target_user (target_user_id, created_at),
  INDEX idx_audit_action (action, created_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
