import { describe, expect, it } from "vitest";
import { caretIndexAt, exceedsDragThreshold } from "./stickyTitleDrag";

// 每个 UTF-16 码元按 10px 计宽，便于手算边界。
const measure = (prefix: string) => prefix.length * 10;

describe("exceedsDragThreshold", () => {
  it("小幅抖动不算拖动", () => {
    expect(exceedsDragThreshold(2, 2)).toBe(false);
    expect(exceedsDragThreshold(0, 3)).toBe(false);
  });

  it("任一方向移动达到阈值即开始拖动", () => {
    expect(exceedsDragThreshold(4, 0)).toBe(true);
    expect(exceedsDragThreshold(-3, -3)).toBe(true);
  });
});

describe("caretIndexAt", () => {
  it("落在字符左半边时光标放在该字符前", () => {
    expect(caretIndexAt("读书笔记", 14, measure)).toBe(1);
  });

  it("落在字符右半边时光标放在该字符后", () => {
    expect(caretIndexAt("读书笔记", 16, measure)).toBe(2);
  });

  it("越过两端时夹到首尾", () => {
    expect(caretIndexAt("读书笔记", -5, measure)).toBe(0);
    expect(caretIndexAt("读书笔记", 400, measure)).toBe(4);
    expect(caretIndexAt("", 30, measure)).toBe(0);
  });

  it("代理对字符不会被拆开", () => {
    // "a😀b" 的码元宽度为 10 / 20 / 10。
    expect(caretIndexAt("a😀b", 18, measure)).toBe(1);
    expect(caretIndexAt("a😀b", 22, measure)).toBe(3);
  });
});
