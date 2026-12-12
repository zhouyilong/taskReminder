-- 老消息和无需缩略图的文件继续直接使用原件。缩略图随原件清理。
ALTER TABLE chat_files
  ADD COLUMN thumbnail_sha256 CHAR(64) NULL,
  ADD COLUMN thumbnail_size BIGINT NOT NULL DEFAULT 0;
