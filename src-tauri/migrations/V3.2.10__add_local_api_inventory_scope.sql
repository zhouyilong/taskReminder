-- v3.2.10 本机设置（不同步）：本地接口能访问的物品收纳范围。
-- none 不允许（默认）、personal 仅个人空间、all 个人空间和家庭。
ALTER TABLE settings ADD COLUMN local_api_inventory_scope TEXT NOT NULL DEFAULT 'none';
