import { describe, expect, it } from "vitest";
import {
  claudeCodeCommand,
  isValidLocalApiPort,
  localApiStatusText,
  localApiToolLabel,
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
  });
});
