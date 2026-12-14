-- v3.2.15 本机设置（不同步）：本地接口能访问的阅读成长范围。
-- none 不允许（默认）、self 仅我自己、all 我管理的全部读者。
ALTER TABLE settings ADD COLUMN local_api_reading_scope TEXT NOT NULL DEFAULT 'none';
