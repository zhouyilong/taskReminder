-- v3.2.16 本机设置（不同步）：截图的全局快捷键。
-- NULL 表示使用默认值（Ctrl+Alt+X），空字符串表示用户清除了快捷键。
ALTER TABLE settings ADD COLUMN screenshot_shortcut TEXT;
