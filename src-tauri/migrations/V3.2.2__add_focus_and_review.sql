-- v3.2.2 专注计时与回顾
-- 同步表（登记在 sync_schema.rs::SYNC_TABLES）：每行是一个已结束的专注 / 计时段
CREATE TABLE IF NOT EXISTS time_sessions (
    id TEXT PRIMARY KEY,
    task_id TEXT,
    description TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    started_at TEXT NOT NULL,
    ended_at TEXT NOT NULL,
    duration_seconds INTEGER NOT NULL DEFAULT 0,
    planned_seconds INTEGER,
    completed INTEGER NOT NULL DEFAULT 1,
    updated_at TEXT,
    deleted_at TEXT
);
CREATE INDEX IF NOT EXISTS idx_time_sessions_task ON time_sessions(task_id);
CREATE INDEX IF NOT EXISTS idx_time_sessions_started ON time_sessions(started_at);
-- 本机设置（不同步）：番茄钟偏好、进行中的计时、回顾偏好与已看记录（均为 JSON）
ALTER TABLE settings ADD COLUMN focus_prefs TEXT NOT NULL DEFAULT '';
ALTER TABLE settings ADD COLUMN focus_state TEXT NOT NULL DEFAULT '';
ALTER TABLE settings ADD COLUMN review_prefs TEXT NOT NULL DEFAULT '';
ALTER TABLE settings ADD COLUMN review_state TEXT NOT NULL DEFAULT '';
