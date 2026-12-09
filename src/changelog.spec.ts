import { describe, expect, it } from "vitest";
import { buildChangelog, compareVersions, loadChangelog, shouldHighlightChangelog, stripTitle } from "./changelog";

describe("更新日志", () => {
  it("按版本号从新到旧排列，并去掉首行标题", () => {
    const entries = buildChangelog({
      "../docs/release-notes/v3.2.9.md": "# 任务提醒 v3.2.9\n\n## 修复\n- a",
      "../docs/release-notes/v3.2.10.md": "## 新功能\n- b",
      "../docs/release-notes/v2.0.1.md": "- c",
      "../docs/release-notes/README.md": "忽略"
    });
    expect(entries.map(item => item.version)).toEqual(["3.2.10", "3.2.9", "2.0.1"]);
    expect(entries[1].notes).toBe("## 修复\n- a");
  });

  it("版本号比较按数字而不是字符串", () => {
    expect(compareVersions("3.2.10", "3.2.9")).toBeGreaterThan(0);
    expect(compareVersions("3.2.4", "3.2.4")).toBe(0);
    expect(compareVersions("2.9.9", "3.0.0")).toBeLessThan(0);
  });

  it("只去掉开头的一级标题", () => {
    expect(stripTitle("# 标题\n\n> 提示\n\n# 另一个")).toBe("> 提示\n\n# 另一个");
    expect(stripTitle("## 二级\n- a")).toBe("## 二级\n- a");
  });

  it("只在升级后、本版本有说明时提示", () => {
    const entries = [{ version: "3.2.4", notes: "x" }];
    expect(shouldHighlightChangelog("3.2.3", "3.2.4", entries)).toBe(true);
    expect(shouldHighlightChangelog(null, "3.2.4", entries)).toBe(false);
    expect(shouldHighlightChangelog("3.2.4", "3.2.4", entries)).toBe(false);
    expect(shouldHighlightChangelog("3.2.3", "3.2.5", entries)).toBe(false);
  });

  it("打包进来的发布说明包含当前及历史版本", () => {
    const versions = loadChangelog().map(item => item.version);
    expect(versions).toContain("3.2.3");
    expect(versions).toContain("2.0.1");
    expect(compareVersions(versions[0], versions[versions.length - 1])).toBeGreaterThan(0);
  });
});
