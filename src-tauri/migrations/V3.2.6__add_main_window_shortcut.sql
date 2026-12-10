-- v3.2.6 本机设置（不同步）：显示/隐藏主窗口的全局快捷键。
-- NULL 表示使用默认值（Ctrl+Alt+T），空字符串表示用户清除了快捷键。
ALTER TABLE settings ADD COLUMN main_window_shortcut TEXT;
