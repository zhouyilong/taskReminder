import { describe, expect, it } from "vitest";
import { EMOJI_CATEGORIES, insertAt, parseRecentEmojis, pushRecentEmoji } from "./emoji";

describe("聊天表情", () => {
  it("每个分类都有表情，且每一项是单个表情", () => {
    for (const category of EMOJI_CATEGORIES) {
      expect(category.emojis.length).toBeGreaterThan(10);
      for (const emoji of category.emojis) expect(emoji.trim()).toBe(emoji);
    }
  });

  it("最近使用：新的放前面、去重、截断", () => {
    expect(pushRecentEmoji(["😀", "👍"], "👍")).toEqual(["👍", "😀"]);
    expect(pushRecentEmoji(["a", "b", "c"], "d", 3)).toEqual(["d", "a", "b"]);
  });

  it("解析本机保存的最近使用列表", () => {
    expect(parseRecentEmojis('["😀",1,""]')).toEqual(["😀"]);
    expect(parseRecentEmojis("坏数据")).toEqual([]);
    expect(parseRecentEmojis(null)).toEqual([]);
  });

  it("插入到光标处并替换选区", () => {
    expect(insertAt("你好", "😀", 1)).toEqual({ text: "你😀好", cursor: 3 });
    expect(insertAt("abcd", "X", 1, 3)).toEqual({ text: "aXd", cursor: 2 });
    expect(insertAt("ab", "X", 99)).toEqual({ text: "abX", cursor: 3 });
  });
});
