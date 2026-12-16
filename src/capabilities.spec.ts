import { describe, expect, it } from "vitest";
import capability from "../src-tauri/capabilities/default.json";

describe("窗口权限", () => {
  // tauri-plugin-dialog 会把 window.alert / confirm 换成自己的命令；没有这项权限时全部静默失败（v3.2.19 修复）。
  it("允许 alert / confirm 使用的消息对话框", () => {
    expect(capability.permissions).toContain("dialog:allow-message");
  });
});
