-- TaskReminder v3.2.17：会话内置顶消息、会话列表置顶、消息收藏与语音通话记录。
-- DATETIME 一律由服务端按 UTC 写入。

-- 会话内置顶的消息（成员都能看到）；消息被清理或会话删除时级联删除，撤回时由服务端删除。
CREATE TABLE IF NOT EXISTS chat_message_pins (
  message_id      BIGINT       NOT NULL PRIMARY KEY,
  conversation_id VARCHAR(36)  NOT NULL,
  pinned_by       VARCHAR(36)  NULL COMMENT '置顶人，账号删除后为 NULL',
  pinned_by_name  VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '置顶时的昵称快照',
  pinned_at       DATETIME(3)  NOT NULL,
  INDEX idx_chat_pins_conv (conversation_id, pinned_at),
  CONSTRAINT fk_chat_pins_message FOREIGN KEY (message_id) REFERENCES chat_messages(id) ON DELETE CASCADE,
  CONSTRAINT fk_chat_pins_conv FOREIGN KEY (conversation_id) REFERENCES chat_conversations(id) ON DELETE CASCADE,
  CONSTRAINT fk_chat_pins_user FOREIGN KEY (pinned_by) REFERENCES users(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 本人把会话置顶在列表最上面的时间。
ALTER TABLE chat_members
  ADD COLUMN pinned_at DATETIME(3) NULL COMMENT '会话列表置顶时间（只对本人）' AFTER muted;

-- 消息收藏（只对本人）：内容是收藏时的快照，不随原消息清理，因此 message_id 不建外键。
CREATE TABLE IF NOT EXISTS chat_favorites (
  id                BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
  user_id           VARCHAR(36)  NOT NULL,
  message_id        BIGINT       NOT NULL,
  conversation_id   VARCHAR(36)  NOT NULL,
  conversation_kind VARCHAR(16)  NOT NULL,
  conversation_name VARCHAR(64)  NOT NULL DEFAULT '',
  sender_id         VARCHAR(36)  NULL,
  sender_name       VARCHAR(64)  NOT NULL DEFAULT '',
  msg_type          VARCHAR(16)  NOT NULL,
  content           TEXT         NOT NULL,
  file_id           VARCHAR(36)  NULL COMMENT '图片 / 文件引用的 chat_files.id',
  message_at        DATETIME(3)  NOT NULL,
  created_at        DATETIME(3)  NOT NULL,
  UNIQUE KEY uk_chat_favorites_user_message (user_id, message_id),
  INDEX idx_chat_favorites_message (message_id),
  INDEX idx_chat_favorites_file (file_id),
  CONSTRAINT fk_chat_favorites_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 语音通话记录（msg_type = 'call'）的结果与时长。
ALTER TABLE chat_messages
  ADD COLUMN call_result VARCHAR(16) NULL COMMENT 'completed | declined | cancelled | missed' AFTER file_id,
  ADD COLUMN call_seconds INT NULL COMMENT '接通后的时长（秒）' AFTER call_result;
