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
  MONTHLY_LAST_WORKDAY: "每月最后一个工作日"
};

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
}

/** 重复规则的可读文案（与桌面端 formatRecurringRule 一致）。 */
export function describeRepeatRule(task: RepeatRuleSource): string {
  const time = task.scheduleTime || "-";
  switch (task.repeatMode || "INTERVAL_RANGE") {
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
      return `每 ${task.intervalMinutes} 分钟（${task.startTime || "00:00"} - ${task.endTime || "23:59"}）`;
    default:
      return `不支持的循环模式（${task.repeatMode}）`;
  }
}

export const AUDIT_ACTION_LABELS: Record<string, string> = {
  "auth.console_login": "登录后台",
  "auth.login_failed": "登录失败",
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
  "release.delete": "删除更新包"
};

export const AUDIT_ACTION_FILTERS = [
  { value: "", label: "全部操作" },
  { value: "auth.", label: "登录" },
  { value: "user.", label: "账号" },
  { value: "role.", label: "角色" },
  { value: "session.", label: "设备" },
  { value: "data.", label: "业务数据" },
  { value: "release.", label: "更新包" }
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
