// 设置弹窗分页（v3.2.6）。

export type SettingsTab =
  | "cloud"
  | "general"
  | "reminder"
  | "shortcuts"
  | "appearance"
  | "data"
  | "review"
  | "localApi"
  | "update";

export const SETTINGS_TABS: { key: SettingsTab; label: string }[] = [
  { key: "cloud", label: "云端同步" },
  { key: "general", label: "通用" },
  { key: "reminder", label: "提醒" },
  { key: "shortcuts", label: "快捷键" },
  { key: "appearance", label: "外观" },
  { key: "data", label: "数据" },
  { key: "review", label: "回顾" },
  { key: "localApi", label: "AI 与本地接口" },
  { key: "update", label: "软件更新" },
];

export const DEFAULT_SETTINGS_TAB: SettingsTab = "cloud";

export const isSettingsTab = (value: unknown): value is SettingsTab =>
  typeof value === "string" && SETTINGS_TABS.some(tab => tab.key === value);

export const parseSettingsTab = (value: unknown): SettingsTab =>
  isSettingsTab(value) ? value : DEFAULT_SETTINGS_TAB;
