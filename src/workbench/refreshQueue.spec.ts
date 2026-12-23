import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createRefreshQueue } from "./refreshQueue";

describe("合并刷新请求", () => {
  beforeEach(() => void vi.useFakeTimers());
  afterEach(() => void vi.useRealTimers());

  it("短时间内的多次通知合成一次，有“全部”时只刷新全部", async () => {
    const run = vi.fn(async () => undefined);
    const queue = createRefreshQueue(run, 2000);
    queue.push("a");
    queue.push("b");
    queue.push("a");
    await vi.advanceTimersByTimeAsync(2000);
    expect(run.mock.calls).toEqual([[["a", "b"]]]);
    queue.push("a");
    queue.push(null);
    queue.push("c");
    await vi.advanceTimersByTimeAsync(2000);
    expect(run.mock.calls[1]).toEqual([undefined]);
  });

  it("执行期间又来的，结束后补一次，不并发", async () => {
    let release = () => {};
    const run = vi.fn(() => new Promise<void>(resolve => (release = resolve)));
    const queue = createRefreshQueue(run, 100);
    queue.now();
    queue.push("a");
    await vi.advanceTimersByTimeAsync(500);
    expect(run).toHaveBeenCalledTimes(1);
    release();
    await vi.advanceTimersByTimeAsync(100);
    expect(run).toHaveBeenLastCalledWith(["a"]);
  });

  it("停止后不再执行", async () => {
    const run = vi.fn(async () => undefined);
    const queue = createRefreshQueue(run, 100);
    queue.push("a");
    queue.stop();
    queue.now();
    await vi.advanceTimersByTimeAsync(500);
    expect(run).not.toHaveBeenCalled();
  });
});
