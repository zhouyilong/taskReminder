// 本地接口（v3.2.3）设置页用到的纯函数：接入配置文本、工具名称、令牌遮罩（测试在 localApi.spec.ts）。

/** 在 Claude Code 中注册本地 MCP 服务的命令。 */
export const claudeCodeCommand = (mcpUrl: string, token: string) =>
  `claude mcp add --transport http task-reminder ${mcpUrl} --header "Authorization: Bearer ${token}"`;

/** Cursor 等客户端通用的 JSON 配置（mcpServers 片段）。 */
export const mcpJsonConfig = (mcpUrl: string, token: string) =>
  JSON.stringify(
    {
      mcpServers: {
        "task-reminder": {
          type: "http",
          url: mcpUrl,
          headers: { Authorization: `Bearer ${token}` }
        }
      }
    },
    null,
    2
  );

/** 令牌遮罩：只露出前缀与最后 4 位。 */
export const maskToken = (token: string) =>
  token.length > 12 ? `${token.slice(0, 4)}${"•".repeat(12)}${token.slice(-4)}` : "•".repeat(token.length);

const TOOL_LABELS: Record<string, string> = {
  list_tasks: "查询待办",
  get_task: "查看待办",
  list_recurring: "查询循环提醒",
  get_recurring: "查看循环提醒",
  get_agenda: "查看日程",
  list_labels: "查看标签与项目",
  create_task: "新建待办",
  update_task: "修改待办",
  complete_task: "完成待办",
  reopen_task: "取消完成",
  restore_task: "恢复待办",
  delete_task: "删除待办",
  create_recurring: "新建循环提醒",
  update_recurring: "修改循环提醒",
  pause_recurring: "暂停循环提醒",
  resume_recurring: "继续循环提醒",
  delete_recurring: "删除循环提醒"
};

export const localApiToolLabel = (tool: string) => TOOL_LABELS[tool] ?? tool;

/** 端口输入是否有效（1024–65535 的整数）。 */
export const isValidLocalApiPort = (port: unknown): port is number =>
  typeof port === "number" && Number.isInteger(port) && port >= 1024 && port <= 65535;

/** 状态文案：运行中 / 端口问题 / 已关闭。 */
export const localApiStatusText = (status: { enabled: boolean; running: boolean; error?: string | null; baseUrl: string }) => {
  if (!status.enabled) return "已关闭";
  if (status.running) return `运行中 · ${status.baseUrl}`;
  return status.error || "启动中…";
};
