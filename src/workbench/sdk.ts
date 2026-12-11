// 子应用可用的公共能力（v3.2.8）：子应用只经这里与外部交互，不直接 invoke 后端命令。
import { api } from "../api";
import { copyText } from "../clipboard";
import { safeStorage } from "../safeStorage";

/** 子应用自己的本机存储：键名带 `workbench:<应用>:` 前缀，不进业务库、不同步、不进备份。 */
export const appStorage = (appKey: string) => {
  const full = (name: string) => `workbench:${appKey}:${name}`;
  return {
    get<T>(name: string, fallback: T): T {
      const raw = safeStorage.getItem(full(name));
      if (raw === null) return fallback;
      try {
        return JSON.parse(raw) as T;
      } catch {
        return fallback;
      }
    },
    set(name: string, value: unknown) {
      safeStorage.setItem(full(name), JSON.stringify(value));
    },
    remove(name: string) {
      safeStorage.removeItem(full(name));
    },
  };
};

export { copyText };

/** 法定工作日标记（工作日计算），见 `api.getWorkdayFlags`。 */
export const workdayFlags = (start: string, days: number) => api.getWorkdayFlags(start, days);

/** 加密安全的 [0, max) 随机整数。 */
export const secureRandomInt = (max: number) => {
  if (max <= 0) return 0;
  const limit = Math.floor(0x1_0000_0000 / max) * max;
  const buffer = new Uint32Array(1);
  for (;;) {
    crypto.getRandomValues(buffer);
    if (buffer[0] < limit) return buffer[0] % max;
  }
};
