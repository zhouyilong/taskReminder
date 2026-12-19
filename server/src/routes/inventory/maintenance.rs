//! 收纳的定时清理、删除账号时的处理与后台统计。

use std::path::Path;

use chrono::Duration;
use sqlx::{MySql, MySqlPool, Row, Transaction};
use task_reminder_core::inventory::{InventoryStats, UserFamilyInfo, ROLE_OWNER};

use super::now_utc;
use crate::config::ServerConfig;
use crate::routes::chat::files::relpath_for;

/// 未被任何物品引用的照片保留多久（上传后还没保存物品的情况）。
const ORPHAN_FILE_HOURS: i64 = 24;
/// 处理完的邀请保留天数。
const INVITE_RETENTION_DAYS: i64 = 30;

/// 物理删除过期墓碑，并把空间的 `min_seq` 推进到被删墓碑的最大序号。
async fn purge_tombstones(pool: &MySqlPool, trash_days: i64) -> Result<u64, sqlx::Error> {
    let cutoff = now_utc() - Duration::days(trash_days);
    let mut total = 0;
    for table in [
        "inventory_items",
        "inventory_locations",
        "inventory_categories",
        "inventory_purchases",
    ] {
        let mut tx = pool.begin().await?;
        sqlx::query(&format!(
            "UPDATE inventory_spaces s
             INNER JOIN (SELECT space_id, MAX(seq) AS max_seq FROM {table}
                         WHERE deleted_at IS NOT NULL AND deleted_at < ? GROUP BY space_id) x
               ON x.space_id = s.id
             SET s.min_seq = GREATEST(s.min_seq, x.max_seq)"
        ))
        .bind(cutoff)
        .execute(&mut *tx)
        .await?;
        total += sqlx::query(&format!(
            "DELETE FROM {table} WHERE deleted_at IS NOT NULL AND deleted_at < ?"
        ))
        .bind(cutoff)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        tx.commit().await?;
    }
    Ok(total)
}

async fn purge_orphan_files(pool: &MySqlPool, root: &Path) -> Result<u64, sqlx::Error> {
    let cutoff = now_utc() - Duration::hours(ORPHAN_FILE_HOURS);
    let hashes: Vec<String> = sqlx::query_scalar(
        "SELECT f.sha256 FROM inventory_files f
         WHERE f.last_uploaded_at < ?
           AND NOT EXISTS (SELECT 1 FROM inventory_item_files r WHERE r.sha256 = f.sha256)
         LIMIT 2000",
    )
    .bind(cutoff)
    .fetch_all(pool)
    .await?;
    let mut deleted = 0;
    for hash in hashes {
        // 候选列表可能已过期。持有哈希行锁重新核对秒传时间和引用，落盘删除完再放行上传。
        let mut tx = pool.begin().await?;
        let removed = sqlx::query(
            "DELETE FROM inventory_files WHERE sha256 = ? AND last_uploaded_at < ?
               AND NOT EXISTS (SELECT 1 FROM inventory_item_files r WHERE r.sha256 = ?)",
        )
        .bind(&hash)
        .bind(cutoff)
        .bind(&hash)
        .execute(&mut *tx)
        .await?
        .rows_affected();
        if removed == 0 {
            tx.rollback().await?;
            continue;
        }
        let path = root.join(relpath_for(&hash));
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                tracing::warn!(error = %err, "删除收纳照片失败");
                continue;
            }
        }
        tx.commit().await?;
        deleted += removed;
    }
    Ok(deleted)
}

/// 执行一轮清理：过期墓碑、解散的家庭、过期动态与邀请、未引用照片。
pub async fn run_cleanup(pool: &MySqlPool, config: &ServerConfig) -> Result<(), sqlx::Error> {
    let tombstones = purge_tombstones(pool, config.inventory_trash_days).await?;
    let space_cutoff = now_utc() - Duration::days(config.inventory_trash_days);
    let spaces =
        sqlx::query("DELETE FROM inventory_spaces WHERE deleted_at IS NOT NULL AND deleted_at < ?")
            .bind(space_cutoff)
            .execute(pool)
            .await?
            .rows_affected();
    let activity_cutoff = now_utc() - Duration::days(config.inventory_activity_retention_days);
    let activities = sqlx::query("DELETE FROM inventory_activities WHERE created_at < ?")
        .bind(activity_cutoff)
        .execute(pool)
        .await?
        .rows_affected();
    let invite_cutoff = now_utc() - Duration::days(INVITE_RETENTION_DAYS);
    sqlx::query(
        "DELETE FROM inventory_invites WHERE (status <> 'pending' AND handled_at < ?) OR expires_at < ?",
    )
    .bind(invite_cutoff)
    .bind(invite_cutoff)
    .execute(pool)
    .await?;
    let files = purge_orphan_files(pool, &config.inventory_files_storage_dir).await?;
    if tombstones + spaces + activities + files > 0 {
        tracing::info!(
            tombstones,
            spaces,
            activities,
            files,
            "已清理物品管理的过期数据"
        );
    }
    Ok(())
}

/// 每 6 小时清理一次（服务启动时立即执行一次）。
pub fn spawn_cleanup_task(pool: MySqlPool, config: ServerConfig) {
    if !config.inventory_enabled {
        return;
    }
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(6 * 60 * 60));
        loop {
            interval.tick().await;
            if let Err(err) = run_cleanup(&pool, &config).await {
                tracing::error!(error = %err, "清理物品管理数据失败");
            }
        }
    });
}

/// 删除账号前调用（同一事务）：删除个人空间；他管理的家庭转给最早加入的成员，没有成员则解散。
pub async fn handle_user_deleted(
    tx: &mut Transaction<'_, MySql>,
    user_id: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM inventory_spaces WHERE personal_owner = ?")
        .bind(user_id)
        .execute(&mut **tx)
        .await?;
    let owned: Vec<String> = sqlx::query_scalar(
        "SELECT id FROM inventory_spaces WHERE kind = 'family' AND owner_id = ? AND deleted_at IS NULL",
    )
    .bind(user_id)
    .fetch_all(&mut **tx)
    .await?;
    for space_id in owned {
        let successor: Option<String> = sqlx::query_scalar(
            "SELECT user_id FROM inventory_members WHERE space_id = ? AND user_id <> ?
             ORDER BY joined_at, user_id LIMIT 1",
        )
        .bind(&space_id)
        .bind(user_id)
        .fetch_optional(&mut **tx)
        .await?;
        match successor {
            Some(next) => {
                sqlx::query(
                    "UPDATE inventory_members SET role = ? WHERE space_id = ? AND user_id = ?",
                )
                .bind(ROLE_OWNER)
                .bind(&space_id)
                .bind(&next)
                .execute(&mut **tx)
                .await?;
                sqlx::query("UPDATE inventory_spaces SET owner_id = ?, seq = seq + 1 WHERE id = ?")
                    .bind(&next)
                    .bind(&space_id)
                    .execute(&mut **tx)
                    .await?;
            }
            None => {
                sqlx::query("UPDATE inventory_spaces SET deleted_at = ? WHERE id = ?")
                    .bind(now_utc())
                    .bind(&space_id)
                    .execute(&mut **tx)
                    .await?;
            }
        }
    }
    Ok(())
}

/// 后台概览：空间、物品与照片占用。
pub async fn admin_stats(pool: &MySqlPool) -> Result<InventoryStats, sqlx::Error> {
    let row = sqlx::query(
        "SELECT
           (SELECT COUNT(*) FROM inventory_spaces WHERE kind = 'personal' AND deleted_at IS NULL) AS personal_spaces,
           (SELECT COUNT(*) FROM inventory_spaces WHERE kind = 'family' AND deleted_at IS NULL) AS family_spaces,
           (SELECT COUNT(*) FROM inventory_items i INNER JOIN inventory_spaces s ON s.id = i.space_id
             WHERE i.deleted_at IS NULL AND s.deleted_at IS NULL) AS items,
           (SELECT COUNT(*) FROM inventory_files) AS photo_files,
           (SELECT CAST(COALESCE(SUM(size), 0) AS SIGNED) FROM inventory_files) AS photo_bytes",
    )
    .fetch_one(pool)
    .await?;
    Ok(InventoryStats {
        personal_spaces: row.try_get("personal_spaces")?,
        family_spaces: row.try_get("family_spaces")?,
        items: row.try_get("items")?,
        photo_files: row.try_get("photo_files")?,
        photo_bytes: row.try_get("photo_bytes")?,
    })
}

/// 账号所在的家庭（后台账号详情）。
pub async fn user_families(
    pool: &MySqlPool,
    user_id: &str,
) -> Result<Vec<UserFamilyInfo>, sqlx::Error> {
    let rows = sqlx::query(
        "SELECT s.id, s.name, m.role,
                (SELECT COUNT(*) FROM inventory_members x WHERE x.space_id = s.id) AS member_count
         FROM inventory_members m
         INNER JOIN inventory_spaces s ON s.id = m.space_id
         WHERE m.user_id = ? AND s.kind = 'family' AND s.deleted_at IS NULL
         ORDER BY m.joined_at",
    )
    .bind(user_id)
    .fetch_all(pool)
    .await?;
    rows.iter()
        .map(|row| {
            Ok(UserFamilyInfo {
                space_id: row.try_get("id")?,
                name: row.try_get("name")?,
                role: row.try_get("role")?,
                member_count: row.try_get("member_count")?,
            })
        })
        .collect()
}
