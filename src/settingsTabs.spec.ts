import { describe, expect, it } from "vitest";
import { DEFAULT_SETTINGS_TAB, SETTINGS_TABS, parseSettingsTab } from "./settingsTabs";

describe("设置分页", () => {
  it("分页 key 不重复", () => {
    const keys = SETTINGS_TABS.map(tab => tab.key);
    expect(new Set(keys).size).toBe(keys.length);
  });

  it("不认识的值回到默认分页", () => {
    expect(parseSettingsTab("review")).toBe("review");
    expect(parseSettingsTab("foo")).toBe(DEFAULT_SETTINGS_TAB);
    expect(parseSettingsTab(null)).toBe(DEFAULT_SETTINGS_TAB);
  });
});
