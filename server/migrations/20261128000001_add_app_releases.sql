CREATE TABLE app_releases (
  id              VARCHAR(36) NOT NULL PRIMARY KEY,
  version         VARCHAR(32) COLLATE utf8mb4_0900_as_cs NOT NULL,
  platform        VARCHAR(32) NOT NULL DEFAULT 'windows-x86_64',
  file_name       VARCHAR(255) NOT NULL,
  storage_relpath VARCHAR(512) NOT NULL COMMENT '相对 UPDATES_STORAGE_DIR 的安全路径',
  file_size       BIGINT UNSIGNED NOT NULL,
  sha256          CHAR(64) NOT NULL,
  notes           TEXT NOT NULL,
  is_published    TINYINT(1) NOT NULL DEFAULT 1,
  download_count  BIGINT UNSIGNED NOT NULL DEFAULT 0,
  uploaded_by     VARCHAR(36) NULL COMMENT '管理员 user_id，发布令牌操作时为空',
  published_at    DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  created_at      DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  updated_at      DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3) ON UPDATE CURRENT_TIMESTAMP(3),
  UNIQUE KEY uk_releases_version_platform (version, platform),
  INDEX idx_releases_platform_pub (platform, is_published, published_at)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_0900_ai_ci;
