-- TaskReminder v3.2.8：工作台子应用目录、分类与每个账号的常用应用。
-- 子应用代码随客户端发布（task_reminder_core::workbench::BUILTIN_APPS），服务端只决定上架与展示信息。
-- 内置应用与分类由服务端启动时登记（bootstrap::ensure_workbench_catalog），登记过的不再覆盖。

CREATE TABLE IF NOT EXISTS workbench_categories (
  category_key VARCHAR(32)  NOT NULL,
  name         VARCHAR(40)  NOT NULL,
  sort_order   INT          NOT NULL DEFAULT 0,
  created_at   DATETIME(3)  NOT NULL,
  updated_at   DATETIME(3)  NOT NULL,
  PRIMARY KEY (category_key)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS workbench_apps (
  app_key            VARCHAR(32)  NOT NULL,
  kind               VARCHAR(16)  NOT NULL DEFAULT 'builtin',
  name               VARCHAR(40)  NOT NULL,
  description        VARCHAR(200) NOT NULL DEFAULT '',
  keywords           JSON         NULL,
  category_key       VARCHAR(32)  NOT NULL,
  icon               VARCHAR(32)  NOT NULL,
  color              VARCHAR(16)  NOT NULL,
  sort_order         INT          NOT NULL DEFAULT 0,
  featured           TINYINT(1)   NOT NULL DEFAULT 0,
  published          TINYINT(1)   NOT NULL DEFAULT 0,
  min_client_version VARCHAR(32)  NULL,
  -- 预留：按角色控制可见范围（本版不读）。
  audience           JSON         NULL,
  updated_at         DATETIME(3)  NOT NULL,
  updated_by         VARCHAR(64)  NULL,
  PRIMARY KEY (app_key),
  INDEX idx_workbench_apps_category (category_key)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS workbench_prefs (
  user_id    VARCHAR(36) NOT NULL,
  favorites  JSON        NOT NULL,
  updated_at DATETIME(3) NOT NULL,
  PRIMARY KEY (user_id),
  CONSTRAINT fk_workbench_prefs_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 已登记过的内置项（如 `app:json-format`、`category:time`）：登记过的不会因后台删除或修改而被重新写回。
CREATE TABLE IF NOT EXISTS workbench_seeds (
  seed_key   VARCHAR(80) NOT NULL,
  created_at DATETIME(3) NOT NULL,
  PRIMARY KEY (seed_key)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 目录版本（单行）：后台每次改动加一，经 SSE `workbench` 事件通知客户端刷新。
CREATE TABLE IF NOT EXISTS workbench_meta (
  id              TINYINT NOT NULL,
  catalog_version BIGINT  NOT NULL DEFAULT 1,
  PRIMARY KEY (id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

INSERT IGNORE INTO workbench_meta (id, catalog_version) VALUES (1, 1);
