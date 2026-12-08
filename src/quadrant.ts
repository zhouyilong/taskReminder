// 四象限视图（v3.2.2）：用已有的优先级与加急字段划分象限，拖动即修改这两个字段。纯函数，便于测试。
import { taskAnchorTime } from "./due";
import { priorityOf } from "./tasks";
import type { Task } from "./types";

export type QuadrantKey = "do" | "plan" | "delegate" | "later";

export interface QuadrantDef {
  key: QuadrantKey;
  title: string;
  hint: string;
  important: boolean;
  urgent: boolean;
}

/** 左上起：重要且紧急、重要不紧急、紧急不重要、不重要不紧急。 */
export const QUADRANTS: QuadrantDef[] = [
  { key: "do", title: "重要且紧急", hint: "立即做", important: true, urgent: true },
  { key: "plan", title: "重要不紧急", hint: "计划做", important: true, urgent: false },
  { key: "delegate", title: "紧急不重要", hint: "尽快处理", important: false, urgent: true },
  { key: "later", title: "不重要不紧急", hint: "有空再做", important: false, urgent: false },
];

/** 优先级达到“中”即视为重要（D1）。 */
export const IMPORTANT_MIN_PRIORITY = 2;
/** 拖入“重要”象限且原来不重要时改成的优先级。 */
export const PROMOTED_PRIORITY = 3;
/** 拖入“不重要”象限且原来重要时改成的优先级。 */
export const DEMOTED_PRIORITY = 1;

export const isImportant = (task: Pick<Task, "priority">) => priorityOf(task) >= IMPORTANT_MIN_PRIORITY;

export const quadrantDef = (key: QuadrantKey) => QUADRANTS.find(item => item.key === key)!;

export const quadrantOf = (task: Pick<Task, "priority" | "urgent">): QuadrantKey => {
  const important = isImportant(task);
  const urgent = !!task.urgent;
  return QUADRANTS.find(item => item.important === important && item.urgent === urgent)!.key;
};

/** 象限内排序：有截止 / 提醒时间的按时间升序在前，其余按优先级降序、创建时间升序。 */
const compareInQuadrant = (a: Task, b: Task) => {
  const at = taskAnchorTime(a);
  const bt = taskAnchorTime(b);
  if (at && bt && at !== bt) return at.localeCompare(bt);
  if (at && !bt) return -1;
  if (!at && bt) return 1;
  return priorityOf(b) - priorityOf(a) || a.createdAt.localeCompare(b.createdAt);
};

export const groupByQuadrant = (tasks: Task[]): Record<QuadrantKey, Task[]> => {
  const groups: Record<QuadrantKey, Task[]> = { do: [], plan: [], delegate: [], later: [] };
  for (const task of tasks) {
    if (task.status === "COMPLETED" || task.deletedAt) continue;
    groups[quadrantOf(task)].push(task);
  }
  for (const key of Object.keys(groups) as QuadrantKey[]) {
    groups[key].sort(compareInQuadrant);
  }
  return groups;
};

/**
 * 拖到目标象限需要写入的优先级与加急（D2）：只在跨越“重要”边界时改优先级，
 * 同侧移动保留原来的“中 / 高”或“无 / 低”。已在目标象限时返回 null。
 */
export const quadrantChange = (
  task: Pick<Task, "priority" | "urgent">,
  target: QuadrantKey
): { priority: number; urgent: boolean } | null => {
  if (quadrantOf(task) === target) return null;
  const def = quadrantDef(target);
  const current = priorityOf(task);
  let priority = current;
  if (def.important && current < IMPORTANT_MIN_PRIORITY) priority = PROMOTED_PRIORITY;
  if (!def.important && current >= IMPORTANT_MIN_PRIORITY) priority = DEMOTED_PRIORITY;
  return { priority, urgent: def.urgent };
};

/** 在某个象限中新建待办时带上的优先级与加急。 */
export const quadrantDefaults = (key: QuadrantKey) => {
  const def = quadrantDef(key);
  return { priority: def.important ? PROMOTED_PRIORITY : 0, urgent: def.urgent };
};
