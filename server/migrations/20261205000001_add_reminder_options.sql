-- TaskReminder v3.2.0：提醒能力补齐的同步列
-- 两列都以 JSON 文本原样存放，服务端不解析内容，只校验格式与长度（见 task_reminder_core::protocol）。
-- 旧版本客户端推送的行不带这两列时保留库中现值（Presence::Absent），不会被抹成 NULL。

-- 待办多次提醒：截止时间前的各提醒点（分钟），如 [1440,60,0]
ALTER TABLE tasks ADD COLUMN reminder_offsets VARCHAR(256) NULL AFTER urgent;

-- 新重复规则的附加参数：月份、间隔、锚点、闰月、提前天数等
ALTER TABLE recurring_tasks ADD COLUMN repeat_options VARCHAR(1024) NULL AFTER temp_replaces;
