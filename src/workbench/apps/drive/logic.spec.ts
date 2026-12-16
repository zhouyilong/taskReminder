import { describe, expect, it } from "vitest";
import {
  childrenOf,
  fileTone,
  folderFileCounts,
  folderPath,
  inBatches,
  nameError,
  searchNodes,
  sortNodes,
  stemLength,
  usageRatio,
  usageText,
  withDescendants
} from "./logic";
import type { DriveNode } from "./types";

const node = (id: string, parentId: string | null, kind: "folder" | "file", extra: Partial<DriveNode> = {}): DriveNode => ({
  id,
  parentId,
  kind,
  name: id,
  size: 0,
  createdByName: "我",
  createdAt: "2026-12-01T00:00:00Z",
  updatedAt: "2026-12-01T00:00:00Z",
  canManage: true,
  ...extra
});

const tree = [
  node("合同", null, "folder"),
  node("2026", "合同", "folder"),
  node("a.pdf", "2026", "file", { size: 30 }),
  node("b10.txt", null, "file", { size: 10, updatedAt: "2026-12-03T00:00:00Z" }),
  node("b2.txt", null, "file", { size: 20, updatedAt: "2026-12-02T00:00:00Z" })
];

describe("微盘目录", () => {
  it("文件夹在前，名称按数字大小排序", () => {
    const roots = childrenOf(tree, null);
    expect(sortNodes(roots, "name").map(n => n.id)).toEqual(["合同", "b2.txt", "b10.txt"]);
    expect(sortNodes(roots, "time").map(n => n.id)).toEqual(["合同", "b10.txt", "b2.txt"]);
    expect(sortNodes(roots, "size").map(n => n.id)).toEqual(["合同", "b2.txt", "b10.txt"]);
  });

  it("路径、下级与文件数", () => {
    expect(folderPath(tree, "2026").map(n => n.id)).toEqual(["合同", "2026"]);
    expect(folderPath(tree, "不存在")).toEqual([]);
    expect([...withDescendants(tree, ["合同"])].sort()).toEqual(["2026", "a.pdf", "合同"]);
    const counts = folderFileCounts(tree);
    expect([counts.get("合同"), counts.get("2026")]).toEqual([1, 1]);
  });

  it("脏数据成环时不会死循环", () => {
    const loop = [node("x", "y", "folder"), node("y", "x", "folder"), node("f", "x", "file")];
    expect(folderPath(loop, "x")).toHaveLength(2);
    expect(folderFileCounts(loop).get("x")).toBe(1);
  });

  it("搜索整个微盘，多个词须同时包含", () => {
    expect(searchNodes(tree, "B TXT").map(n => n.id)).toEqual(["b10.txt", "b2.txt"]);
    expect(searchNodes(tree, " ")).toEqual([]);
  });
});

describe("微盘文案与校验", () => {
  it("用量", () => {
    expect(usageText({ usedBytes: 1536, quotaBytes: 2 * 1024 ** 3 })).toBe("已用 1.5 KB / 2 GB");
    expect(usageText({ usedBytes: 10, quotaBytes: 0 })).toBe("已用 10 B");
    expect(usageRatio({ usedBytes: 3, quotaBytes: 2 })).toBe(1);
  });

  it("名称校验与服务端一致", () => {
    expect(nameError(" 合同 ")).toBe("");
    for (const bad of ["", "..", "a/b", "a:b", "a\nb", "长".repeat(121)]) expect(nameError(bad)).not.toBe("");
  });

  it("重命名只选中主名", () => {
    expect(stemLength({ kind: "file", name: "周报.docx" })).toBe(2);
    expect(stemLength({ kind: "folder", name: "v1.0" })).toBe(4);
  });

  it("文件颜色", () => {
    expect([fileTone("a.PDF"), fileTone("a.png"), fileTone("无扩展名")]).toEqual(["rose", "cyan", "slate"]);
  });

  it("分批执行", async () => {
    const sizes: number[] = [];
    await inBatches(Array.from({ length: 205 }, (_, i) => i), async batch => sizes.push(batch.length));
    expect(sizes).toEqual([100, 100, 5]);
  });
});
