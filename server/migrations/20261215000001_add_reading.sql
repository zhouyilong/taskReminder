-- TaskReminder v3.2.14：阅读成长（工作台子应用）。
-- 数据只存云端，与客户端 SQLite 业务库及同步协议无关。
-- 每个读者有一个版本号 version：每次写入在同一事务里加一，客户端按读者整体重新拉取快照。
-- 约束与索引名统一带 reading_ 前缀（MySQL 外键名库内唯一）。

CREATE TABLE IF NOT EXISTS reading_readers (
  id           VARCHAR(36) NOT NULL,
  -- self：账号本人；managed：代管（孩子等没有账号的人）。
  kind         VARCHAR(16) NOT NULL,
  -- 本人读者对应的账号，每个账号只有一个（代管读者为 NULL）。
  self_user_id VARCHAR(36) NULL,
  name         VARCHAR(80) NOT NULL,
  color        VARCHAR(16) NOT NULL,
  birth_year   INT         NULL,
  owner_id     VARCHAR(36) NOT NULL,
  version      BIGINT      NOT NULL DEFAULT 0,
  created_at   DATETIME(3) NOT NULL,
  updated_at   DATETIME(3) NOT NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uk_reading_readers_self (self_user_id),
  INDEX idx_reading_readers_owner (owner_id)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS reading_managers (
  reader_id VARCHAR(36) NOT NULL,
  user_id   VARCHAR(36) NOT NULL,
  -- owner：所有人（代管读者的创建者 / 本人）；manager：共同管理人。
  role      VARCHAR(16) NOT NULL,
  joined_at DATETIME(3) NOT NULL,
  PRIMARY KEY (reader_id, user_id),
  INDEX idx_reading_managers_user (user_id),
  CONSTRAINT fk_reading_managers_reader FOREIGN KEY (reader_id) REFERENCES reading_readers(id) ON DELETE CASCADE,
  CONSTRAINT fk_reading_managers_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS reading_invites (
  id           VARCHAR(36) NOT NULL,
  -- manage：所有人邀请对方共同管理该读者；plan_for：发起人请求为对方（本人读者）制定计划。
  kind         VARCHAR(16) NOT NULL,
  reader_id    VARCHAR(36) NOT NULL,
  from_user_id VARCHAR(36) NOT NULL,
  -- 需要同意的一方。
  to_user_id   VARCHAR(36) NOT NULL,
  status       VARCHAR(16) NOT NULL,
  created_at   DATETIME(3) NOT NULL,
  expires_at   DATETIME(3) NOT NULL,
  handled_at   DATETIME(3) NULL,
  PRIMARY KEY (id),
  INDEX idx_reading_invites_to (to_user_id, status),
  INDEX idx_reading_invites_from (from_user_id, status),
  INDEX idx_reading_invites_reader (reader_id, status),
  CONSTRAINT fk_reading_invites_reader FOREIGN KEY (reader_id) REFERENCES reading_readers(id) ON DELETE CASCADE,
  CONSTRAINT fk_reading_invites_from FOREIGN KEY (from_user_id) REFERENCES users(id) ON DELETE CASCADE,
  CONSTRAINT fk_reading_invites_to FOREIGN KEY (to_user_id) REFERENCES users(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS reading_books (
  id           VARCHAR(36)   NOT NULL,
  reader_id    VARCHAR(36)   NOT NULL,
  title        VARCHAR(240)  NOT NULL,
  author       VARCHAR(160)  NOT NULL DEFAULT '',
  total_pages  INT           NULL,
  category     VARCHAR(16)   NOT NULL,
  status       VARCHAR(16)   NOT NULL,
  started_on   DATE          NULL,
  finished_on  DATE          NULL,
  rating       TINYINT       NULL,
  review       VARCHAR(2000) NOT NULL DEFAULT '',
  cover_sha256 CHAR(64)      NULL,
  cover_thumb  CHAR(64)      NULL,
  created_by   VARCHAR(36)   NOT NULL,
  updated_by   VARCHAR(36)   NOT NULL,
  created_at   DATETIME(3)   NOT NULL,
  updated_at   DATETIME(3)   NOT NULL,
  PRIMARY KEY (id),
  INDEX idx_reading_books_reader (reader_id),
  INDEX idx_reading_books_cover (cover_sha256),
  INDEX idx_reading_books_thumb (cover_thumb),
  CONSTRAINT fk_reading_books_reader FOREIGN KEY (reader_id) REFERENCES reading_readers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS reading_plans (
  id            VARCHAR(36)   NOT NULL,
  reader_id     VARCHAR(36)   NOT NULL,
  title         VARCHAR(160)  NOT NULL,
  period        VARCHAR(16)   NOT NULL,
  start_date    DATE          NOT NULL,
  end_date      DATE          NOT NULL,
  daily_minutes INT           NULL,
  weekly_days   INT           NULL,
  -- 书目：[{ bookId, due }]，按顺序。
  books         JSON          NOT NULL,
  note          VARCHAR(2000) NOT NULL DEFAULT '',
  created_by    VARCHAR(36)   NOT NULL,
  updated_by    VARCHAR(36)   NOT NULL,
  created_at    DATETIME(3)   NOT NULL,
  updated_at    DATETIME(3)   NOT NULL,
  PRIMARY KEY (id),
  INDEX idx_reading_plans_reader (reader_id, end_date),
  CONSTRAINT fk_reading_plans_reader FOREIGN KEY (reader_id) REFERENCES reading_readers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS reading_logs (
  id          VARCHAR(36)   NOT NULL,
  reader_id   VARCHAR(36)   NOT NULL,
  book_id     VARCHAR(36)   NULL,
  -- 记录时的书名（书删除后仍能显示）；空为自由阅读。
  book_title  VARCHAR(240)  NOT NULL DEFAULT '',
  read_on     DATE          NOT NULL,
  minutes     INT           NOT NULL,
  page_to     INT           NULL,
  note        VARCHAR(2000) NOT NULL DEFAULT '',
  together    TINYINT(1)    NOT NULL DEFAULT 0,
  recorded_by VARCHAR(36)   NOT NULL,
  created_at  DATETIME(3)   NOT NULL,
  updated_at  DATETIME(3)   NOT NULL,
  PRIMARY KEY (id),
  INDEX idx_reading_logs_reader (reader_id, read_on),
  CONSTRAINT fk_reading_logs_reader FOREIGN KEY (reader_id) REFERENCES reading_readers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS reading_activities (
  id         BIGINT        NOT NULL AUTO_INCREMENT,
  reader_id  VARCHAR(36)   NOT NULL,
  actor_id   VARCHAR(36)   NOT NULL,
  actor_name VARCHAR(160)  NOT NULL,
  summary    VARCHAR(2000) NOT NULL,
  created_at DATETIME(3)   NOT NULL,
  PRIMARY KEY (id),
  INDEX idx_reading_activities_reader (reader_id, id),
  INDEX idx_reading_activities_created (created_at),
  CONSTRAINT fk_reading_activities_reader FOREIGN KEY (reader_id) REFERENCES reading_readers(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 封面文件：同一内容只存一份（<READING_FILES_STORAGE_DIR>/<哈希前两位>/<哈希>）。
-- 下载须该读者有书引用此文件；未被任何书引用且上传超过 24 小时的由清理任务删除。
CREATE TABLE IF NOT EXISTS reading_files (
  sha256           CHAR(64)    NOT NULL,
  size             BIGINT      NOT NULL,
  mime             VARCHAR(32) NOT NULL,
  uploaded_by      VARCHAR(36) NULL,
  created_at       DATETIME(3) NOT NULL,
  last_uploaded_at DATETIME(3) NOT NULL,
  PRIMARY KEY (sha256),
  INDEX idx_reading_files_uploaded (last_uploaded_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
