-- v3.2.18 本机设置（不同步）：便签透明度独立于主窗口透明度。
-- 此前便签跟随 window_opacity，升级时沿用它，外观不变。
UPDATE settings SET sticky_note_opacity = MIN(1.0, MAX(0.3, COALESCE(window_opacity, 1.0)));
