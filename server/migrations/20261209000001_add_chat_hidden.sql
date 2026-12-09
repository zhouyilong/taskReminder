-- TaskReminder v3.2.4：聊天消息“删除”（只对自己隐藏）与“清空聊天记录”。

-- 本人删除的消息：其他成员仍可见；消息被清理（保留期）或账号删除时级联删除。
CREATE TABLE IF NOT EXISTS chat_message_hidden (
  user_id         VARCHAR(36) NOT NULL,
  message_id      BIGINT      NOT NULL,
  conversation_id VARCHAR(36) NOT NULL,
  hidden_at       DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  PRIMARY KEY (user_id, message_id),
  INDEX idx_chat_hidden_user_conv (user_id, conversation_id),
  CONSTRAINT fk_chat_hidden_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE,
  CONSTRAINT fk_chat_hidden_message FOREIGN KEY (message_id) REFERENCES chat_messages(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 本人清空聊天记录的水位：ID 不大于它的消息对本人不可见。
ALTER TABLE chat_members
  ADD COLUMN cleared_before_id BIGINT NOT NULL DEFAULT 0 COMMENT '清空聊天记录水位（只对本人）' AFTER last_read_msg_id;
