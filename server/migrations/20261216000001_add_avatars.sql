-- TaskReminder v3.2.16：个人头像与群头像。
-- 头像由客户端裁成 256 × 256（十几 KB），直接存库，不另设文件目录；同一内容只存一份，没有引用时随改动删除。

CREATE TABLE IF NOT EXISTS chat_avatars (
  sha256      CHAR(64)     NOT NULL PRIMARY KEY COMMENT '内容哈希（小写十六进制）',
  mime        VARCHAR(32)  NOT NULL,
  size        INT          NOT NULL,
  data        MEDIUMBLOB   NOT NULL,
  created_at  DATETIME(3)  NOT NULL DEFAULT CURRENT_TIMESTAMP(3)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

ALTER TABLE users
  ADD COLUMN avatar_sha256 CHAR(64) NULL COMMENT '个人头像，引用 chat_avatars.sha256',
  ADD INDEX idx_users_avatar (avatar_sha256);

ALTER TABLE chat_conversations
  ADD COLUMN avatar_sha256 CHAR(64) NULL COMMENT '群头像，引用 chat_avatars.sha256',
  ADD INDEX idx_chat_conv_avatar (avatar_sha256);
