-- TaskReminder v3.2.23：微盘分享。链接 /s/<code>，可设提取码与有效期。
-- 提取码保存原文，分享人可以再次查看；DATETIME 一律由服务端按 UTC 写入。

CREATE TABLE IF NOT EXISTS drive_shares (
  id             VARCHAR(36)  NOT NULL PRIMARY KEY,
  code           VARCHAR(16)  NOT NULL COMMENT '链接里的分享码',
  space_id       VARCHAR(36)  NOT NULL,
  user_id        VARCHAR(36)  NOT NULL COMMENT '分享人',
  title          VARCHAR(300) NOT NULL,
  item_count     INT          NOT NULL,
  password       VARCHAR(16)  NULL COMMENT '提取码（小写），NULL 为不设',
  expires_at     DATETIME(3)  NULL COMMENT 'NULL 为永久',
  view_count     BIGINT       NOT NULL DEFAULT 0,
  download_count BIGINT       NOT NULL DEFAULT 0,
  save_count     BIGINT       NOT NULL DEFAULT 0,
  created_at     DATETIME(3)  NOT NULL,
  updated_at     DATETIME(3)  NOT NULL,
  UNIQUE KEY uk_drive_shares_code (code),
  INDEX idx_drive_shares_user (user_id, created_at),
  INDEX idx_drive_shares_expires (expires_at),
  CONSTRAINT fk_drive_shares_space FOREIGN KEY (space_id) REFERENCES drive_spaces(id) ON DELETE CASCADE,
  CONSTRAINT fk_drive_shares_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS drive_share_items (
  share_id VARCHAR(36) NOT NULL,
  node_id  VARCHAR(36) NOT NULL,
  position INT         NOT NULL,
  PRIMARY KEY (share_id, node_id),
  INDEX idx_drive_share_items_node (node_id),
  CONSTRAINT fk_drive_share_items_share FOREIGN KEY (share_id) REFERENCES drive_shares(id) ON DELETE CASCADE,
  CONSTRAINT fk_drive_share_items_node FOREIGN KEY (node_id) REFERENCES drive_nodes(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
