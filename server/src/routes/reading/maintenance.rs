//! 阅读成长的定时清理、删除账号时的处理与后台统计。

use std::path::Path;

use chrono::Duration;
use sqlx::{MySql, MySqlPool, Row, Transaction};
use task_reminder_core::reading::{ReadingStats, ACTIVITY_RETENTION_DAYS, ROLE_OWNER};

use super::now_utc;
use crate::config::ServerConfig;
use crate::routes::chat::files::relpath_for;

/// 未被任何书引用的封面保留多久（上传后还没保存书的情况）。
const ORPHAN_FILE_HOURS: i64 = 24;
/// 处理完或过期的邀请保留天数。
const INVITE_RETENTION_DAYS: i64 = 30;

const REFERENCED: &str = "EXISTS (SELECT 1 FROM reading_books b WHERE b.cover_sha256 = f.sha256)
     OR EXISTS (SELECT 1 FROM reading_books b WHERE b.cover_thumb = f.sha256)";

async fn purge_orphan_files(pool: &MySqlPool, root: &Path) -> Result<u64, sqlx::Error> {
    let cutoff = now_utc() - Duration::hours(ORPHAN_FILE_HOURS);
    let hashes: Vec<String> = sqlx::query_scalar(&format!(
        "SELECT f.sha256 FROM reading_files f WHERE f.last_uploaded_at < ? AND NOT ({REFERENCED}) LIMIT 2000"
    ))
    .bind(cutoff)
    .fetch_all(pool)
    .await?;
    let mut deleted = 0;
    for hash in hashes {
        // 持有哈希行锁重新核对秒传时间和引用，落盘删除完再放行上传。
        let mut tx = pool.begin().await?;
        let removed = sqlx::query(&format!(
            "DELETE f FROM reading_files f WHERE f.sha256 = ? AND f.last_uploaded_at < ? AND NOT ({REFERENCED})"
        ))
        .bind(&hash)
        .bind(cutoff)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if removed == 0 {
            tx.rollback().await?;
            continue;
        }
        match tokio::fs::remove_file(root.join(relpath_for(&hash))).await {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                tracing::warn!(error = %err, "删除阅读封面失败");
                continue;
            }
        }
        tx.commit().await?;
        deleted += removed;
    }
    Ok(deleted)
}

/// 执行一轮清理：过期动态与邀请、未引用封面。
pub async fn run_cleanup(pool: &MySqlPool, config: &ServerConfig) -> Result<(), sqlx::Error> {
    let activities = sqlx::query("DELETE FROM reading_activities WHERE created_at < ?")
        .bind(now_utc() - Duration::days(ACTIVITY_RETENTION_DAYS))
        .execute(pool)
        .await?
        .rows_affected();
    let invite_cutoff = now_utc() - Duration::days(INVITE_RETENTION_DAYS);
    sqlx::query(
        "DELETE FROM reading_invites WHERE (status <> 'pending' AND handled_at < ?) OR expires_at < ?",
    )
    .bind(invite_cutoff)
    .bind(invite_cutoff)
    .execute(pool)
    .await?;
    let files = purge_orphan_files(pool, &config.reading_files_storage_dir).await?;
    if activities + files > 0 {
        tracing::info!(activities, files, "已清理阅读成长的过期数据");
    }
    Ok(())
}

/// 每 6 小时清理一次（服务启动时立即执行一次）。
pub fn spawn_cleanup_task(pool: MySqlPool, config: ServerConfig) {
    if !config.reading_enabled {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            if let Err(err) = run_cleanup(&pool, &config).await {
                tracing::error!(error = %err, "清理阅读成长数据失败");
            }
        }
    });
}

/// 删除账号前调用（同一事务）：删除本人读者；他作为所有人的代管读者转给最早加入的共同管理人，
/// 没有则删除。管理关系与邀请随账号外键级联删除。
pub async fn handle_user_deleted(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM reading_readers WHERE self_user_id = ?")
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    let owned: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM reading_readers WHERE kind = 'managed' AND owner_id = ?",
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?;
    for reader_id in owned {
        let successor: Option<String> = sqlx::query_scalar(
            "SELECT user_id FROM reading_managers WHERE reader_id = ? AND user_id <> ?
             ORDER BY joined_at, user_id LIMIT 1",
        )
        .bind(&reader_id)
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        match successor {
            Some(next) => {
                sqlx::query(
                    "UPDATE reading_managers SET role = ? WHERE reader_id = ? AND user_id = ?",
                )
                .bind(ROLE_OWNER)
                .bind(&reader_id)
                .bind(&next)
                .execute(&mut **tx)
                .await?;
                sqlx::query(
                    "UPDATE reading_readers SET owner_id = ?, version = version + 1 WHERE id = ?",
                )
                .bind(&next)
                .bind(&reader_id)
                .execute(&mut **tx)
                .await?;
            }
            None => {
                sqlx::query("DELETE FROM reading_readers WHERE id = ?")
                    .bind(&reader_id)
                    .execute(&mut **tx)
                    .await?;
            }
        }
    }
    Ok(())
}

/// 后台概览：读者、计划、记录与封面占用。
pub async fn admin_stats(pool: &MySqlPool) -> Result<ReadingStats, sqlx::Error> {
    let row = sqlx::query(
        "SELECT
           (SELECT COUNT(*) FROM reading_readers) AS readers,
           (SELECT COUNT(*) FROM reading_readers WHERE kind = 'managed') AS managed_readers,
           (SELECT COUNT(*) FROM reading_plans) AS plans,
           (SELECT COUNT(*) FROM reading_logs) AS logs,
           (SELECT COUNT(*) FROM reading_files) AS cover_files,
           (SELECT CAST(COALESCE(SUM(size), 0) AS SIGNED) FROM reading_files) AS cover_bytes",
    )
    .fetch_one(pool)
    .await?;
    Ok(ReadingStats {
        readers: row.try_get("readers")?,
        managed_readers: row.try_get("managed_readers")?,
        plans: row.try_get("plans")?,
        logs: row.try_get("logs")?,
        cover_files: row.try_get("cover_files")?,
        cover_bytes: row.try_get("cover_bytes")?,
    })
}
