import type { PermissionInfo } from "../types";

export const PERM = {
  consoleAccess: "console.access",
  usersView: "users.view",
  usersManage: "users.manage",
  usersDelete: "users.delete",
  rolesManage: "roles.manage",
  sessionsManage: "sessions.manage",
  dataView: "data.view",
  dataEdit: "data.edit",
  dataExport: "data.export",
  releasesManage: "releases.manage",
  auditView: "audit.view",
  chatFilesManage: "chat_files.manage",
  workbenchManage: "workbench.manage"
} as const;

/** 补齐依赖：勾选某权限时自动带上它隐含的权限（与服务端 normalize_permissions 一致）。 */
export function expandPermissions(selected: Iterable<string>, defs: PermissionInfo[]): string[] {
  const known = new Map(defs.map((def) => [def.key, def]));
  const result = new Set<string>();
  for (const key of selected) {
    const def = known.get(key);
    if (!def) continue;
    result.add(key);
    def.implies.forEach((implied) => known.has(implied) && result.add(implied));
  }
  return defs.map((def) => def.key).filter((key) => result.has(key));
}

/** 当前选中项中依赖 `key` 的权限（取消勾选 `key` 前需先取消它们）。 */
export function dependentsOf(key: string, selected: Iterable<string>, defs: PermissionInfo[]): string[] {
  const chosen = new Set(selected);
  return defs.filter((def) => chosen.has(def.key) && def.implies.includes(key)).map((def) => def.key);
}

export function isSubset(subset: string[], superset: string[]): boolean {
  const set = new Set(superset);
  return subset.every((key) => set.has(key));
}

export interface PermissionGroup {
  group: string;
  items: PermissionInfo[];
}

export function groupPermissions(defs: PermissionInfo[]): PermissionGroup[] {
  const groups: PermissionGroup[] = [];
  for (const def of defs) {
    let group = groups.find((g) => g.group === def.group);
    if (!group) {
      group = { group: def.group, items: [] };
      groups.push(group);
    }
    group.items.push(def);
  }
  return groups;
}

/** 角色 key 校验（与服务端 validate_role_key 一致）。 */
export function validateRoleKey(key: string): string | null {
  return /^[a-z][a-z0-9_-]{1,31}$/.test(key.trim())
    ? null
    : "角色标识需为 2 到 32 位小写字母、数字、下划线或连字符，且以字母开头";
}
