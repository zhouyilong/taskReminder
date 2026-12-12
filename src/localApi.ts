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
  delete_recurring: "删除循环提醒",
  inventory_list_spaces: "收纳：查看空间",
  inventory_find: "收纳：找东西",
  inventory_get_item: "收纳：查看物品",
  inventory_list_locations: "收纳：查看位置",
  inventory_reminders: "收纳：需关注",
  inventory_create_item: "收纳：新增物品",
  inventory_update_item: "收纳：修改物品",
  inventory_move_items: "收纳：移动物品",
  inventory_create_location: "收纳：新建位置",
  inventory_delete_items: "收纳：删除物品",
  inventory_add_photos: "收纳：添加照片",
  inventory_remove_photos: "收纳：删除照片"
};

/** 物品收纳访问范围的选项（v3.2.10）。 */
export const INVENTORY_SCOPE_OPTIONS = [
  { value: "none", label: "不允许" },
  { value: "personal", label: "仅个人空间" },
  { value: "all", label: "个人空间和家庭" }
] as const;

/** 物品收纳一行的说明：权限范围与当前是否可用。 */
export const inventoryScopeHint = (
  scope: string,
  allowWrite: boolean,
  availability: { cloud: boolean; online: boolean; supported: boolean } | null
) => {
  if (scope === "none") return "AI 不能访问物品收纳";
  const what = allowWrite ? "可以查找物品、查看需关注的物品，并新增、修改、移动物品和添加照片" : "只能查找物品、查看需关注的物品（未允许修改）";
  if (!availability) return what;
  if (!availability.cloud) return `${what}。当前为本地模式，收纳工具暂不可用`;
  if (availability.online && !availability.supported) return `${what}。当前服务端不支持物品收纳`;
  return what;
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
