// 待办列表的标签、优先级、项目、筛选与排序。纯函数，便于测试。
import { taskAnchorTime } from "./due";
import { matchesKeyword } from "./search";
import type { Task } from "./types";

export const PRIORITY_OPTIONS = [
  { value: 0, label: "无", short: "" },
  { value: 1, label: "低", short: "低" },
  { value: 2, label: "中", short: "中" },
  { value: 3, label: "高", short: "高" },
] as const;

/** 是待办而不是记事便签（v3.2.5）：记事不进入便签集合、待办、今天与四象限。 */
export const isTodo = (task: Pick<Task, "isNote">) => !task.isNote;

export const priorityOf = (task: Pick<Task, "priority">) => Math.min(3, Math.max(0, task.priority ?? 0));

/** 便签里优先级菜单的选项顺序：高、中、低、无（v3.2.7）。 */
export const STICKY_PRIORITY_CHOICES = [3, 2, 1, 0] as const;

export const priorityLabel = (value: number) => PRIORITY_OPTIONS.find(item => item.value === value)?.label ?? "无";

/** 与后端 normalize_tags 一致：去掉前导 #、逗号，按不区分大小写去重。 */
export const normalizeTags = (tags: string[]) => {
  const result: string[] = [];
  for (const raw of tags) {
    const cleaned = raw
      .trim()
      .replace(/^[#＃]+/, "")
      .replace(/[,，]/g, "")
      .slice(0, 24)
      .trim();
    if (cleaned && !result.some(item => item.toLowerCase() === cleaned.toLowerCase())) {
      result.push(cleaned);
    }
    if (result.length >= 10) {
      break;
    }
  }
  return result;
};

/** 所有标签及使用次数，按次数降序、再按名称排序。 */
export const collectTags = (tasks: ReadonlyArray<Pick<Task, "tags">>) => {
  const counts = new Map<string, { tag: string; count: number }>();
  for (const task of tasks) {
    for (const tag of task.tags ?? []) {
      const key = tag.toLowerCase();
      const entry = counts.get(key);
      if (entry) {
        entry.count += 1;
      } else {
        counts.set(key, { tag, count: 1 });
      }
    }
  }
  return [...counts.values()].sort((a, b) => b.count - a.count || a.tag.localeCompare(b.tag, "zh-CN"));
};

/** 项目名最长字数，与后端 MAX_PROJECT_CHARS 一致。 */
export const MAX_PROJECT_CHARS = 32;

/** 与后端 normalize_project 一致：去掉首尾空白、前导 @、控制字符，截断过长的名字。 */
export const normalizeProject = (value: string | null | undefined) =>
  Array.from(
    (value ?? "")
      .trim()
      .replace(/^[@＠]+/, "")
      .replace(/[\u0000-\u001f\u007f-\u009f]/g, "")
  )
    .slice(0, MAX_PROJECT_CHARS)
    .join("")
    .trim();

/** 所有项目及待办数量，按数量降序、再按名称排序（不含未分组）。 */
export const collectProjects = (tasks: ReadonlyArray<Pick<Task, "project">>) => {
  const counts = new Map<string, { project: string; count: number }>();
  for (const task of tasks) {
    const project = task.project ?? "";
    if (!project) continue;
    const key = project.toLowerCase();
    const entry = counts.get(key);
    if (entry) {
      entry.count += 1;
    } else {
      counts.set(key, { project, count: 1 });
    }
  }
  return [...counts.values()].sort((a, b) => b.count - a.count || a.project.localeCompare(b.project, "zh-CN"));
};

/**
 * 标签与项目管理（v2.2.3）中列出的名称与使用次数：标签来自待办（含已完成）与循环提醒，
 * 项目来自待办（含已完成）。与后端 `rename_tag` / `rename_project` 改动的范围一致。
 */
export const collectLabelUsage = (
  active: ReadonlyArray<Pick<Task, "tags" | "project">>,
  completed: ReadonlyArray<Pick<Task, "tags" | "project">>,
  recurring: ReadonlyArray<{ tags?: string[] }>
) => ({
  tags: collectTags([...active, ...completed, ...recurring]),
  projects: collectProjects([...active, ...completed])
});

/** 在已有名称中找与 `name` 相同（不区分大小写）的另一个，用于提示“合并”。 */
export const findOtherLabel = (names: ReadonlyArray<string>, current: string, name: string) =>
  names.find(item => item.toLowerCase() === name.toLowerCase() && item.toLowerCase() !== current.toLowerCase()) ?? null;

/**
 * 改名或移除后筛选跟随：当前筛选正是被改名的标签 / 项目时换成新名称。
 * 标签移除（`to` 为空）时回到全部标签；项目移出（`to` 为空）时筛选“未分组”，即那些待办的去处。
 */
export const followRename = <T extends string | null>(current: T, from: string, to: string): T | string =>
  current && current.toLowerCase() === from.toLowerCase() ? to : current;

export type TaskSortKey = "created" | "reminder" | "priority" | "manual";

export const TASK_SORT_OPTIONS: { value: TaskSortKey; label: string }[] = [
  { value: "created", label: "创建时间" },
  // 键名沿用 reminder（记在 localStorage 中）；有截止时间时按截止时间（v2.1）。
  { value: "reminder", label: "截止 / 提醒时间" },
  { value: "priority", label: "优先级" },
  { value: "manual", label: "手动顺序" },
];

export interface TaskFilter {
  query: string;
  /** 为空表示全部标签。 */
  tag: string;
  /** -1 表示全部优先级。 */
  priority: number;
  /** 项目（v2.2）：null 表示全部项目，空字符串表示未分组。 */
  project?: string | null;
}

export const matchesTaskFilter = (task: Task, filter: TaskFilter) => {
  if (filter.tag && !(task.tags ?? []).some(tag => tag.toLowerCase() === filter.tag.toLowerCase())) {
    return false;
  }
  if (filter.priority >= 0 && priorityOf(task) !== filter.priority) {
    return false;
  }
  if (typeof filter.project === "string" && (task.project ?? "").toLowerCase() !== filter.project.toLowerCase()) {
    return false;
  }
  return matchesKeyword(
    { text: [task.description, task.stickyContent], tags: task.tags, project: task.project },
    filter.query
  );
};

const compareOptionalTime = (a?: string | null, b?: string | null) => {
  if (a && b) {
    return a.localeCompare(b);
  }
  if (a) {
    return -1;
  }
  if (b) {
    return 1;
  }
  return 0;
};

/** 手动顺序：有位置的按位置升序，没有的排在后面（再按创建时间）。 */
const compareOptionalOrder = (a?: number | null, b?: number | null) => {
  const hasA = typeof a === "number" && Number.isFinite(a);
  const hasB = typeof b === "number" && Number.isFinite(b);
  if (hasA && hasB) return (a as number) - (b as number);
  if (hasA) return -1;
  if (hasB) return 1;
  return 0;
};

/** 排序：提醒时间升序（未设置的排在最后），优先级降序；相同则按创建时间升序。 */
export const sortTasks = (tasks: Task[], key: TaskSortKey) => {
  const sorted = [...tasks];
  sorted.sort((a, b) => {
    let result = 0;
    if (key === "reminder") {
      result = compareOptionalTime(taskAnchorTime(a), taskAnchorTime(b));
    } else if (key === "priority") {
      result = priorityOf(b) - priorityOf(a) || compareOptionalTime(taskAnchorTime(a), taskAnchorTime(b));
    } else if (key === "manual") {
      result = compareOptionalOrder(a.sortOrder, b.sortOrder);
    }
    return result || a.createdAt.localeCompare(b.createdAt);
  });
  return sorted;
};

export const filterAndSortTasks = (tasks: Task[], filter: TaskFilter, sort: TaskSortKey) =>
  sortTasks(
    tasks.filter(task => matchesTaskFilter(task, filter)),
    sort
  );
