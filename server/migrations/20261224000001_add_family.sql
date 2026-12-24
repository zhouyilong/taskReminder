-- TaskReminder v3.2.27：家庭日历与共同待办（工作台子应用）。
-- 家庭、成员与邀请沿用 inventory_spaces / inventory_members / inventory_invites，这里只存日历数据。
-- 每个家庭有自己的变更序号（family_boards.seq），不占用 inventory_spaces.seq；客户端按 seq 增量补拉（含墓碑）。
-- 日期与时间存本地时间文本，不换算时区。约束与索引名统一带 family_ 前缀（MySQL 外键名库内唯一）。

CREATE TABLE IF NOT EXISTS family_boards (
  space_id   VARCHAR(36) NOT NULL,
  seq        BIGINT      NOT NULL DEFAULT 0,
  -- 已物理清理的墓碑的最大序号：增量游标小于它时返回 410，客户端重新加载快照。
  min_seq    BIGINT      NOT NULL DEFAULT 0,
  created_at DATETIME(3) NOT NULL,
  PRIMARY KEY (space_id),
  CONSTRAINT fk_family_boards_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 家人：有账号的由服务端按成员表自动维护，没有账号的（孩子、老人）由成员添加。行不物理删除，以便显示旧内容里的名字。
CREATE TABLE IF NOT EXISTS family_people (
  id         VARCHAR(36) NOT NULL,
  space_id   VARCHAR(36) NOT NULL,
  user_id    VARCHAR(36) NULL,
  name       VARCHAR(80) NOT NULL,
  color      VARCHAR(16) NOT NULL,
  left_at    DATETIME(3) NULL,
  seq        BIGINT      NOT NULL,
  created_at DATETIME(3) NOT NULL,
  deleted_at DATETIME(3) NULL,
  PRIMARY KEY (id),
  UNIQUE KEY uk_family_people_user (space_id, user_id),
  INDEX idx_family_people_seq (space_id, seq),
  INDEX idx_family_people_account (user_id),
  CONSTRAINT fk_family_people_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE,
  CONSTRAINT fk_family_people_user FOREIGN KEY (user_id) REFERENCES users(id) ON DELETE SET NULL
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 日程与待办。created_by / updated_by / people_changed_by 都是家人 ID。
CREATE TABLE IF NOT EXISTS family_entries (
  id                  VARCHAR(36)  NOT NULL,
  space_id            VARCHAR(36)  NOT NULL,
  kind                VARCHAR(16)  NOT NULL,
  title               VARCHAR(240) NOT NULL,
  location            VARCHAR(240) NOT NULL DEFAULT '',
  note                TEXT         NOT NULL,
  note_rev            BIGINT       NOT NULL DEFAULT 0,
  start_date          VARCHAR(10)  NULL,
  start_time          VARCHAR(5)   NULL,
  end_date            VARCHAR(10)  NULL,
  end_time            VARCHAR(5)   NULL,
  rule                JSON         NULL,
  skipped_dates       JSON         NOT NULL,
  people              JSON         NOT NULL,
  people_changed_at   DATETIME(3)  NULL,
  people_changed_by   VARCHAR(36)  NULL,
  reminders           JSON         NOT NULL,
  schedule_changed_at DATETIME(3)  NOT NULL,
  seq                 BIGINT       NOT NULL,
  created_by          VARCHAR(36)  NULL,
  updated_by          VARCHAR(36)  NULL,
  created_at          DATETIME(3)  NOT NULL,
  updated_at          DATETIME(3)  NOT NULL,
  deleted_at          DATETIME(3)  NULL,
  PRIMARY KEY (id),
  INDEX idx_family_entries_seq (space_id, seq),
  INDEX idx_family_entries_deleted (space_id, deleted_at),
  CONSTRAINT fk_family_entries_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

-- 完成情况：occurrence 为重复内容那一次的日期，不重复的固定为 once。取消完成时清空 done_at，行保留。
CREATE TABLE IF NOT EXISTS family_completions (
  entry_id   VARCHAR(36) NOT NULL,
  occurrence VARCHAR(10) NOT NULL,
  space_id   VARCHAR(36) NOT NULL,
  done_by    VARCHAR(36) NULL,
  done_at    DATETIME(3) NULL,
  seq        BIGINT      NOT NULL,
  PRIMARY KEY (entry_id, occurrence),
  INDEX idx_family_completions_seq (space_id, seq),
  CONSTRAINT fk_family_completions_entry FOREIGN KEY (entry_id) REFERENCES family_entries(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;

CREATE TABLE IF NOT EXISTS family_activities (
  id          BIGINT       NOT NULL AUTO_INCREMENT,
  space_id    VARCHAR(36)  NOT NULL,
  actor_id    VARCHAR(36)  NULL,
  actor_name  VARCHAR(80)  NOT NULL,
  action      VARCHAR(32)  NOT NULL,
  target_id   VARCHAR(36)  NULL,
  target_name VARCHAR(240) NOT NULL,
  summary     VARCHAR(500) NOT NULL DEFAULT '',
  created_at  DATETIME(3)  NOT NULL,
  PRIMARY KEY (id),
  INDEX idx_family_activities_space (space_id, id),
  CONSTRAINT fk_family_activities_space FOREIGN KEY (space_id) REFERENCES inventory_spaces(id) ON DELETE CASCADE
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
