-- TaskReminder v3.2.6：聊天图片与文件。
-- 同一内容（SHA-256）只存一份，消息经 chat_messages.file_id 引用；撤回时解除引用。
-- DATETIME 一律由服务端按 UTC 写入。

CREATE TABLE IF NOT EXISTS chat_files (
  id               VARCHAR(36)  NOT NULL PRIMARY KEY,
  sha256           CHAR(64)     NOT NULL COMMENT '内容哈希（小写十六进制）',
  size             BIGINT       NOT NULL,
  mime             VARCHAR(128) NOT NULL DEFAULT 'application/octet-stream',
  kind             VARCHAR(16)  NOT NULL DEFAULT 'file' COMMENT 'image | file（按文件头判定）',
  original_name    VARCHAR(255) NOT NULL DEFAULT '' COMMENT '首次上传时的文件名',
  storage_relpath  VARCHAR(255) NOT NULL COMMENT '相对 CHAT_FILES_STORAGE_DIR 的路径',
  uploaded_by      VARCHAR(36)  NULL,
  created_at       DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  last_uploaded_at DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3) COMMENT '最近一次上传或秒传，清理未引用文件时留出发送时间',
  UNIQUE KEY uk_chat_files_sha256 (sha256),
  INDEX idx_chat_files_created (created_at),
  CONSTRAINT fk_chat_files_uploader FOREIGN KEY (uploaded_by) REFERENCES users(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

ALTER TABLE chat_messages
  ADD COLUMN file_id VARCHAR(36) NULL COMMENT '图片 / 文件消息引用的 chat_files.id' AFTER client_msg_id,
  ADD INDEX idx_chat_msg_file (file_id);
