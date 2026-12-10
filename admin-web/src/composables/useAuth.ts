import { computed, ref } from "vue";
import { authApi } from "../api/endpoints";
import { ApiError, installAuthBridge } from "../api/client";
import type { AuthTokenResponse, UserInfo } from "../types";
import { consoleDeviceId, consoleDeviceName, safeSessionStorage } from "../utils/device";
import { PERM } from "../utils/permissions";

// 访问令牌只存内存；刷新令牌存 sessionStorage（关闭标签页即需重新登录）。
const REFRESH_KEY = "taskReminderAdmin.refreshToken";

const accessToken = ref<string | null>(null);
const user = ref<UserInfo | null>(null);
let refreshTimer: ReturnType<typeof setTimeout> | null = null;
let refreshing: Promise<boolean> | null = null;
let unauthorizedHandler: (() => void) | null = null;

function storedRefreshToken(): string | null {
  return safeSessionStorage()?.getItem(REFRESH_KEY) ?? null;
}

function storeRefreshToken(token: string | null) {
  const storage = safeSessionStorage();
  if (!storage) return;
  if (token) storage.setItem(REFRESH_KEY, token);
  else storage.removeItem(REFRESH_KEY);
}

function clearSession() {
  accessToken.value = null;
  user.value = null;
  storeRefreshToken(null);
  if (refreshTimer) clearTimeout(refreshTimer);
  refreshTimer = null;
}

function applyTokens(response: AuthTokenResponse) {
  accessToken.value = response.accessToken;
  user.value = response.user;
  storeRefreshToken(response.refreshToken);
  if (refreshTimer) clearTimeout(refreshTimer);
  // 过期前 60 秒自动续期
  const delay = Math.max(30, response.expiresInSeconds - 60) * 1000;
  refreshTimer = setTimeout(() => void refreshSession(), delay);
}

async function refreshSession(): Promise<boolean> {
  if (refreshing) return refreshing;
  const token = storedRefreshToken();
  if (!token) return false;
  refreshing = (async () => {
    try {
      applyTokens(await authApi.refresh(token));
      return true;
    } catch (error) {
      if (error instanceof ApiError && (error.status === 401 || error.status === 403)) {
        clearSession();
      }
      return false;
    } finally {
      refreshing = null;
    }
  })();
  return refreshing;
}

installAuthBridge({
  token: () => accessToken.value,
  refresh: refreshSession,
  onUnauthorized: () => {
    clearSession();
    unauthorizedHandler?.();
  }
});

export class NoConsoleAccessError extends Error {
  constructor() {
    super("当前账号没有后台访问权限");
  }
}

export function useAuth() {
  const permissions = computed(() => new Set(user.value?.permissions ?? []));
  const loggedIn = computed(() => Boolean(accessToken.value && user.value));

  function can(permission: string) {
    return permissions.value.has(permission);
  }

  async function login(username: string, password: string) {
    const response = await authApi.login(
      username.trim(),
      password,
      consoleDeviceId(),
      consoleDeviceName(navigator.userAgent)
    );
    await loginWithTokens(response);
  }

  /** 已拿到令牌（密码登录或扫码登录，v3.2.7）：没有后台权限时吊销会话并报错。 */
  async function loginWithTokens(response: AuthTokenResponse) {
    if (!response.user.permissions.includes(PERM.consoleAccess)) {
      // 没有后台权限：立即吊销刚建立的会话
      accessToken.value = response.accessToken;
      try {
        await authApi.logout(response.refreshToken);
      } catch {
        // ignore
      }
      clearSession();
      throw new NoConsoleAccessError();
    }
    applyTokens(response);
  }

  async function logout() {
    const token = storedRefreshToken();
    try {
      if (accessToken.value) await authApi.logout(token);
    } catch {
      // 会话可能已失效，忽略
    }
    clearSession();
  }

  /** 页面刷新后用 sessionStorage 中的刷新令牌恢复登录。 */
  async function restore(): Promise<boolean> {
    if (loggedIn.value) return true;
    const ok = await refreshSession();
    if (ok && !can(PERM.consoleAccess)) {
      await logout();
      return false;
    }
    return ok;
  }

  async function reloadUser() {
    user.value = await authApi.me();
  }

  function setUser(next: UserInfo) {
    user.value = next;
  }

  function onUnauthorized(handler: () => void) {
    unauthorizedHandler = handler;
  }

  return {
    user,
    loggedIn,
    accessToken,
    can,
    login,
    loginWithTokens,
    logout,
    restore,
    reloadUser,
    setUser,
    onUnauthorized
  };
}
