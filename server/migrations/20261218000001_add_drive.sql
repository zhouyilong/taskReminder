-- TaskReminder v3.2.18：微盘。每个账号一个“我的微盘”，每个聊天会话一个共享微盘。
-- 文件内容与聊天共用 chat_files（同一内容只存一份），经 drive_nodes.file_id 引用。
-- DATETIME 一律由服务端按 UTC 写入。

CREATE TABLE IF NOT EXISTS drive_spaces (
  id              VARCHAR(36) NOT NULL PRIMARY KEY,
  owner_id        VARCHAR(36) NULL COMMENT '“我的微盘”的账号，会话微盘为 NULL',
  conversation_id VARCHAR(36) NULL COMMENT '会话微盘对应的会话，“我的微盘”为 NULL',
  version         BIGINT      NOT NULL DEFAULT 0 COMMENT '每次改动加一',
  created_at      DATETIME(3) NOT NULL,
  UNIQUE KEY uk_drive_spaces_owner (owner_id),
  UNIQUE KEY uk_drive_spaces_conv (conversation_id),
  CONSTRAINT fk_drive_spaces_owner FOREIGN KEY (owner_id) REFERENCES users(id) ON DELETE CASCADE,
  CONSTRAINT fk_drive_spaces_conv FOREIGN KEY (conversation_id) REFERENCES chat_conversations(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS drive_nodes (
  id                     VARCHAR(36)  NOT NULL PRIMARY KEY,
  space_id               VARCHAR(36)  NOT NULL,
  parent_id              VARCHAR(36)  NULL COMMENT '上级文件夹，根目录为 NULL',
  kind                   VARCHAR(16)  NOT NULL COMMENT 'folder | file',
  name                   VARCHAR(255) NOT NULL,
  file_id                VARCHAR(36)  NULL COMMENT '文件引用的 chat_files.id',
  size                   BIGINT       NOT NULL DEFAULT 0,
  created_by             VARCHAR(36)  NULL COMMENT '账号删除后为 NULL',
  created_by_name        VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '添加时的昵称快照',
  source_conversation_id VARCHAR(36)  NULL COMMENT '从聊天存入时的会话',
  source_message_id      BIGINT       NULL,
  created_at             DATETIME(3)  NOT NULL,
  updated_at             DATETIME(3)  NOT NULL,
  deleted_at             DATETIME(3)  NULL COMMENT '在回收站中',
  deleted_by             VARCHAR(36)  NULL,
  deleted_by_name        VARCHAR(64)  NULL,
  trash_root_id          VARCHAR(36)  NULL COMMENT '随哪一项一起删除的（删除文件夹时为该文件夹的 ID）',
  INDEX idx_drive_nodes_space (space_id, deleted_at),
  INDEX idx_drive_nodes_file (file_id),
  INDEX idx_drive_nodes_deleted (deleted_at),
  CONSTRAINT fk_drive_nodes_space FOREIGN KEY (space_id) REFERENCES drive_spaces(id) ON DELETE CASCADE,
  CONSTRAINT fk_drive_nodes_creator FOREIGN KEY (created_by) REFERENCES users(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
