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
  inventory_list_spaces: "物品：查看空间",
  inventory_find: "物品：找东西",
  inventory_get_item: "物品：查看物品",
  inventory_list_locations: "物品：查看位置",
  inventory_reminders: "物品：需关注",
  inventory_create_item: "物品：新增物品",
  inventory_update_item: "物品：修改物品",
  inventory_move_items: "物品：移动物品",
  inventory_create_location: "物品：新建位置",
  inventory_delete_items: "物品：删除物品",
  inventory_add_photos: "物品：添加照片",
  inventory_remove_photos: "物品：删除照片",
  inventory_list_purchases: "物品：采购清单",
  inventory_add_purchase: "物品：加入采购",
  inventory_update_purchase: "物品：修改采购",
  inventory_send_purchases: "物品：采购发到家庭待办",
  inventory_receive_purchases: "物品：采购入库",
  inventory_delete_purchases: "物品：删除采购",
  reading_list_readers: "阅读：查看读者",
  reading_overview: "阅读：查看概况",
  reading_list_books: "阅读：查看书架",
  reading_list_logs: "阅读：查看记录",
  reading_list_plans: "阅读：查看计划",
  reading_stats: "阅读：年度统计",
  reading_add_log: "阅读：记一次阅读",
  reading_update_log: "阅读：修改记录",
  reading_delete_log: "阅读：删除记录",
  reading_add_book: "阅读：加入书架",
  reading_update_book: "阅读：修改书",
  reading_create_plan: "阅读：新建计划",
  reading_update_plan: "阅读：修改计划",
  family_list_families: "家庭：查看家庭",
  family_get_agenda: "家庭：查看安排",
  family_find: "家庭：查找",
  family_create_entry: "家庭：新增日程或待办",
  family_update_entry: "家庭：修改日程或待办",
  family_complete_todo: "家庭：完成待办",
  family_delete_entry: "家庭：删除日程或待办"
};

/** 物品管理访问范围的选项（v3.2.10）。 */
export const INVENTORY_SCOPE_OPTIONS = [
  { value: "none", label: "不允许" },
  { value: "personal", label: "仅个人空间" },
  { value: "all", label: "个人空间和家庭" }
] as const;

/** 物品管理一行的说明：权限范围与当前是否可用。 */
export const inventoryScopeHint = (
  scope: string,
  allowWrite: boolean,
  availability: { cloud: boolean; online: boolean; supported: boolean } | null
) => {
  if (scope === "none") return "AI 不能访问物品管理";
  const what = allowWrite ? "可以查找物品、查看需关注的物品，并新增、修改、移动物品和添加照片" : "只能查找物品、查看需关注的物品（未允许修改）";
  if (!availability) return what;
  if (!availability.cloud) return `${what}。当前为本地模式，物品管理工具暂不可用`;
  if (availability.online && !availability.supported) return `${what}。当前服务端不支持物品管理`;
  return what;
};

/** 阅读成长访问范围的选项（v3.2.15）。 */
export const READING_SCOPE_OPTIONS = [
  { value: "none", label: "不允许" },
  { value: "self", label: "仅我自己" },
  { value: "all", label: "我管理的全部读者" }
] as const;

/** 阅读成长一行的说明：权限范围与当前是否可用。 */
export const readingScopeHint = (
  scope: string,
  allowWrite: boolean,
  allowDelete: boolean,
  availability: { cloud: boolean; online: boolean; supported: boolean } | null
) => {
  if (scope === "none") return "AI 不能访问阅读成长";
  const who = scope === "self" ? "我自己的" : "我管理的读者（含孩子等代管读者）的";
  const what = allowWrite
    ? `可以查看${who}阅读概况、书架、记录与计划进度，并记阅读、加书、建计划${allowDelete ? "、删除记错的阅读记录" : ""}`
    : `只能查看${who}阅读概况、书架、记录与计划进度（未允许修改）`;
  if (!availability) return what;
  if (!availability.cloud) return `${what}。当前为本地模式，阅读工具暂不可用`;
  if (availability.online && !availability.supported) return `${what}。当前服务端不支持阅读成长`;
  return what;
};

/** 家庭日历访问范围的选项（v3.2.27）。 */
export const FAMILY_SCOPE_OPTIONS = [
  { value: "none", label: "不允许" },
  { value: "all", label: "所在的全部家庭" }
] as const;

/** 家庭日历一行的说明：权限范围与当前是否可用。 */
export const familyScopeHint = (
  scope: string,
  allowWrite: boolean,
  allowDelete: boolean,
  availability: { cloud: boolean; supported: boolean | null } | null
) => {
  if (scope === "none") return "AI 不能访问家庭日历";
  const what = allowWrite
    ? `可以查看全家的日程与待办，并新增、修改、完成${allowDelete ? "与删除" : ""}`
    : "只能查看全家的日程与待办（未允许修改）";
  if (!availability) return what;
  if (!availability.cloud) return `${what}。当前为本地模式，家庭工具暂不可用`;
  if (availability.supported === false) return `${what}。当前服务端不支持家庭日历`;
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
