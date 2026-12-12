import { describe, expect, it } from "vitest";
import {
  claudeCodeCommand,
  isValidLocalApiPort,
  localApiStatusText,
  localApiToolLabel,
  inventoryScopeHint,
  maskToken,
  mcpJsonConfig
} from "./localApi";

describe("本地接口设置（v3.2.3）", () => {
  const url = "http://127.0.0.1:18630/mcp";

  it("生成接入配置", () => {
    expect(claudeCodeCommand(url, "trk_x")).toBe(
      'claude mcp add --transport http task-reminder http://127.0.0.1:18630/mcp --header "Authorization: Bearer trk_x"'
    );
    const config = JSON.parse(mcpJsonConfig(url, "trk_x"));
    expect(config.mcpServers["task-reminder"]).toEqual({
      type: "http",
      url,
      headers: { Authorization: "Bearer trk_x" }
    });
  });

  it("令牌遮罩与端口校验", () => {
    expect(maskToken("trk_0123456789abcdef")).toBe("trk_••••••••••••cdef");
    expect(maskToken("short")).toBe("•••••");
    expect(isValidLocalApiPort(18630)).toBe(true);
    expect(isValidLocalApiPort(80)).toBe(false);
    expect(isValidLocalApiPort(70000)).toBe(false);
    expect(isValidLocalApiPort(1.5)).toBe(false);
    expect(isValidLocalApiPort("18630")).toBe(false);
  });

  it("状态与工具名称", () => {
    const base = { enabled: true, running: true, error: null, baseUrl: "http://127.0.0.1:18630" };
    expect(localApiStatusText(base)).toBe("运行中 · http://127.0.0.1:18630");
    expect(localApiStatusText({ ...base, running: false, error: "端口 18630 被占用或无法监听：x" })).toContain("被占用");
    expect(localApiStatusText({ ...base, enabled: false })).toBe("已关闭");
    expect(localApiToolLabel("create_task")).toBe("新建待办");
    expect(localApiToolLabel("future_tool")).toBe("future_tool");
    expect(localApiToolLabel("inventory_find")).toBe("收纳：找东西");
    expect(localApiToolLabel("inventory_add_photos")).toBe("收纳：添加照片");
  });

  it("物品收纳范围的说明（v3.2.10）", () => {
    expect(inventoryScopeHint("none", true, null)).toBe("AI 不能访问物品收纳");
    expect(inventoryScopeHint("all", false, null)).toContain("只能查找物品");
    expect(inventoryScopeHint("personal", true, { cloud: false, online: false, supported: false })).toContain("本地模式");
    expect(inventoryScopeHint("all", true, { cloud: true, online: true, supported: false })).toContain("不支持物品收纳");
    expect(inventoryScopeHint("all", true, { cloud: true, online: true, supported: true })).toContain("新增、修改、移动");
  });
});
