import { describe, expect, it } from "vitest";
import { isMac, modKeyLabel, shortcutText, taskbarLabel, trayLabel } from "./platform";

describe("platform labels", () => {
  it("keeps the Windows wording when the test runner is not a Mac", () => {
    if (isMac) {
      expect(modKeyLabel).toBe("⌘");
      expect(trayLabel).toBe("菜单栏");
      expect(taskbarLabel).toBe("程序坞");
      expect(shortcutText("搜索（Ctrl+K）")).toBe("搜索（⌘+K）");
      return;
    }
    expect(modKeyLabel).toBe("Ctrl");
    expect(trayLabel).toBe("托盘");
    expect(taskbarLabel).toBe("任务栏");
    expect(shortcutText("搜索（Ctrl+K）")).toBe("搜索（Ctrl+K）");
    expect(shortcutText("隐藏到托盘")).toBe("隐藏到托盘");
  });
});
