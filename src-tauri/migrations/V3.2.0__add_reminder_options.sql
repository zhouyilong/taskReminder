-- v3.2.0 提醒能力补齐
-- 同步列（登记在 sync_schema.rs::SYNC_TABLES）：以 JSON 文本原样存放
ALTER TABLE tasks ADD COLUMN reminder_offsets TEXT;
ALTER TABLE recurring_tasks ADD COLUMN repeat_options TEXT;
-- 本机设置（不同步）：未处理时再次提醒的次数上限，0 为不限
ALTER TABLE settings ADD COLUMN attention_repeat_limit INTEGER NOT NULL DEFAULT 0;
