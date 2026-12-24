-- v3.2.27 家庭日历的本机设置（不同步）。
-- 关闭提醒的家庭（JSON：家庭 ID 列表）。
ALTER TABLE settings ADD COLUMN family_muted TEXT;
-- 家庭便签的位置、大小、颜色与是否打开（JSON，按账号区分）。
ALTER TABLE settings ADD COLUMN family_stickies TEXT;
-- 本地接口可以访问的家庭：none / all。
ALTER TABLE settings ADD COLUMN local_api_family_scope TEXT NOT NULL DEFAULT 'none';
