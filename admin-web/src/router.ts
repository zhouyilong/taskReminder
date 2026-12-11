import { createRouter, createWebHashHistory, type RouteRecordRaw } from "vue-router";
import { useAuth } from "./composables/useAuth";
import { PERM } from "./utils/permissions";

declare module "vue-router" {
  interface RouteMeta {
    public?: boolean;
    permission?: string;
    title?: string;
  }
}

const routes: RouteRecordRaw[] = [
  { path: "/login", name: "login", component: () => import("./views/LoginView.vue"), meta: { public: true, title: "登录" } },
  {
    path: "/change-password",
    name: "change-password",
    component: () => import("./views/ChangePasswordView.vue"),
    meta: { title: "修改密码" }
  },
  { path: "/", name: "overview", component: () => import("./views/OverviewView.vue"), meta: { permission: PERM.consoleAccess, title: "概览" } },
  { path: "/users", name: "users", component: () => import("./views/UsersView.vue"), meta: { permission: PERM.usersView, title: "账号管理" } },
  {
    path: "/users/:id",
    name: "user-detail",
    component: () => import("./views/UserDetailView.vue"),
    meta: { permission: PERM.usersView, title: "账号详情" }
  },
  { path: "/roles", name: "roles", component: () => import("./views/RolesView.vue"), meta: { permission: PERM.usersView, title: "角色管理" } },
  { path: "/data", name: "data", component: () => import("./views/DataView.vue"), meta: { permission: PERM.dataView, title: "数据维护" } },
  {
    path: "/releases",
    name: "releases",
    component: () => import("./views/ReleasesView.vue"),
    meta: { permission: PERM.releasesManage, title: "更新包" }
  },
  { path: "/chat", name: "chat", component: () => import("./views/ChatView.vue"), meta: { permission: PERM.consoleAccess, title: "在线聊天" } },
  {
    path: "/chat-files",
    name: "chat-files",
    component: () => import("./views/ChatFilesView.vue"),
    meta: { permission: PERM.chatFilesManage, title: "聊天文件" }
  },
  {
    path: "/workbench",
    name: "workbench",
    component: () => import("./views/WorkbenchAppsView.vue"),
    meta: { permission: PERM.workbenchManage, title: "工作台应用" }
  },
  { path: "/audit", name: "audit", component: () => import("./views/AuditView.vue"), meta: { permission: PERM.auditView, title: "审计日志" } },
  { path: "/profile", name: "profile", component: () => import("./views/ProfileView.vue"), meta: { title: "个人中心" } },
  { path: "/:pathMatch(.*)*", redirect: "/" }
];

export const router = createRouter({
  history: createWebHashHistory(),
  routes
});

router.beforeEach(async (to) => {
  const auth = useAuth();
  if (to.meta.public) {
    if (to.name === "login" && (await auth.restore())) return { name: "overview" };
    return true;
  }
  if (!(await auth.restore())) {
    return { name: "login", query: to.fullPath !== "/" ? { redirect: to.fullPath } : {} };
  }
  if (auth.user.value?.mustChangePassword && to.name !== "change-password") {
    return { name: "change-password" };
  }
  if (to.meta.permission && !auth.can(to.meta.permission)) {
    return to.name === "overview" ? { name: "profile" } : { name: "overview" };
  }
  return true;
});

router.afterEach((to) => {
  document.title = to.meta.title ? `${to.meta.title} · 任务提醒管理后台` : "任务提醒管理后台";
});
