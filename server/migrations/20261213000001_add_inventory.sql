-- TaskReminder v3.2.9：物品收纳（工作台子应用）。
-- 数据只存云端，与客户端 SQLite 业务库及同步协议无关。
-- 每个空间有一个变更序号 seq：每次写入在同一事务里加一并写到改动的行上，客户端按 seq 增量补拉（含墓碑）。
-- 约束与索引名统一带 inventory_ 前缀（MySQL 外键名库内唯一）。

CREATE TABLE IF NOT EXISTS inventory_spaces (
  id             VARCHAR(36)  NOT NULL,
  kind           VARCHAR(16)  NOT NULL,
  name           VARCHAR(80)  NOT NULL,
  owner_id       VARCHAR(36)  NOT NULL,
  -- 个人空间每人只有一个：用生成列做唯一约束（家庭空间为 NULL，不受限制）。
  personal_owner VARCHAR(36)  AS (CASE WHEN kind = 'personal' THEN owner_id ELSE NULL END) STORED,
  seq            BIGINT       NOT NULL DEFAULT 0,
  -- 已物理清理的墓碑的最大序号：增量游标小于它时返回 410，客户端重新加载快照。
  min_seq        BIGINT       NOT NULL DEFAULT 0,
  created_at     DATETIME(3)  NOT NULL,
  updated_at     DATETIME(3)  NOT NULL,
  -- 解散时间：解散后立即不可见，保留期后物理删除。
  deleted_at     DATETIME(3)  NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uk_inventory_spaces_personal (personal_owner),
  INDEX idx_inventory_spaces_owner (owner_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS inventory_members (
  space_id  VARCHAR(36) NOT NULL,
  user_id   VARCHAR(36) NOT NULL,
  role      VARCHAR(16) NOT NULL,
  joined_at DATETIME(3) NOT NULL,
  PRIMARY KEY (space_id, user_id),
  INDEX idx_inventory_members_user (user_id),
  CONSTRAINT fk_inventory_members_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE,
  CONSTRAINT fk_inventory_members_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS inventory_invites (
  id         VARCHAR(36) NOT NULL,
  space_id   VARCHAR(36) NOT NULL,
  inviter_id VARCHAR(36) NOT NULL,
  invitee_id VARCHAR(36) NOT NULL,
  status     VARCHAR(16) NOT NULL,
  created_at DATETIME(3) NOT NULL,
  expires_at DATETIME(3) NOT NULL,
  handled_at DATETIME(3) NULL,
  PRIMARY KEY (id),
  INDEX idx_inventory_invites_invitee (invitee_id, status),
  INDEX idx_inventory_invites_space (space_id, status),
  CONSTRAINT fk_inventory_invites_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE,
  CONSTRAINT fk_inventory_invites_invitee FOREIGN KEY (invitee_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS inventory_locations (
  id         VARCHAR(36)  NOT NULL,
  space_id   VARCHAR(36)  NOT NULL,
  parent_id  VARCHAR(36)  NULL,
  name       VARCHAR(120) NOT NULL,
  kind       VARCHAR(16)  NOT NULL,
  note       VARCHAR(800) NOT NULL DEFAULT '',
  sort_order INT          NOT NULL DEFAULT 0,
  seq        BIGINT       NOT NULL,
  created_by VARCHAR(36)  NULL,
  updated_by VARCHAR(36)  NULL,
  created_at DATETIME(3)  NOT NULL,
  updated_at DATETIME(3)  NOT NULL,
  deleted_at DATETIME(3)  NULL,
  -- 回收站里“永久删除”：不再显示，保留墓碑直到清理（让离线客户端也能收到删除）。
  purged_at  DATETIME(3)  NULL,
  PRIMARY KEY (id),
  INDEX idx_inventory_locations_seq (space_id, seq),
  INDEX idx_inventory_locations_deleted (space_id, deleted_at),
  CONSTRAINT fk_inventory_locations_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS inventory_categories (
  id         VARCHAR(36)  NOT NULL,
  space_id   VARCHAR(36)  NOT NULL,
  name       VARCHAR(40)  NOT NULL,
  icon       VARCHAR(16)  NOT NULL,
  sort_order INT          NOT NULL DEFAULT 0,
  seq        BIGINT       NOT NULL,
  created_at DATETIME(3)  NOT NULL,
  updated_at DATETIME(3)  NOT NULL,
  deleted_at DATETIME(3)  NULL,
  PRIMARY KEY (id),
  INDEX idx_inventory_categories_seq (space_id, seq),
  CONSTRAINT fk_inventory_categories_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS inventory_items (
  id             VARCHAR(36)   NOT NULL,
  space_id       VARCHAR(36)   NOT NULL,
  location_id    VARCHAR(36)   NULL,
  category_id    VARCHAR(36)   NULL,
  name           VARCHAR(160)  NOT NULL,
  quantity       DOUBLE        NOT NULL DEFAULT 1,
  unit           VARCHAR(32)   NOT NULL DEFAULT '',
  min_quantity   DOUBLE        NULL,
  owner_user_id  VARCHAR(36)   NULL,
  status         VARCHAR(16)   NOT NULL DEFAULT 'stored',
  tags           JSON          NULL,
  purchase_date  DATE          NULL,
  price          DOUBLE        NULL,
  expire_date    DATE          NULL,
  warranty_until DATE          NULL,
  lent_to        VARCHAR(120)  NULL,
  lent_due       DATE          NULL,
  note           TEXT          NULL,
  photos         JSON          NULL,
  seq            BIGINT        NOT NULL,
  created_by     VARCHAR(36)   NULL,
  updated_by     VARCHAR(36)   NULL,
  created_at     DATETIME(3)   NOT NULL,
  updated_at     DATETIME(3)   NOT NULL,
  deleted_at     DATETIME(3)   NULL,
  purged_at      DATETIME(3)   NULL,
  PRIMARY KEY (id),
  INDEX idx_inventory_items_seq (space_id, seq),
  INDEX idx_inventory_items_deleted (space_id, deleted_at),
  CONSTRAINT fk_inventory_items_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 照片文件：同一内容（SHA-256）只存一份，存放在 <INVENTORY_FILES_STORAGE_DIR>/<前两位>/<哈希>。
CREATE TABLE IF NOT EXISTS inventory_files (
  sha256           CHAR(64)    NOT NULL,
  size             BIGINT      NOT NULL,
  mime             VARCHAR(32) NOT NULL,
  uploaded_by      VARCHAR(36) NULL,
  created_at       DATETIME(3) NOT NULL,
  last_uploaded_at DATETIME(3) NOT NULL,
  PRIMARY KEY (sha256),
  INDEX idx_inventory_files_uploaded (uploaded_by, last_uploaded_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 物品引用的照片文件（大图与缩略图各一行），用于下载鉴权与清理未引用文件。
CREATE TABLE IF NOT EXISTS inventory_item_files (
  item_id  VARCHAR(36) NOT NULL,
  space_id VARCHAR(36) NOT NULL,
  sha256   CHAR(64)    NOT NULL,
  PRIMARY KEY (item_id, sha256),
  INDEX idx_inventory_item_files_sha (sha256, space_id),
  CONSTRAINT fk_inventory_item_files_item FOREIGN KEY (item_id) REFERENCES inventory_items(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS inventory_activities (
  id          BIGINT       NOT NULL AUTO_INCREMENT,
  space_id    VARCHAR(36)  NOT NULL,
  actor_id    VARCHAR(36)  NULL,
  actor_name  VARCHAR(64)  NOT NULL,
  action      VARCHAR(32)  NOT NULL,
  target_type VARCHAR(16)  NOT NULL,
  target_id   VARCHAR(36)  NULL,
  target_name VARCHAR(160) NOT NULL,
  summary     VARCHAR(500) NOT NULL DEFAULT '',
  created_at  DATETIME(3)  NOT NULL,
  PRIMARY KEY (id),
  INDEX idx_inventory_activities_space (space_id, id),
  INDEX idx_inventory_activities_target (space_id, target_id, id),
  CONSTRAINT fk_inventory_activities_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
