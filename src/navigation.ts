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
  | "chat";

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
];

export const isTabKey = (value: unknown): value is TabKey =>
  typeof value === "string" && (TAB_KEYS as string[]).includes(value);
