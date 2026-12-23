// 合并刷新请求（v3.2.26）：短时间内的多次通知合成一次，执行期间又来的等结束后再补一次，不并发。

export interface RefreshQueue {
  /** 要刷新的 ID；`null` 为全部。 */
  push: (id: string | null) => void;
  /** 不等待，立即刷新全部。 */
  now: () => void;
  stop: () => void;
}

export const createRefreshQueue = (run: (ids?: string[]) => Promise<void>, delay = 2000): RefreshQueue => {
  let pending: Set<string> | "all" | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let running = false;
  let stopped = false;

  const schedule = () => {
    clearTimeout(timer);
    timer = setTimeout(() => void flush(), delay);
  };
  const flush = async () => {
    if (stopped || running || pending === null) return;
    const ids = pending === "all" ? undefined : [...pending];
    pending = null;
    running = true;
    try {
      await run(ids);
    } finally {
      running = false;
      if (pending !== null && !stopped) schedule();
    }
  };

  return {
    push: id => {
      if (stopped) return;
      if (id === null || pending === "all") pending = "all";
      else pending = (pending ?? new Set<string>()).add(id);
      schedule();
    },
    now: () => {
      if (stopped) return;
      pending = "all";
      clearTimeout(timer);
      void flush();
    },
    stop: () => {
      stopped = true;
      clearTimeout(timer);
    }
  };
};
