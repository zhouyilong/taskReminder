const DEVICE_ID_KEY = "taskReminderAdmin.deviceId";

/** 后台登录的设备 ID：`web-console-` 前缀（服务端据此审计后台登录）+ 随机串，持久保存在本浏览器。 */
export function consoleDeviceId(storage: Pick<Storage, "getItem" | "setItem"> | null = safeLocalStorage()): string {
  const existing = storage?.getItem(DEVICE_ID_KEY);
  if (existing && existing.startsWith("web-console-")) return existing;
  const id = `web-console-${randomHex(16)}`;
  storage?.setItem(DEVICE_ID_KEY, id);
  return id;
}

/** 根据 User-Agent 生成设备名，如 `Web 管理后台 · Chrome / Windows`。 */
export function consoleDeviceName(userAgent: string): string {
  const browser = /Edg\//.test(userAgent)
    ? "Edge"
    : /Firefox\//.test(userAgent)
      ? "Firefox"
      : /Chrome\//.test(userAgent)
        ? "Chrome"
        : /Safari\//.test(userAgent)
          ? "Safari"
          : "浏览器";
  const os = /Windows/.test(userAgent)
    ? "Windows"
    : /Mac OS X|Macintosh/.test(userAgent)
      ? /iPhone|iPad/.test(userAgent)
        ? "iOS"
        : "macOS"
      : /Android/.test(userAgent)
        ? "Android"
        : /Linux/.test(userAgent)
          ? "Linux"
          : "未知系统";
  return `Web 管理后台 · ${browser} / ${os}`;
}

export function randomHex(bytes: number): string {
  const buffer = new Uint8Array(bytes);
  crypto.getRandomValues(buffer);
  return Array.from(buffer, (b) => b.toString(16).padStart(2, "0")).join("");
}

/** 生成随机强密码（不含易混淆字符，与服务端 generate_random_password 字符集一致）。 */
export function generatePassword(length = 16): string {
  const alphabet = "ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz23456789!@#$%^&*";
  const buffer = new Uint32Array(length);
  crypto.getRandomValues(buffer);
  return Array.from(buffer, (n) => alphabet[n % alphabet.length]).join("");
}

export function safeLocalStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export function safeSessionStorage(): Storage | null {
  try {
    return window.sessionStorage;
  } catch {
    return null;
  }
}
