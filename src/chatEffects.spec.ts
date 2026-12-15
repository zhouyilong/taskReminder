import { describe, expect, it } from "vitest";
import { createFlake, flakeCount, snowLevel, snowOpacity, stepFlake } from "./chatEffects";

describe("下雪特效", () => {
  it.each([
    ["外面下雪了", 2],
    ["下雪", 2],
    ["今年第一场初雪", 2],
    ["Let it snow", 2],
    ["⛄", 2],
    ["下大雪啦！", 3],
    ["外面下着好大雪", 3],
    ["雪下得好大", 3],
    ["暴雪预警", 3],
    ["飘了点小雪", 0],
    ["下小雪了", 1],
    ["飘雪花了", 1],
    ["昨天没下雪", 0],
    ["今天不会下大雪吧", 0],
    ["没下雪，不过明天要下雪", 2],
    ["snowflake id 重复了", 0],
    ["雪碧两瓶", 0],
    ["", 0]
  ])("%s → %i", (text, level) => {
    expect(snowLevel(text)).toBe(level);
  });

  it("很长的文字多半是粘贴的资料，不触发", () => {
    expect(snowLevel(`下雪${"字".repeat(200)}`)).toBe(0);
  });

  it("雪越大雪花越多，画面再大也有上限", () => {
    expect(flakeCount(3, 600, 500)).toBeGreaterThan(flakeCount(1, 600, 500));
    expect(flakeCount(3, 4000, 3000)).toBe(420);
  });

  it("落出底部后从顶部重新落下", () => {
    const flake = createFlake(2, 400, 299, () => 0.5);
    stepFlake(flake, 1, 400, 300, () => 0.25);
    expect(flake.y).toBeLessThan(0);
    expect(flake.x).toBe(100);
  });

  it("开头淡入、结尾淡出", () => {
    expect(snowOpacity(0, 9000)).toBe(0);
    expect(snowOpacity(4000, 9000)).toBe(1);
    expect(snowOpacity(9000, 9000)).toBe(0);
  });
});
