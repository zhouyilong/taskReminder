-- TaskReminder v3.2.24：物品管理的采购（待购买 → 已入库）。
-- 与物品一样属于某个空间，写入时用空间的 seq，删除写墓碑（deleted_at），清理任务按回收站保留期物理删除。

CREATE TABLE IF NOT EXISTS inventory_purchases (
  id                VARCHAR(36)   NOT NULL,
  space_id          VARCHAR(36)   NOT NULL,
  -- 补货：入库时数量加到这件物品上（物品被删除后按新物品入库）。
  item_id           VARCHAR(36)   NULL,
  name              VARCHAR(160)  NOT NULL,
  category_id       VARCHAR(36)   NULL,
  quantity          DOUBLE        NOT NULL DEFAULT 1,
  unit              VARCHAR(32)   NOT NULL DEFAULT '',
  est_price         DOUBLE        NULL,
  channel           VARCHAR(80)   NOT NULL DEFAULT '',
  link              VARCHAR(1000) NOT NULL DEFAULT '',
  location_id       VARCHAR(36)   NULL,
  assignee_user_id  VARCHAR(36)   NULL,
  need_by           DATE          NULL,
  note              VARCHAR(2000) NOT NULL DEFAULT '',
  -- manual 手动添加 / lowstock 库存不足时自动加入
  source            VARCHAR(16)   NOT NULL DEFAULT 'manual',
  -- pending 待购买 / received 已入库
  status            VARCHAR(16)   NOT NULL DEFAULT 'pending',
  received_quantity DOUBLE        NULL,
  paid_amount       DOUBLE        NULL,
  purchase_date     DATE          NULL,
  received_at       DATETIME(3)   NULL,
  received_by       VARCHAR(36)   NULL,
  received_item_id  VARCHAR(36)   NULL,
  seq               BIGINT        NOT NULL,
  created_by        VARCHAR(36)   NULL,
  updated_by        VARCHAR(36)   NULL,
  created_at        DATETIME(3)   NOT NULL,
  updated_at        DATETIME(3)   NOT NULL,
  deleted_at        DATETIME(3)   NULL,
  purged_at         DATETIME(3)   NULL,
  PRIMARY KEY (id),
  INDEX idx_inventory_purchases_seq (space_id, seq),
  INDEX idx_inventory_purchases_status (space_id, status, deleted_at),
  INDEX idx_inventory_purchases_item (space_id, item_id),
  CONSTRAINT fk_inventory_purchases_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
