//! 家庭日历的定时清理与删除账号时的处理。解散的家庭由物品管理的清理任务删除，日历数据随外键级联删除。

use chrono::Duration;
use sqlx::{MySql, MySqlPool, Transaction};
use task_reminder_core::family::{ACTIVITY_RETENTION_DAYS, TRASH_DAYS};

use super::{boards_of, member_name, now_utc};
use crate::config::ServerConfig;

/// 执行一轮清理：删除超过 30 天的内容（并推进 `min_seq`）与超过 365 天的动态。
pub async fn run_cleanup(pool: &MySqlPool) -> Result<(), sqlx::Error> {
    let cutoff = now_utc() - Duration::days(TRASH_DAYS);
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE family_boards b
         INNER JOIN (SELECT space_id, MAX(seq) AS max_seq FROM family_entries
                     WHERE deleted_at IS NOT NULL AND deleted_at < ? GROUP BY space_id) x
           ON x.space_id = b.space_id
         SET b.min_seq = GREATEST(b.min_seq, x.max_seq)",
    )
    .bind(cutoff)
    .execute(&mut *tx)
    .await?;
    let entries =
        sqlx::query("DELETE FROM family_entries WHERE deleted_at IS NOT NULL AND deleted_at < ?")
            .bind(cutoff)
            .execute(&mut *tx)
            .await?
            .rows_affected();
    tx.commit().await?;
    let activities = sqlx::query("DELETE FROM family_activities WHERE created_at < ?")
        .bind(now_utc() - Duration::days(ACTIVITY_RETENTION_DAYS))
        .execute(pool)
        .await?
        .rows_affected();
    if entries + activities > 0 {
        tracing::info!(entries, activities, "已清理家庭日历的过期数据");
    }
    Ok(())
}

/// 每 6 小时清理一次（服务启动时立即执行一次）。
pub fn spawn_cleanup_task(pool: MySqlPool, config: ServerConfig) {
    if !config.family_available() {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            if let Err(err) = run_cleanup(&pool).await {
                tracing::error!(error = %err, "清理家庭日历数据失败");
            }
        }
    });
}

/// 删除账号前调用（同一事务，须早于 `inventory::handle_user_deleted`，两边加锁顺序才一致）：
/// 留下当时的名称并标为已退出，相关家庭的序号加一；之后 `user_id` 由外键置空。
pub async fn handle_user_deleted(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
) -> Result<(), sqlx::Error> {
    let spaces = boards_of(tx, user_id).await?;
    if spaces.is_empty() {
        return Ok(());
    }
    let (username, nickname): (String, String) =
        sqlx::query_as("SELECT username, nickname FROM users WHERE id = ?")
            .bind(user_id)
            .fetch_one(&mut **tx)
            .await?;
    let name = member_name(&nickname, &username);
    for space_id in spaces {
        let seq: Option<i64> =
            sqlx::query_scalar("SELECT seq FROM family_boards WHERE space_id = ? FOR UPDATE")
                .bind(&space_id)
                .fetch_optional(&mut **tx)
                .await?;
        let Some(seq) = seq.map(|seq| seq + 1) else {
            continue;
        };
        sqlx::query(
            "UPDATE family_people SET name = ?, left_at = COALESCE(left_at, ?), seq = ?
             WHERE space_id = ? AND user_id = ?",
        )
        .bind(&name)
        .bind(now_utc())
        .bind(seq)
        .bind(&space_id)
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
        sqlx::query("UPDATE family_boards SET seq = ? WHERE space_id = ?")
            .bind(seq)
            .bind(&space_id)
            .execute(&mut **tx)
            .await?;
    }
    Ok(())
}
