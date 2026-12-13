-- v3.2.14 本机设置（不同步）：呼出聊天的全局快捷键。
-- NULL 表示使用默认值（Ctrl+Alt+C），空字符串表示用户清除了快捷键。
ALTER TABLE settings ADD COLUMN chat_shortcut TEXT;
