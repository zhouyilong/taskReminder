import { PERM } from "./utils/permissions";

export interface NavItem {
  name: string;
  label: string;
  icon: string;
  permission: string;
}

/** 侧边菜单（按权限点过滤显示；路由守卫同样按 permission 拦截）。 */
export const NAV_ITEMS: NavItem[] = [
  { name: "overview", label: "概览", icon: "overview", permission: PERM.consoleAccess },
  { name: "users", label: "账号管理", icon: "users", permission: PERM.usersView },
  { name: "roles", label: "角色管理", icon: "roles", permission: PERM.usersView },
  { name: "data", label: "数据维护", icon: "data", permission: PERM.dataView },
  { name: "releases", label: "更新包", icon: "releases", permission: PERM.releasesManage },
  { name: "chat-files", label: "聊天文件", icon: "files", permission: PERM.chatFilesManage },
  { name: "workbench", label: "工作台应用", icon: "apps", permission: PERM.workbenchManage },
  { name: "audit", label: "审计日志", icon: "audit", permission: PERM.auditView },
  { name: "chat", label: "在线聊天", icon: "chat", permission: PERM.consoleAccess }
];
