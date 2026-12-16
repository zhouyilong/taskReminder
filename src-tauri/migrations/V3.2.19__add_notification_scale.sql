-- 提醒弹窗大小（百分比，100 为原来的大小），本机设置。
ALTER TABLE settings ADD COLUMN notification_scale INTEGER NOT NULL DEFAULT 100;
-- 聊天新消息弹出提醒时是否显示消息内容；默认不显示。
ALTER TABLE settings ADD COLUMN chat_show_content INTEGER NOT NULL DEFAULT 0;
