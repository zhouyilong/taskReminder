-- 从新消息提醒打开聊天时用主窗口（0 为独立聊天窗口，默认）。
ALTER TABLE settings ADD COLUMN chat_open_in_main INTEGER NOT NULL DEFAULT 0;
-- 独立窗口的锚定、位置与大小（JSON，按窗口标签），本机设置。
ALTER TABLE settings ADD COLUMN standalone_windows TEXT NOT NULL DEFAULT '';
