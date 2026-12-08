-- v3.2.3：保留上一枚刷新令牌，客户端没收到轮换后的响应时仍可换取一次（见 routes/auth.rs::refresh）。
ALTER TABLE user_sessions
  ADD COLUMN previous_refresh_token_hash CHAR(64) NULL,
  ADD COLUMN rotated_at DATETIME(3) NULL,
  ADD INDEX idx_user_sessions_prev_token (previous_refresh_token_hash);
