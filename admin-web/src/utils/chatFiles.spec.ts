import { describe, expect, it } from "vitest";
import type { AdminChatFileStats } from "../types";
import { guessKind, pastedName, percentOf, sha256Hex, sizeError, storageSegments } from "./chatFiles";

const stats = (patch: Partial<AdminChatFileStats> = {}): AdminChatFileStats => ({
  totalCount: 10,
  totalBytes: 1000,
  imageCount: 4,
  orphanCount: 2,
  orphanBytes: 100,
  cleanableCount: 1,
  cleanableBytes: 50,
  imageMaxBytes: 10,
  fileMaxBytes: 50,
  ...patch
});

describe("聊天文件统计", () => {
  it("占比保留一位小数，总量为 0 时为 0", () => {
    expect(percentOf(1, 3)).toBe(33.3);
    expect(percentOf(0, 0)).toBe(0);
    expect(percentOf(5, 0)).toBe(0);
    expect(percentOf(20, 10)).toBe(100);
  });

  it("按图片与其他文件拆分占用", () => {
    const [image, file] = storageSegments(stats({ imageBytes: 250 }));
    expect(image).toMatchObject({ key: "image", count: 4, bytes: 250, percent: 25 });
    expect(file).toMatchObject({ key: "file", count: 6, bytes: 750, percent: 75 });
  });

  it("旧服务端没有图片占用时全部算作其他文件", () => {
    const [image, file] = storageSegments(stats());
    expect(image.bytes).toBe(0);
    expect(file.percent).toBe(100);
    expect(storageSegments(null)).toEqual([]);
  });
});

describe("聊天发送图片与文件", () => {
  it("只把服务端认的图片类型当图片", () => {
    expect(guessKind({ type: "image/png" })).toBe("image");
    expect(guessKind({ type: "IMAGE/JPEG" })).toBe("image");
    expect(guessKind({ type: "image/svg+xml" })).toBe("file");
    expect(guessKind({ type: "" })).toBe("file");
  });

  it("按类型校验大小上限", () => {
    const limits = { imageMaxBytes: 100, fileMaxBytes: 1000 };
    expect(sizeError({ name: "a.png", size: 101, type: "image/png" }, limits)).toContain("图片大小上限");
    expect(sizeError({ name: "a.zip", size: 101, type: "application/zip" }, limits)).toBeNull();
    expect(sizeError({ name: "a.zip", size: 1001, type: "" }, limits)).toContain("文件大小上限");
    expect(sizeError({ name: "空.txt", size: 0, type: "" }, limits)).toContain("空文件");
    expect(sizeError({ name: "a.png", size: 5000, type: "image/png" }, null)).toBeNull();
  });

  it("粘贴的截图按时间命名", () => {
    expect(pastedName("image/jpeg", new Date(2026, 11, 9, 8, 5, 3))).toBe("截图-20261209-080503.jpg");
    expect(pastedName("", new Date(2026, 0, 1, 0, 0, 0))).toBe("截图-20260101-000000.png");
  });

  it("计算 SHA-256", async () => {
    expect(await sha256Hex(new Blob(["abc"]))).toBe("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
  });
});
