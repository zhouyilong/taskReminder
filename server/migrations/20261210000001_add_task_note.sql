-- TaskReminder v3.2.5：记事便签（不进入便签集合、待办与四象限的便签）
-- 1 为记事，NULL 为待办。旧版本客户端推送的行不带该列时保留库中现值（Presence::Absent）。
ALTER TABLE tasks ADD COLUMN is_note TINYINT(1) NULL AFTER reminder_offsets;
