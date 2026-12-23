import { describe, expect, it } from "vitest";
import { activeDownloads, downloadPercent, downloadPhase, downloadText, findDownload, latestDownload, type DownloadEntry } from "./chatDownloads";

const MB = 1024 * 1024;
const entry = (patch: Partial<DownloadEntry> = {}): DownloadEntry => ({
  id: "d1",
  sha256: "a",
  name: "方案.zip",
  total: 48 * MB,
  received: 0,
  cancelling: false,
  ...patch
});

describe("下载进度", () => {
  it("百分比向下取整且不超过 100", () => {
    expect(downloadPercent(entry())).toBe(0);
    expect(downloadPercent(entry({ received: 12 * MB }))).toBe(25);
    expect(downloadPercent(entry({ received: 48 * MB - 1 }))).toBe(99);
    expect(downloadPercent(entry({ received: 60 * MB }))).toBe(100);
    expect(downloadPercent(entry({ received: 5, total: 0 }))).toBe(0);
    expect(downloadPercent(entry({ received: null }))).toBe(0);
  });

  it("阶段：等待、下载、写入、取消", () => {
    expect(downloadPhase(entry({ received: null }))).toBe("waiting");
    expect(downloadPhase(entry())).toBe("downloading");
    expect(downloadPhase(entry({ received: 48 * MB }))).toBe("writing");
    expect(downloadPhase(entry({ received: 1, cancelling: true }))).toBe("cancelling");
  });

  it("文案", () => {
    expect(downloadText(entry({ received: 12 * MB }))).toMatch(/^12.* \/ 48.* · 25%$/);
    expect(downloadText(entry({ received: 48 * MB }))).toBe("正在写入…");
    expect(downloadText(entry({ received: null }))).toBe("");
  });

  it("多个下载：只算已经开始的，显示最近一个", () => {
    const list = [entry(), entry({ id: "d2", sha256: "b" }), entry({ id: "d3", sha256: "c", received: null })];
    expect(activeDownloads(list)).toHaveLength(2);
    expect(latestDownload(list)?.id).toBe("d2");
    expect(latestDownload([])).toBeNull();
    // 还在选保存位置的也算“正在处理”，避免重复打开对话框。
    expect(findDownload(list, "c")?.id).toBe("d3");
    expect(findDownload(list, "x")).toBeNull();
  });
});
