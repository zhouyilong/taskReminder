//! 后台权限点与角色规则（v3.1.0）。
//!
//! 权限点固定在代码中，角色只是权限点的组合：
//! - `admin`（系统角色）恒拥有全部权限点；`user`（系统角色）没有任何后台权限；
//! - 自定义角色的权限集合经 [`normalize_permissions`] 过滤未知值并补齐依赖。

use serde::{Deserialize, Serialize};

use crate::kinds::UserRole;

pub const CONSOLE_ACCESS: &str = "console.access";
pub const USERS_VIEW: &str = "users.view";
pub const USERS_MANAGE: &str = "users.manage";
pub const USERS_DELETE: &str = "users.delete";
pub const ROLES_MANAGE: &str = "roles.manage";
pub const SESSIONS_MANAGE: &str = "sessions.manage";
pub const DATA_VIEW: &str = "data.view";
pub const DATA_EDIT: &str = "data.edit";
pub const DATA_EXPORT: &str = "data.export";
pub const RELEASES_MANAGE: &str = "releases.manage";
pub const AUDIT_VIEW: &str = "audit.view";
/// v3.2.6：查看与清理聊天图片 / 文件。
pub const CHAT_FILES_MANAGE: &str = "chat_files.manage";
/// v3.2.8：工作台子应用的上架、下架与展示信息。
pub const WORKBENCH_MANAGE: &str = "workbench.manage";

/// 系统角色 key：超级管理员。
pub const ADMIN_ROLE: &str = "admin";
/// 系统角色 key：普通用户。
pub const USER_ROLE: &str = "user";

/// 权限点定义（用于后台角色编辑界面展示）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PermissionDef {
    pub key: &'static str,
    pub name: &'static str,
    pub group: &'static str,
    pub description: &'static str,
    /// 持有本权限时自动具备的其他权限。
    pub implies: &'static [&'static str],
}

/// 全部权限点（顺序即展示顺序）。
pub const ALL_PERMISSIONS: &[PermissionDef] = &[
    PermissionDef {
        key: CONSOLE_ACCESS,
        name: "登录后台",
        group: "系统",
        description: "进入 Web 管理后台并查看概览",
        implies: &[],
    },
    PermissionDef {
        key: USERS_VIEW,
        name: "查看账号",
        group: "账号",
        description: "查看账号列表、详情与数据条数",
        implies: &[CONSOLE_ACCESS],
    },
    PermissionDef {
        key: USERS_MANAGE,
        name: "管理账号",
        group: "账号",
        description: "新建账号、修改昵称、启用/禁用、重置密码、分配角色",
        implies: &[CONSOLE_ACCESS, USERS_VIEW],
    },
    PermissionDef {
        key: USERS_DELETE,
        name: "删除账号",
        group: "账号",
        description: "删除账号及其全部业务数据",
        implies: &[CONSOLE_ACCESS, USERS_VIEW],
    },
    PermissionDef {
        key: ROLES_MANAGE,
        name: "管理角色",
        group: "账号",
        description: "新建、编辑、删除自定义角色",
        implies: &[CONSOLE_ACCESS, USERS_VIEW],
    },
    PermissionDef {
        key: SESSIONS_MANAGE,
        name: "管理登录设备",
        group: "账号",
        description: "查看账号的登录设备并强制下线",
        implies: &[CONSOLE_ACCESS, USERS_VIEW],
    },
    PermissionDef {
        key: DATA_VIEW,
        name: "查看业务数据",
        group: "数据",
        description: "查看账号的待办与便签、循环提醒、提醒记录与回收站",
        implies: &[CONSOLE_ACCESS, USERS_VIEW],
    },
    PermissionDef {
        key: DATA_EDIT,
        name: "维护业务数据",
        group: "数据",
        description: "编辑、完成、删除到回收站、恢复与永久删除业务数据",
        implies: &[CONSOLE_ACCESS, USERS_VIEW, DATA_VIEW],
    },
    PermissionDef {
        key: DATA_EXPORT,
        name: "导出业务数据",
        group: "数据",
        description: "导出账号的全部业务数据（JSON）",
        implies: &[CONSOLE_ACCESS, USERS_VIEW, DATA_VIEW],
    },
    PermissionDef {
        key: RELEASES_MANAGE,
        name: "管理更新包",
        group: "系统",
        description: "上传、编辑说明、上下架与删除客户端更新包",
        implies: &[CONSOLE_ACCESS],
    },
    PermissionDef {
        key: CHAT_FILES_MANAGE,
        name: "管理聊天文件",
        group: "系统",
        description: "查看、下载、删除与清理聊天中的图片和文件",
        implies: &[CONSOLE_ACCESS],
    },
    PermissionDef {
        key: WORKBENCH_MANAGE,
        name: "管理工作台应用",
        group: "系统",
        description: "上架、下架工作台子应用，修改名称、分类、图标与排序",
        implies: &[CONSOLE_ACCESS],
    },
    PermissionDef {
        key: AUDIT_VIEW,
        name: "查看审计日志",
        group: "系统",
        description: "查询后台操作审计日志",
        implies: &[CONSOLE_ACCESS],
    },
];

pub fn find_permission(key: &str) -> Option<&'static PermissionDef> {
    ALL_PERMISSIONS.iter().find(|def| def.key == key)
}

/// 全部权限点 key（`admin` 角色的权限集合）。
pub fn all_permission_keys() -> Vec<String> {
    ALL_PERMISSIONS
        .iter()
        .map(|def| def.key.to_string())
        .collect()
}

/// 规范化权限集合：丢弃未知权限点、补齐依赖、去重，并按 [`ALL_PERMISSIONS`] 顺序排列。
pub fn normalize_permissions<I, S>(perms: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut selected = vec![false; ALL_PERMISSIONS.len()];
    for perm in perms {
        let key = perm.as_ref().trim();
        if let Some(def) = find_permission(key) {
            mark(&mut selected, def.key);
            for implied in def.implies {
                mark(&mut selected, implied);
            }
        }
    }
    ALL_PERMISSIONS
        .iter()
        .zip(selected)
        .filter(|(_, on)| *on)
        .map(|(def, _)| def.key.to_string())
        .collect()
}

fn mark(selected: &mut [bool], key: &str) {
    if let Some(idx) = ALL_PERMISSIONS.iter().position(|def| def.key == key) {
        selected[idx] = true;
    }
}

/// `subset` 中的每个权限点都在 `superset` 中。
pub fn is_subset(subset: &[String], superset: &[String]) -> bool {
    subset.iter().all(|perm| superset.contains(perm))
}

/// 角色 key 对应的有效权限集合：`admin` 恒为全部权限，`user` 为空，其他按存储值规范化。
pub fn effective_permissions(role_key: &str, stored: &[String]) -> Vec<String> {
    match role_key {
        ADMIN_ROLE => all_permission_keys(),
        USER_ROLE => Vec::new(),
        _ => normalize_permissions(stored),
    }
}

pub fn is_system_role(key: &str) -> bool {
    matches!(key, ADMIN_ROLE | USER_ROLE)
}

/// 旧版两级角色字段映射：仅 `admin` 输出 `admin`，其余一律视为 `user`（保证旧客户端可解析）。
pub fn legacy_role(role_key: &str) -> UserRole {
    if role_key == ADMIN_ROLE {
        UserRole::Admin
    } else {
        UserRole::User
    }
}

/// 校验自定义角色 key：`[a-z][a-z0-9_-]{1,31}`。
pub fn validate_role_key(key: &str) -> Result<String, &'static str> {
    let key = key.trim();
    let mut chars = key.chars();
    let valid_first = chars.next().is_some_and(|c| c.is_ascii_lowercase());
    let valid_rest =
        chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-');
    if !(2..=32).contains(&key.len()) || !valid_first || !valid_rest {
        return Err("角色标识需为 2 到 32 位小写字母、数字、下划线或连字符，且以字母开头");
    }
    Ok(key.to_string())
}

/// 权限点信息（`GET /admin/permissions`）。
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionInfo {
    pub key: String,
    pub name: String,
    pub group: String,
    pub description: String,
    pub implies: Vec<String>,
}

impl From<&PermissionDef> for PermissionInfo {
    fn from(def: &PermissionDef) -> Self {
        Self {
            key: def.key.to_string(),
            name: def.name.to_string(),
            group: def.group.to_string(),
            description: def.description.to_string(),
            implies: def.implies.iter().map(|s| s.to_string()).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_expands_implications_and_drops_unknown() {
        let perms = normalize_permissions(["data.edit", "bogus", "data.edit"]);
        assert_eq!(
            perms,
            vec![CONSOLE_ACCESS, USERS_VIEW, DATA_VIEW, DATA_EDIT]
        );
    }

    #[test]
    fn implies_only_reference_known_permissions() {
        for def in ALL_PERMISSIONS {
            for implied in def.implies {
                assert!(
                    find_permission(implied).is_some(),
                    "{} -> {}",
                    def.key,
                    implied
                );
            }
        }
    }

    #[test]
    fn admin_has_everything_user_nothing() {
        assert_eq!(
            effective_permissions(ADMIN_ROLE, &[]).len(),
            ALL_PERMISSIONS.len()
        );
        assert!(effective_permissions(USER_ROLE, &[DATA_VIEW.to_string()]).is_empty());
        assert_eq!(legacy_role("operator"), UserRole::User);
        assert_eq!(legacy_role("admin"), UserRole::Admin);
    }

    #[test]
    fn subset_and_role_key_rules() {
        let a = normalize_permissions([DATA_VIEW]);
        let b = normalize_permissions([DATA_EDIT]);
        assert!(is_subset(&a, &b));
        assert!(!is_subset(&b, &a));
        assert!(validate_role_key("operator").is_ok());
        assert!(validate_role_key("data_ops-2").is_ok());
        assert!(validate_role_key("Ops").is_err());
        assert!(validate_role_key("1ops").is_err());
        assert!(validate_role_key("o").is_err());
    }
}
