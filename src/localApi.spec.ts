import { describe, expect, it } from "vitest";
import {
  claudeCodeCommand,
  isValidLocalApiPort,
  localApiStatusText,
  localApiToolLabel,
  inventoryScopeHint,
  familyScopeHint,
  readingScopeHint,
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
    expect(localApiToolLabel("inventory_find")).toBe("物品：找东西");
    expect(localApiToolLabel("inventory_add_photos")).toBe("物品：添加照片");
    expect(localApiToolLabel("inventory_receive_purchases")).toBe("物品：采购入库");
    expect(localApiToolLabel("reading_add_log")).toBe("阅读：记一次阅读");
  });

  it("家庭日历范围的说明（v3.2.27）", () => {
    expect(localApiToolLabel("family_create_entry")).toBe("家庭：新增日程或待办");
    expect(familyScopeHint("none", true, true, null)).toBe("AI 不能访问家庭日历");
    expect(familyScopeHint("all", false, false, null)).toContain("只能查看");
    expect(familyScopeHint("all", true, true, null)).toContain("删除");
    expect(familyScopeHint("all", true, false, null)).not.toContain("删除");
    expect(familyScopeHint("all", true, true, { cloud: false, supported: null })).toContain("本地模式");
    expect(familyScopeHint("all", true, true, { cloud: true, supported: false })).toContain("不支持家庭日历");
  });

  it("阅读成长范围的说明（v3.2.15）", () => {
    expect(readingScopeHint("none", true, true, null)).toBe("AI 不能访问阅读成长");
    expect(readingScopeHint("self", false, false, null)).toContain("只能查看我自己的");
    expect(readingScopeHint("all", true, true, null)).toContain("删除记错的阅读记录");
    expect(readingScopeHint("all", true, false, null)).not.toContain("删除");
    expect(readingScopeHint("self", true, true, { cloud: false, online: false, supported: false })).toContain("本地模式");
    expect(readingScopeHint("all", true, true, { cloud: true, online: true, supported: false })).toContain("不支持阅读成长");
  });

  it("物品管理范围的说明（v3.2.10）", () => {
    expect(inventoryScopeHint("none", true, null)).toBe("AI 不能访问物品管理");
    expect(inventoryScopeHint("all", false, null)).toContain("只能查找物品");
    expect(inventoryScopeHint("personal", true, { cloud: false, online: false, supported: false })).toContain("本地模式");
    expect(inventoryScopeHint("all", true, { cloud: true, online: true, supported: false })).toContain("不支持物品管理");
    expect(inventoryScopeHint("all", true, { cloud: true, online: true, supported: true })).toContain("新增、修改、移动");
  });
});
