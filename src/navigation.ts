export type TabKey =
  | "today"
  | "calendar"
  | "tasks"
  | "completed"
  | "recurring"
  | "stickies"
  | "records"
  | "stats"
  | "trash"
  /** 仅云端模式（v3.1.1）。排在最后，使 Alt+1…9 对应的页签不变。 */
  | "chat"
  /** v3.2.2：四象限与专注，追加在最后，Alt+1…9 的对应关系不变。 */
  | "quadrant"
  | "focus"
  /** v3.2.8：工作台（子应用），同样追加在最后。 */
  | "workbench";

export const TAB_KEYS: TabKey[] = [
  "today",
  "calendar",
  "tasks",
  "completed",
  "recurring",
  "stickies",
  "records",
  "stats",
  "trash",
  "chat",
  "quadrant",
  "focus",
  "workbench",
];

export const isTabKey = (value: unknown): value is TabKey =>
  typeof value === "string" && (TAB_KEYS as string[]).includes(value);

/** 侧边栏分组（v3.2.6）。底部固定项不属于任何组，始终显示。 */
export type NavGroupKey = "plan" | "work" | "tools";

export interface NavGroup {
  key: NavGroupKey;
  label: string;
  tabs: TabKey[];
}

export const NAV_GROUPS: NavGroup[] = [
  { key: "plan", label: "计划", tabs: ["today", "calendar", "quadrant"] },
  { key: "work", label: "任务", tabs: ["tasks", "completed", "recurring", "stickies"] },
  { key: "tools", label: "工具", tabs: ["workbench", "focus", "chat", "stats"] },
];

/** 侧边栏底部的固定项。 */
export const NAV_FOOTER: TabKey[] = ["records", "trash"];

export const NAV_GROUP_KEYS = NAV_GROUPS.map(group => group.key);

export const groupForTab = (tab: TabKey): NavGroupKey | null =>
  NAV_GROUPS.find(group => group.tabs.includes(tab))?.key ?? null;

/** 解析本机保存的折叠组列表（逗号分隔），忽略不认识的值。 */
export const parseCollapsedGroups = (raw: string | null): NavGroupKey[] =>
  (raw ?? "")
    .split(",")
    .map(item => item.trim())
    .filter((item): item is NavGroupKey => (NAV_GROUP_KEYS as string[]).includes(item))
    .filter((item, index, all) => all.indexOf(item) === index);

/** 组是否显示为折叠：当前页所在的组总是展开。 */
export const isGroupFolded = (group: NavGroupKey, collapsed: NavGroupKey[], activeTab: TabKey) =>
  collapsed.includes(group) && groupForTab(activeTab) !== group;
