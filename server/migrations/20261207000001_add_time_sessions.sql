-- TaskReminder v3.2.2：计时记录同步表（番茄钟专注段、正计时）
-- 每行是一个已结束的计时段；进行中的计时只存在客户端本机，不同步。
-- 旧版本客户端不认识 timeSessions，推送与拉取时都会忽略；新客户端只在健康接口声明
-- `time.sessions` 时推送（见 task_reminder_core::protocol::SYNC_FEATURE_TIME_SESSIONS）。

CREATE TABLE IF NOT EXISTS time_sessions (
  user_id          VARCHAR(36) NOT NULL,
  id               VARCHAR(36) NOT NULL,
  task_id          VARCHAR(36) NULL,
  description      TEXT        NOT NULL,
  kind             VARCHAR(32) NOT NULL,
  started_at       VARCHAR(32) NOT NULL,
  ended_at         VARCHAR(32) NOT NULL,
  duration_seconds INT         NOT NULL DEFAULT 0,
  planned_seconds  INT         NULL,
  completed        TINYINT(1)  NOT NULL DEFAULT 1,
  updated_at       VARCHAR(32) NULL,
  deleted_at       VARCHAR(32) NULL,
  server_seq       BIGINT      NOT NULL DEFAULT 0,
  PRIMARY KEY (user_id, id),
  INDEX idx_time_sessions_user_seq (user_id, server_seq),
  CONSTRAINT fk_time_sessions_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
