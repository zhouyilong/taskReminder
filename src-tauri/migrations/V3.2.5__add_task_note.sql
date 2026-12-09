-- v3.2.5 记事便签
-- 同步列（登记在 sync_schema.rs::SYNC_TABLES）：1 为记事（不进入便签集合、待办与四象限），NULL 为待办
ALTER TABLE tasks ADD COLUMN is_note INTEGER;
-- 本机设置（不同步）：网络代理，none 不使用代理（默认）、system 跟随系统
ALTER TABLE settings ADD COLUMN network_proxy_mode TEXT NOT NULL DEFAULT 'none';
