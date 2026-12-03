-- TaskReminder v3.1.1：在线聊天（会话、成员与已读水位、消息）
-- DATETIME 一律由服务端按 UTC 写入，不依赖数据库时区。

-- 聊天会话表（私聊 / 群聊 / 公共大厅）
CREATE TABLE IF NOT EXISTS chat_conversations (
  id              VARCHAR(36)  NOT NULL PRIMARY KEY,
  kind            VARCHAR(16)  NOT NULL COMMENT 'direct | group | channel',
  name            VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '群名/频道名，私聊为空',
  direct_key      VARCHAR(80)  NULL UNIQUE COMMENT '私聊唯一键 min(u1,u2):max(u1,u2)，非私聊为 NULL',
  owner_id        VARCHAR(36)  NULL COMMENT '群主 user_id，私聊/公共大厅为 NULL',
  last_message_id BIGINT       NULL,
  last_message_at DATETIME(3)  NULL,
  dissolved_at    DATETIME(3)  NULL COMMENT '群解散时间（软解散）',
  created_at      DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  updated_at      DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
  INDEX idx_chat_conv_last_msg (last_message_at),
  CONSTRAINT fk_chat_conv_owner FOREIGN KEY (owner_id) REFERENCES users(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 会话成员与已读水位表
CREATE TABLE IF NOT EXISTS chat_members (
  conversation_id  VARCHAR(36) NOT NULL,
  user_id          VARCHAR(36) NOT NULL,
  role             VARCHAR(16) NOT NULL DEFAULT 'member' COMMENT 'owner | member',
  last_read_msg_id BIGINT      NOT NULL DEFAULT 0,
  muted            TINYINT(1)  NOT NULL DEFAULT 0 COMMENT '是否免打扰',
  joined_at        DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  PRIMARY KEY (conversation_id, user_id),
  INDEX idx_chat_members_user (user_id),
  CONSTRAINT fk_chat_members_conv FOREIGN KEY (conversation_id) REFERENCES chat_conversations(id) ON DELETE CASCADE,
  CONSTRAINT fk_chat_members_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 聊天消息表（自增 BIGINT 主键天然保序，适合游标分页与已读水位比较）
CREATE TABLE IF NOT EXISTS chat_messages (
  id               BIGINT       NOT NULL AUTO_INCREMENT PRIMARY KEY,
  conversation_id  VARCHAR(36)  NOT NULL,
  sender_id        VARCHAR(36)  NULL COMMENT '账号被删后为 NULL',
  sender_name_snap VARCHAR(64)  NOT NULL DEFAULT '' COMMENT '发送时昵称快照（账号删除后仍可展示）',
  msg_type         VARCHAR(16)  NOT NULL DEFAULT 'text' COMMENT 'text | system（预留 image/file/task）',
  content          TEXT         NOT NULL,
  reply_to_id      BIGINT       NULL,
  client_msg_id    VARCHAR(64)  NULL COMMENT '客户端幂等键',
  metadata         JSON         NULL COMMENT '扩展载荷（预留附件/任务卡片）',
  recalled_at      DATETIME(3)  NULL,
  recalled_by      VARCHAR(36)  NULL COMMENT '撤回操作人（本人或群主）',
  created_at       DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  INDEX idx_chat_msg_conv_id (conversation_id, id),
  INDEX idx_chat_msg_created (created_at),
  UNIQUE KEY uk_chat_msg_client (conversation_id, sender_id, client_msg_id),
  CONSTRAINT fk_chat_msg_conv FOREIGN KEY (conversation_id) REFERENCES chat_conversations(id) ON DELETE CASCADE,
  CONSTRAINT fk_chat_msg_sender FOREIGN KEY (sender_id) REFERENCES users(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
