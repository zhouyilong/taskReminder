// 枚举值 → 中文文案（与桌面端展示一致）。

const WEEKDAY_LABELS = ["一", "二", "三", "四", "五", "六", "日"];
const MASK_ALL = 0b1111111;
const MASK_WORKDAYS = 0b0011111;
const MASK_WEEKEND = 0b1100000;

export const PRIORITY_OPTIONS = [
  { value: 0, label: "无" },
  { value: 1, label: "低" },
  { value: 2, label: "中" },
  { value: 3, label: "高" }
];

export const priorityLabel = (value: number) =>
  PRIORITY_OPTIONS.find((item) => item.value === value)?.label ?? "无";

export const STICKY_COLOR_OPTIONS = [
  { value: "", label: "默认（绿色）" },
  { value: "yellow", label: "黄色" },
  { value: "blue", label: "蓝色" },
  { value: "green", label: "绿色" },
  { value: "pink", label: "粉色" },
  { value: "purple", label: "紫色" },
  { value: "gray", label: "灰色" }
];

export const TASK_STATUS_LABELS: Record<string, string> = {
  PENDING: "未完成",
  COMPLETED: "已完成"
};

export const RECORD_ACTION_LABELS: Record<string, string> = {
  PENDING: "待处理",
  COMPLETED: "已完成",
  DISMISSED: "已关闭",
  SNOOZED: "稍后提醒"
};

export const RECORD_TYPE_LABELS: Record<string, string> = {
  TASK: "待办",
  RECURRING: "循环提醒"
};

export const REPEAT_MODE_LABELS: Record<string, string> = {
  INTERVAL_RANGE: "区间间隔",
  DAILY: "每天",
  WEEKLY: "每周",
  MONTHLY: "每月",
  CRON: "Cron 表达式",
  WORKDAY: "法定工作日",
  MONTHLY_LAST_DAY: "每月最后一天",
  MONTHLY_LAST_WORKDAY: "每月最后一个工作日",
  YEARLY: "每年（公历）",
  LUNAR_YEARLY: "每年（农历）",
  EVERY_N_WEEKS: "每隔几周",
  EVERY_N_MONTHS: "每隔几个月"
};

const LUNAR_MONTHS = ["正月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月", "冬月", "腊月"];
const LUNAR_DAY_TENS = ["初", "十", "廿"];
const LUNAR_DAY_UNITS = ["一", "二", "三", "四", "五", "六", "七", "八", "九"];

/** 农历月日，如“八月十五”“闰六月初一”（与桌面端 src/lunar.ts 一致）。 */
export function lunarMonthDay(month: number, day: number, leap = false): string {
  const monthName = LUNAR_MONTHS[month - 1];
  if (!monthName || !Number.isInteger(day) || day < 1 || day > 30) return "-";
  const dayName =
    day === 10 ? "初十" : day === 20 ? "二十" : day === 30 ? "三十" : `${LUNAR_DAY_TENS[Math.floor(day / 10)]}${LUNAR_DAY_UNITS[(day % 10) - 1]}`;
  return `${leap ? "闰" : ""}${monthName}${dayName}`;
}

/** 解析附加参数（v3.2.0，JSON 文本）；为空或不是 JSON 对象时返回空对象。 */
export function parseRepeatOptions(value: string | null | undefined): Record<string, unknown> {
  if (!value) return {};
  try {
    const parsed: unknown = JSON.parse(value);
    return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? (parsed as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}

export const label = (map: Record<string, string>, value: string | null | undefined) =>
  (value && map[value]) || value || "-";

export function formatWeekdayMask(mask: number | null | undefined, weekday?: number | null): string {
  let normalized = (mask ?? 0) & MASK_ALL;
  if (!normalized && weekday && weekday >= 1 && weekday <= 7) normalized = 1 << (weekday - 1);
  if (!normalized) return "-";
  if (normalized === MASK_ALL) return "每天";
  if (normalized === MASK_WORKDAYS) return "周一至周五";
  if (normalized === MASK_WEEKEND) return "周末";
  return `周${WEEKDAY_LABELS.filter((_, index) => normalized & (1 << index)).join("、")}`;
}

export interface RepeatRuleSource {
  repeatMode: string;
  scheduleTime: string | null;
  scheduleWeekday: number | null;
  scheduleWeekdays: number | null;
  scheduleDay: number | null;
  cronExpression: string | null;
  intervalMinutes: number;
  startTime: string | null;
  endTime: string | null;
  repeatOptions?: string | null;
}

const dash = (value: unknown) => (value === undefined || value === null || value === "" ? "-" : String(value));

/** 本身已按法定工作日计算、不显示“仅工作日”的模式。 */
const WORKDAY_MODES = ["WORKDAY", "MONTHLY_LAST_WORKDAY"];

/**
 * 重复规则的可读文案（与桌面端 formatRecurringRule 一致）：设置了提前提醒时附注“（提前 N 天）”，
 * 勾选了“仅法定工作日生效”（v3.2.3）时追加“ · 仅工作日”，到点生成便签待办（v3.2.8）时追加“ · 生成待办”。
 */
export function describeRepeatRule(task: RepeatRuleSource): string {
  const base = describeBaseRule(task);
  const options = parseRepeatOptions(task.repeatOptions);
  const advance = options.advanceDays;
  // 提前提醒避开非工作日（v3.2.22）。
  const avoid = options.advanceWorkday === true ? "，避开非工作日" : "";
  const rule = typeof advance === "number" && advance > 0 ? `${base}（提前 ${advance} 天${avoid}）` : base;
  const mode = task.repeatMode || "INTERVAL_RANGE";
  const workday = options.workdayOnly === true && !WORKDAY_MODES.includes(mode) ? `${rule} · 仅工作日` : rule;
  // 到点生成便签待办（v3.2.8），区间间隔模式不生效。
  return options.todoOnTrigger === true && mode !== "INTERVAL_RANGE" ? `${workday} · 生成待办` : workday;
}

/** 区间间隔的休息时段（v3.2.19），如“，12:00 - 14:00 不提醒”；没有时为空。 */
function describeRest(value: unknown): string {
  const periods = (Array.isArray(value) ? value : []).filter(
    item => typeof item?.start === "string" && typeof item?.end === "string"
  );
  return periods.length ? `，${periods.map(item => `${item.start} - ${item.end}`).join("、")} 不提醒` : "";
}

function describeBaseRule(task: RepeatRuleSource): string {
  const time = task.scheduleTime || "-";
  const options = parseRepeatOptions(task.repeatOptions);
  switch (task.repeatMode || "INTERVAL_RANGE") {
    case "YEARLY":
      return `每年 ${dash(options.month)} 月 ${dash(task.scheduleDay)} 日 ${time}`;
    case "LUNAR_YEARLY": {
      const name = lunarMonthDay(Number(options.month), Number(task.scheduleDay), options.leap === true);
      return `每年农历${name}${options.includeLeap === true ? "（含闰月）" : ""} ${time}`;
    }
    case "EVERY_N_WEEKS": {
      const mask = formatWeekdayMask(task.scheduleWeekdays, task.scheduleWeekday);
      return `每 ${dash(options.interval)} 周${mask === "每天" ? "每天" : `的${mask}`} ${time}`;
    }
    case "EVERY_N_MONTHS": {
      const every = options.interval === 3 ? "每季度" : `每 ${dash(options.interval)} 个月`;
      return `${every} ${dash(task.scheduleDay)} 日 ${time}`;
    }
    case "DAILY":
      return `每天 ${time}`;
    case "WEEKLY":
      return `${formatWeekdayMask(task.scheduleWeekdays, task.scheduleWeekday)} ${time}`;
    case "WORKDAY":
      return `法定工作日 ${time}`;
    case "MONTHLY":
      return `每月 ${task.scheduleDay || "-"} 日 ${time}`;
    case "MONTHLY_LAST_DAY":
      return `每月最后一天 ${time}`;
    case "MONTHLY_LAST_WORKDAY":
      return `每月最后一个工作日 ${time}`;
    case "CRON":
      return task.cronExpression || "-";
    case "INTERVAL_RANGE":
      return `每 ${task.intervalMinutes} 分钟（${task.startTime || "00:00"} - ${task.endTime || "23:59"}${describeRest(options.restPeriods)}）`;
    default:
      return `不支持的循环模式（${task.repeatMode}）`;
  }
}

export const AUDIT_ACTION_LABELS: Record<string, string> = {
  "auth.console_login": "登录后台",
  "auth.login_failed": "登录失败",
  "auth.qr_login": "扫码登录桌面端",
  "user.create": "新建账号",
  "user.update": "修改账号",
  "user.reset_password": "重置密码",
  "user.delete": "删除账号",
  "role.create": "新建角色",
  "role.update": "修改角色",
  "role.delete": "删除角色",
  "session.revoke": "下线设备",
  "data.view": "查看数据",
  "data.export": "导出数据",
  "data.task.update": "编辑待办",
  "data.task.batch": "批量处理待办",
  "data.recurring.update": "编辑循环提醒",
  "data.recurring.batch": "批量处理循环提醒",
  "data.record.batch": "批量处理提醒记录",
  "data.record.cleanup": "清理提醒记录",
  "release.upload": "上传更新包",
  "release.update": "修改更新包",
  "release.delete": "删除更新包",
  "chat_file.delete": "删除聊天文件",
  "chat_file.cleanup": "清理聊天文件",
  "workbench.app_update": "修改工作台应用",
  "workbench.app_status": "上架 / 下架工作台应用",
  "workbench.category_create": "新建工作台分类",
  "workbench.category_update": "修改工作台分类",
  "workbench.category_delete": "删除工作台分类",
  "inventory.space_create": "创建收纳家庭",
  "inventory.space_dissolve": "解散收纳家庭",
  "inventory.member_join": "加入收纳家庭",
  "inventory.member_leave": "退出收纳家庭",
  "inventory.member_remove": "移出收纳家庭成员",
  "inventory.owner_transfer": "转让收纳家庭管理员"
};

export const AUDIT_ACTION_FILTERS = [
  { value: "", label: "全部操作" },
  { value: "auth.", label: "登录" },
  { value: "user.", label: "账号" },
  { value: "role.", label: "角色" },
  { value: "session.", label: "设备" },
  { value: "data.", label: "业务数据" },
  { value: "release.", label: "更新包" },
  { value: "chat_file.", label: "聊天文件" },
  { value: "workbench.", label: "工作台应用" },
  { value: "inventory.", label: "物品收纳" }
];

export const BATCH_ACTION_LABELS: Record<string, string> = {
  complete: "标记完成",
  uncomplete: "取消完成",
  pause: "暂停",
  resume: "恢复运行",
  delete: "删除到回收站",
  restore: "从回收站恢复",
  purge: "永久删除"
};
