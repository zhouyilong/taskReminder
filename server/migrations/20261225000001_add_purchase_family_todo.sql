-- TaskReminder v3.2.28：采购发到家庭待办。
-- family_entry_id 不加外键：待办删除后保留，从“最近删除”恢复时重新关联；接口只在待办没有删除时返回它。
-- bought_at / bought_by：家庭待办勾了完成，东西已买到、还没入库（status 仍为 pending）。

ALTER TABLE inventory_purchases
  ADD COLUMN family_entry_id VARCHAR(36) NULL AFTER source,
  ADD COLUMN bought_at       DATETIME(3) NULL AFTER status,
  ADD COLUMN bought_by       VARCHAR(36) NULL AFTER bought_at,
  ADD INDEX idx_inventory_purchases_family (family_entry_id);
