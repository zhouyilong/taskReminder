import { describe, expect, it } from "vitest";
import { groupNames, parseNames, pickNames, shuffle } from "./logic";

// 确定性的“随机”：总是取最后一个位置，洗牌结果为原顺序。
const keep = (max: number) => max - 1;

describe("随机抽签", () => {
  it("解析名单", () => {
    expect(parseNames("张三\n李四，王五、张三; 赵六\n\n")).toEqual(["张三", "李四", "王五", "赵六"]);
  });

  it("抽取与分组", () => {
    const names = ["a", "b", "c", "d", "e"];
    expect(shuffle(names, keep)).toEqual(names);
    expect(shuffle(names, () => 0)).toHaveLength(5);
    expect(new Set(shuffle(names, () => 0))).toEqual(new Set(names));
    expect(pickNames(names, 2, keep)).toEqual(["a", "b"]);
    expect(pickNames(names, 9, keep)).toHaveLength(5);
    expect(groupNames(names, 2, keep)).toEqual([["a", "c", "e"], ["b", "d"]]);
    expect(groupNames(names, 9, keep)).toHaveLength(5);
    expect(groupNames([], 3, keep)).toEqual([[]]);
  });
});
