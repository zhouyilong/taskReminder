import { describe, expect, it } from "vitest";
import { NAV_FOOTER, NAV_GROUPS, TAB_KEYS, groupForTab, isGroupFolded, parseCollapsedGroups } from "./navigation";

describe("侧边栏分组", () => {
  it("每个页签恰好出现一次", () => {
    const all = [...NAV_GROUPS.flatMap(group => group.tabs), ...NAV_FOOTER];
    expect([...all].sort()).toEqual([...TAB_KEYS].sort());
  });

  it("按页签找到所在组，底部固定项不属于任何组", () => {
    expect(groupForTab("calendar")).toBe("plan");
    expect(groupForTab("chat")).toBe("tools");
    expect(groupForTab("workbench")).toBe("tools");
    expect(groupForTab("trash")).toBeNull();
  });

  it("解析折叠状态时去掉未知值与重复值", () => {
    expect(parseCollapsedGroups("tools, plan,foo,tools")).toEqual(["tools", "plan"]);
    expect(parseCollapsedGroups(null)).toEqual([]);
  });

  it("当前页所在的组不折叠", () => {
    expect(isGroupFolded("tools", ["tools"], "today")).toBe(true);
    expect(isGroupFolded("tools", ["tools"], "focus")).toBe(false);
    expect(isGroupFolded("plan", [], "today")).toBe(false);
  });
});
